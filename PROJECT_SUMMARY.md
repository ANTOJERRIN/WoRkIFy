# WoRkIFy: project understanding

This document describes the repository at [`342de7c1c2fc`](https://github.com/ANTOJERRIN/WoRkIFy/tree/342de7c1c2fc2c52496bd2e0301cbde6d694c5da). It is a source review inspired by the evidence-first approach in [REA](https://github.com/ANTOJERRIN/Reverse-engineer); the REA tool was not run. It describes the code inspected, not a live deployment or a complete audit.

## Problem and purpose

Help visitors discover workshops and allow attendees and an owner to manage participation.

## Stack and responsibilities

- **Frontend:** React, TypeScript and Vite.
- **Backend:** Supabase Auth and APIs, with a Rust data API and attendee export.
- **Data and database:** Supabase PostgreSQL, row-level policies and avatar storage.

## Main workflow

Visitors browse public workshops → member signs up or signs in → registers and manages profile → owner creates and manages workshops and registrations → eligible attendees access meeting details.

## Limits and open questions

README states the cloud connection and migrations remain pending; local policy and browser tests do not establish hosted configuration or email delivery.

Further investigation should trace additional paths and run relevant checks before treating this overview as exhaustive or relying on deployment behavior.

## Evidence inspected

- [`src/api/registrations.ts`](https://github.com/ANTOJERRIN/WoRkIFy/blob/342de7c1c2fc2c52496bd2e0301cbde6d694c5da/src/api/registrations.ts)
- [`backend/rust/src/main.rs`](https://github.com/ANTOJERRIN/WoRkIFy/blob/342de7c1c2fc2c52496bd2e0301cbde6d694c5da/backend/rust/src/main.rs)
- [`backend/supabase/migrations/README.md`](https://github.com/ANTOJERRIN/WoRkIFy/blob/342de7c1c2fc2c52496bd2e0301cbde6d694c5da/backend/supabase/migrations/README.md)
- [`README.md`](https://github.com/ANTOJERRIN/WoRkIFy/blob/342de7c1c2fc2c52496bd2e0301cbde6d694c5da/README.md)
