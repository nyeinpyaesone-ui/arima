# Security audit — arima

**Reviewed commit:** `7dbf1e8dbc9716919503ebdf5964966327e23fdb` (HEAD of ci/hygiene-claude-gate-and-publish-preflight worktree)  
**Scope:** rust-api/src/*, app/ Python parity, migrations/versions/, scripts/db/, api/openapi.yaml, web/app.js, k8s/**, .github/workflows/** (all 17 workflows), integrations/php-client if in diff.

## Summary: 0 critical · 1 major · 0 minor

### [MAJOR] Python OIDC JWKS cache missing refresh cooldown → DoS amplification
- **Where:** `app/auth.py` lines 73–116 (`load_jwks`) and 141–162 (`verify_access_token`), specifically the `force_refresh=True` bypass on line 152
- **Weakness:** Python `load_jwks` caches JWKS keys per issuer with a TTL (`JWKS_CACHE_TTL_SECONDS = 10800`, 3h) in the module dict `_JWKS_CACHE[issuer] = (expiry_time, keys)`. However, `verify_access_token` calls `load_jwks(issuer, force_refresh=True)` unconditionally on every request where the JWT header's `kid` does not match a cached key. The `force_refresh=True` flag bypasses the cache expiry check entirely, triggering two synchronous outbound HTTPS requests per request: an OIDC discovery fetch (`issuer/.well-known/openid-configuration`) and a JWKS URI fetch. Each request has a hard 5-second timeout via `httpx.AsyncClient(timeout=5.0)`. There is **no per-issuer refresh cooldown** — unlike the Rust implementation which enforces a 30-second refresh cooldown and 3-hour TTL under a write lock, the Python runtime has no such guard. An attacker who can cause JWTs with unknown `kid` values (or tokens whose `kid` maps to a non‑cached key) to be sent to the API can force repeated outbound HTTP requests, each holding a worker thread for up to 5 s. With sufficient concurrency this can saturate the async worker pool and cause SERVICE_UNAVAILABLE across all DB‑backed endpoints, effectively a denial‑of‑service amplification vector.
- **Attack path:** 
  1. The issuer URL is read from the `ARIMA_OIDC_ISSUER` environment variable (set by the deployment, not attacker‑controlled). 
  2. An attacker sends `Authorization: Bearer <token>` requests where the JWT header contains an unrecognised `kid` (e.g., a freshly‑generated token with a new key ID, or a token signed with a rotated key not yet cached). 
  3. Each such request reaches `verify_access_token` → `load_jwks(issuer, force_refresh=True)` → two HTTPS outbound requests with 5‑second timeouts. 
  4. Repeated concurrently (or from a botnet), these requests accumulate in the async runtime, exhausting thread/connection resources and causing legitimate API requests (which also need DB connections) to fail with 503.
- **Fix:** 
  - Add a per‑issuer refresh cooldown in `load_jwks`: track `last_refresh` timestamp per issuer and only refresh if the elapsed time exceeds a minimum (e.g., 30 s), even when `force_refresh=True`. 
  - Alternatively, remove the `force_refresh=True` call and rely solely on the existing TTL cache expiry. 
  - If a forced refresh is ever needed, add a module‑level dict `last_refresh: dict[str, float]` and guard: `if force_refresh and (time.monotonic() - _JWKS_CACHE.get(issuer, (0,))[0] < 30) return _JWKS_CACHE[issuer][1]`. 
  - Document the cooldown value and rationale in `app/auth.py` and `docs/operations/environment-variables.md`.

---

No other findings were identified after static review of the scoped source files, migrations, scripts, workflows, and web assets at the reviewed HEAD. All previously verified fixes (JWKS‑before‑transaction, AP hold segregation, `validate_nbf = true`, AP auto‑approve‑rejection guard, `approved_by` population, REPEATABLE READ for finance reports, gitleaks CI job, etc.) remain in place. Deleted Supabase‑related fixtures (`supabase-platform-*.sql`, `verify-supabase-rls-auto-enable.sql`) were intentionally removed as Supabase is not part of the authoritative system; no security control was lost. The Python `/metrics` endpoint remains internal‑only with no auth, consistent with the architecture (ClusterIP, no Ingress). Web `app.js` stores the OIDC access token only in‑memory, uses PKCE + state, and sanitises all `innerHTML` via `escapeHtml`.
