use axum::{
    Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, OriginalUri, Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{any, get},
};
use reqwest::{Client, Url};
use serde::Deserialize;
use std::{collections::HashMap, env, time::Duration};
use tower_http::services::{ServeDir, ServeFile};
use uuid::Uuid;

#[derive(Clone)]
struct App {
    client: Client,
    upstream: Url,
    key: HeaderValue,
}

type HttpError = (StatusCode, &'static str);
const UNAVAILABLE: HttpError = (
    StatusCode::BAD_GATEWAY,
    "Workify data service is unavailable.",
);
const READ_BATCH: usize = 100;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let upstream = Url::parse(&env::var("SUPABASE_URL")?)?;
    if upstream.path() != "/"
        || upstream.username() != ""
        || upstream.password().is_some()
        || upstream.query().is_some()
        || upstream.fragment().is_some()
        || !(upstream.scheme() == "https"
            || upstream.scheme() == "http"
                && matches!(upstream.host_str(), Some("localhost" | "127.0.0.1")))
    {
        return Err("Set SUPABASE_URL to a Supabase origin".into());
    }
    let key = env::var("SUPABASE_PUBLISHABLE_KEY")?;
    if !key.starts_with("sb_publishable_") {
        return Err("Set SUPABASE_PUBLISHABLE_KEY to a Supabase publishable key".into());
    }
    let app = App {
        client: Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        upstream,
        key: HeaderValue::from_str(&key)?,
    };
    let static_dir = env::var("WORKIFY_STATIC_DIR").unwrap_or_else(|_| "dist".into());
    let port = env::var("PORT").unwrap_or_else(|_| "4311".into());
    let server = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/rest/{table}", any(rest))
        .route("/api/workshops/{id}/attendees.csv", get(export_attendees))
        .route("/api", any(|| async { StatusCode::NOT_FOUND }))
        .route("/api/{*path}", any(|| async { StatusCode::NOT_FOUND }))
        .fallback_service(
            ServeDir::new(&static_dir).fallback(ServeFile::new(format!("{static_dir}/index.html"))),
        )
        .layer(DefaultBodyLimit::max(256 * 1024))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await?;
    axum::serve(listener, server).await?;
    Ok(())
}

fn allowed(table: &str, method: &Method) -> bool {
    match table {
        "workshops" => matches!(*method, Method::GET | Method::POST | Method::PATCH),
        "profiles" => matches!(*method, Method::GET | Method::PATCH),
        "registrations" | "workshop_links" => {
            matches!(*method, Method::GET | Method::POST | Method::DELETE)
        }
        "admin_users" => *method == Method::GET,
        _ => false,
    }
}

impl App {
    fn request(
        &self,
        method: Method,
        table: &str,
        auth: Option<&HeaderValue>,
    ) -> reqwest::RequestBuilder {
        let mut url = self.upstream.clone();
        url.set_path(&format!("/rest/v1/{table}"));
        let mut request = self.client.request(method, url).header("apikey", &self.key);
        if let Some(value) = auth {
            request = request.header(header::AUTHORIZATION, value);
        }
        request
    }
}

fn caller<'a>(app: &App, headers: &'a HeaderMap) -> Option<&'a HeaderValue> {
    headers.get(header::AUTHORIZATION).filter(|token| {
        token.to_str().is_ok_and(|value| {
            value.strip_prefix("Bearer ").is_some_and(|credential| {
                credential.as_bytes() != app.key.as_bytes()
                    && !credential.starts_with("sb_")
                    && credential.starts_with("eyJ")
            })
        })
    })
}

async fn rest(
    State(app): State<App>,
    Path(table): Path<String>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, HttpError> {
    if !allowed(&table, &method) {
        return Err((StatusCode::NOT_FOUND, "Unknown Workify data operation."));
    }
    let auth = caller(&app, &headers);
    if auth.is_none() && !(table == "workshops" && method == Method::GET) {
        return Err((StatusCode::UNAUTHORIZED, "Sign in to continue."));
    }
    let mut request = app.request(method, &table, auth);
    for name in ["accept", "content-type", "prefer", "range", "range-unit"] {
        if let Some(value) = headers.get(name) {
            request = request.header(name, value);
        }
    }
    let mut request = request.body(body).build().map_err(|_| UNAVAILABLE)?;
    request.url_mut().set_query(uri.query());
    let upstream = app.client.execute(request).await.map_err(|_| UNAVAILABLE)?;
    let mut response = Response::builder()
        .status(upstream.status())
        .header(header::CACHE_CONTROL, "private, no-store");
    for name in [
        "content-type",
        "content-range",
        "range-unit",
        "preference-applied",
    ] {
        if let Some(value) = upstream.headers().get(name) {
            response = response.header(name, value);
        }
    }
    response
        .body(Body::from(upstream.bytes().await.map_err(|_| UNAVAILABLE)?))
        .map_err(|_| UNAVAILABLE)
}

#[derive(Deserialize)]
struct Registration {
    id: Uuid,
    user_id: Uuid,
    created_at: String,
}

#[derive(Deserialize)]
struct Profile {
    id: Uuid,
    name: String,
    email: String,
}

async fn read_rows<T: for<'de> Deserialize<'de>>(
    request: reqwest::RequestBuilder,
) -> Result<Vec<T>, HttpError> {
    request
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?
        .error_for_status()
        .map_err(|_| UNAVAILABLE)?
        .json()
        .await
        .map_err(|_| UNAVAILABLE)
}

async fn export_attendees(
    State(app): State<App>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let token = caller(&app, &headers).ok_or((StatusCode::UNAUTHORIZED, "Sign in to continue."))?;
    // The owner can see their admin_users row. Other authenticated callers cannot.
    let response = app
        .request(Method::GET, "admin_users", Some(token))
        .query(&[("select", "user_id"), ("limit", "1")])
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if response.status() == StatusCode::UNAUTHORIZED {
        return Err((StatusCode::UNAUTHORIZED, "Sign in to continue."));
    }
    let rows: Vec<AdminUser> = response
        .error_for_status()
        .map_err(|_| UNAVAILABLE)?
        .json()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if rows.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            "Only the workshop admin can download attendees.",
        ));
    }
    let workshop_filter = format!("eq.{id}");
    if read_rows::<Workshop>(
        app.request(Method::GET, "workshops", Some(token))
            .query(&[("select", "id"), ("id", &workshop_filter)]),
    )
    .await?
    .is_empty()
    {
        return Err((StatusCode::NOT_FOUND, "Workshop not found."));
    }

    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record(["Name", "Email", "Registered at"])
        .map_err(|_| UNAVAILABLE)?;
    let mut cursor: Option<String> = None;
    loop {
        let mut request = app
            .request(Method::GET, "registrations", Some(token))
            .query(&[
                ("select", "id,user_id,created_at"),
                ("workshop_id", &workshop_filter),
                ("order", "created_at.desc,id.desc"),
                ("limit", &READ_BATCH.to_string()),
            ]);
        if let Some(filter) = &cursor {
            request = request.query(&[("or", filter)]);
        }
        let page = read_rows::<Registration>(request).await?;
        let Some(last) = page.last() else { break };
        cursor = Some(format!(
            "(created_at.lt.{},and(created_at.eq.{},id.lt.{}))",
            last.created_at, last.created_at, last.id
        ));
        let ids = page
            .iter()
            .map(|row| row.user_id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let profiles: HashMap<_, _> = read_rows::<Profile>(
            app.request(Method::GET, "profiles", Some(token))
                .query(&[("select", "id,name,email"), ("id", &format!("in.({ids})"))]),
        )
        .await?
        .into_iter()
        .map(|profile| (profile.id, profile))
        .collect();
        for row in &page {
            let profile = profiles.get(&row.user_id);
            csv.write_record([
                spreadsheet_cell(profile.map_or("", |person| &person.name)),
                spreadsheet_cell(profile.map_or("", |person| &person.email)),
                spreadsheet_cell(&row.created_at),
            ])
            .map_err(|_| UNAVAILABLE)?;
        }
    }
    let bytes = csv.into_inner().map_err(|_| UNAVAILABLE)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=workify-attendees.csv",
            ),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
struct AdminUser {
    #[serde(rename = "user_id")]
    _id: Uuid,
}

#[derive(Deserialize)]
struct Workshop {
    #[serde(rename = "id")]
    _id: Uuid,
}

fn spreadsheet_cell(value: &str) -> String {
    if value.starts_with(['\t', '\r', '\n'])
        || value
            .trim_start()
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        format!("'{value}")
    } else {
        value.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_application_tables_and_methods() {
        assert!(allowed("workshops", &Method::GET));
        assert!(allowed("registrations", &Method::DELETE));
        assert!(!allowed("workshops", &Method::DELETE));
        assert!(!allowed("rpc/some_function", &Method::POST));
        assert!(!allowed("admin_users", &Method::POST));
    }

    #[test]
    fn protects_attendee_fields_from_spreadsheet_formulas() {
        for value in ["=1+1", " +1", "-1", "@SUM(A1)", "\tfoo", "＝1"] {
            assert_eq!(spreadsheet_cell(value), format!("'{value}"));
        }
        assert_eq!(spreadsheet_cell("Ada, A"), "Ada, A");
    }
}
