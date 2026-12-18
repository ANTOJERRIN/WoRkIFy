import { createClient } from '@supabase/supabase-js';
import { readPublicConfig } from '../config/runtime';

const { url: supabaseUrl, key: supabaseAnonKey } = readPublicConfig(import.meta.env);
const boundedFetch: typeof fetch = (input, init) => {
  const target = new URL(input instanceof Request ? input.url : input, window.location.origin);
  // Supabase continues to issue sessions and serve avatar objects. App data uses the Rust service.
  if (target.origin === supabaseUrl && target.pathname.startsWith('/rest/v1/')) {
    const path = target.pathname.replace('/rest/v1/', '/api/rest/');
    const url = new URL(path + target.search, window.location.origin);
    const request = input instanceof Request ? new Request(url, input) : url;
    return fetch(request, { ...init, signal: requestSignal(init?.signal ?? (input instanceof Request ? input.signal : null)) });
  }
  return fetch(input, { ...init, signal: requestSignal(init?.signal ?? (input instanceof Request ? input.signal : null)) });
};

function requestSignal(signal?: AbortSignal | null) {
  const timeout = AbortSignal.timeout(20000);
  return signal ? AbortSignal.any([signal, timeout]) : timeout;
}
export const supabase = createClient(supabaseUrl, supabaseAnonKey, {
  global: { fetch: boundedFetch },
  auth: { flowType: 'pkce', persistSession: true, autoRefreshToken: true, detectSessionInUrl: true },
});

// Public metadata must not wait for session refresh or a stored-session lock.
// This client always uses the public key and cannot inherit an account session.
export const publicSupabase = createClient(supabaseUrl, supabaseAnonKey, {
  global: { fetch: boundedFetch },
  auth: {
    storageKey: 'workify-public-catalog',
    persistSession: false,
    autoRefreshToken: false,
    detectSessionInUrl: false,
  },
});
