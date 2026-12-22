# ARIMA API, Supabase and Vercel integration contract

**Status:** integration boundary and deployment contract; not a claim that a Rust production deployment or agent runtime is live.

## 1. System boundaries

- **Rust/Axum** is the canonical ARIMA business API. Its versioned route prefix is `/api/v1`; PostgreSQL is the business-data and transaction authority.
- **Supabase Auth** is the OIDC identity provider. ARIMA verifies access-token signatures against the Supabase JWKS endpoint, then resolves the issuer/subject, tenant membership and permissions in ARIMA's own database.
- **Supabase PostgreSQL** currently hosts the Auth membership projection and related integration SQL. The Rust API uses its configured PostgreSQL runtime connection; it does not need a Supabase Data API key.
- **Vercel** may host a browser frontend or a future agent UI. It is not the canonical API runtime, database proxy, migration runner, or secret-distribution mechanism.
- **Agents** are delegated API clients. They must call existing, documented application endpoints with the signed-in user's access token. They must not connect directly to PostgreSQL or receive a Supabase secret key.

## 2. Current verified deployment boundary

The connected Supabase project is `gjvzghqblfkvdcedyulv` (ARIMA, PostgreSQL 17, Singapore). The connected project currently has no deployed Edge Functions.

The connected database migration history includes:

- `20261201181859_arima_tenant_claim_hook`
- `20261206000100_harden_rls_auto_enable_acl`
- `20261210045833_revoke_api_access_to_foreign_table`

The third migration's source reconciliation landed via PR #51: `supabase/migrations/20261210045833_revoke_api_access_to_foreign_table.sql` is now in this repository (the earlier PR #47 was closed unmerged and superseded). Do not recreate or reapply that already-applied hosted migration against the hosted project.

The local `supabase/config.toml` keeps the custom access-token hook disabled. The repository's trusted membership-provisioning workflow is not complete, so do not enable the hosted hook or issue tenant-bearing sessions for real users until the trusted provisioning workflow is implemented and tested.

Production deploys the repository-root `Dockerfile` (Python compatibility runtime) via Railway (`ARIMA Ops / production`), not `rust-api/Dockerfile`; the former Render service `arima-platform-api-5tmh` was decommissioned on 2026-12-12 after the owner-confirmed Railway cutover. Do not label this service as the Rust API.

The existing Vercel project `arima` is configured as `fastapi`, has an older READY deployment, and has no verified Vercel Agent Runs. It is not currently a verified Rust API or agent deployment. Do not repoint production traffic or add API secrets to it as part of this integration.

## 3. API client configuration

The Rust service accepts:

| Variable | Purpose | Exposure |
|---|---|---|
| `RUST_DATABASE_URL` | PostgreSQL connection for the least-privilege runtime role | Backend secret only |
| `SUPABASE_URL` | Supabase project URL | Public configuration |
| `SUPABASE_JWKS_URL` | HTTPS JWKS endpoint for asymmetric JWT verification | Public configuration |
| `ARIMA_OIDC_ISSUER` | Exact issuer claim, normally `<SUPABASE_URL>/auth/v1` | Public configuration |
| `ARIMA_OIDC_AUDIENCE` | Expected audience; Supabase authenticated-user tokens use `authenticated` | Public configuration |
| `ARIMA_OIDC_TENANT_CLAIM` | Signed top-level claim emitted by the trusted hook; use `tenant_id` | Public configuration |
| `PORT`, `RUST_LOG` | HTTP listen port and tracing filter | Runtime configuration |

The repository's `.env.example` already documents the local Supabase URL, JWKS URL, issuer, audience and tenant claim. Do not add live credentials to that file.

Do not expose any of these values to browser bundles or Vercel public variables:

- `RUST_DATABASE_URL`, `DATABASE_URL`, `MIGRATION_DATABASE_URL`
- `ARIMA_OUTBOX_DATABASE_URL`, `ARIMA_OUTBOX_WEBHOOK_SECRET`
- Supabase secret API keys or legacy service-role keys
- signing keys, webhook secrets, or deployment tokens

The Rust API does not call the Supabase Data API, so neither a publishable key nor a secret key is required by the Rust API. If a future frontend uses Supabase Auth directly, use only a publishable key in the browser and keep row-level security enabled. Supabase's newer `sb_publishable_` and `sb_secret_` keys are not JWTs: never send them as `Authorization: Bearer` tokens. User access tokens belong in that header.

## 4. Authenticated API calls

The canonical client request shape is:

```http
GET /api/v1/me HTTP/1.1
Host: <ARIMA_API_HOST>
Authorization: Bearer <SUPABASE_USER_ACCESS_TOKEN>
Accept: application/json
```

For a local Rust API, the base URL is `http://localhost:8000`. The deployed Rust API base URL must be supplied only after the Rust service is deployed and its readiness/authentication checks pass. Do not use the current Python compatibility service URL as the Rust API URL.

Unauthenticated health checks are:

- `GET /health/live` — process liveness only.
- `GET /health/ready` — database-backed readiness.

Protected business calls must use the user's access token. The API validates issuer, audience, signing algorithm, signature, expiry, subject and the configured tenant claim; it then resolves active identity and permissions. A caller-supplied tenant ID is never proof of membership.

For state-changing requests:

- Send a tenant-scoped `Idempotency-Key` (8–200 characters) and reuse it only for retries of the same logical request.
- Use decimal strings for money and high-precision quantities.
- Treat posted financial records, stock movements and audit records as immutable; use explicit reversal/compensation operations.
- Do not retry a mutation with a new idempotency key merely because the client timed out; first reconcile the original result.

## 5. Agent and tool-calling contract

The Rust code now includes a read-only MCP adapter at `POST /api/v1/mcp`, but there is no verified deployed ARIMA agent endpoint, MCP deployment, or Vercel Agent runtime in the current project. Do not invent alternate URLs such as `/agent` or `/tools`, and do not route agent traffic to a Supabase service-role endpoint.

Until the MCP adapter is deployed and qualified in an environment, an agent should call the same existing REST endpoints as the user-facing application:

1. Obtain a user-authorized Supabase access token through the supported sign-in flow.
2. Send it as `Authorization: Bearer <access-token>` to the canonical Rust API.
3. Use only operations present in the versioned API contract and exposed to that user's permissions.
4. Start with read-only tools. Return source records and identifiers, not guessed or synthesized business state.
5. Require explicit user approval for consequential mutations. The API—not the model—enforces permissions, tenant isolation, idempotency, audit and transaction rules.
6. Never accept a tenant ID, role, permission, database query, arbitrary callback URL, or secret supplied by the model as authorization evidence.

The MCP/tool adapter is a thin adapter over the same authorized application services as REST. Its initial tool is read-only (`procurement.search_suppliers`) and is permission-filtered for the caller. Any future mutating tool requires the same permission checks, approval rules, idempotency, audit and transaction boundary as REST. Tool schemas must be versioned, bounded, observable and tested. No direct SQL or service-role tool should be exposed to an agent.

## 6. Supabase Edge Functions

No Edge Functions are currently deployed for ARIMA. Do not create an Edge Function solely to proxy calls from Vercel to the Rust API; that adds a hop and duplicates authentication.

If a future, narrowly scoped function is justified:

- User-facing function: keep platform JWT verification enabled and validate the user token; use user-scoped access so RLS applies.
- Service-to-service function: use a named secret credential in the `apikey` header and explicit server-side authorization; never put that key in a browser.
- External webhook: disable platform JWT verification only when the handler verifies the provider's signature, timestamp and replay window itself.
- Apply explicit CORS handling for browser calls; the current Supabase gateway no longer supplies function CORS headers automatically.
- Add request-size limits, timeouts, rate limits, structured redacted logs and integration tests.

Do not enable the custom access-token hook until trusted tenant membership provisioning is complete. The hook must validate the admin-controlled `app_metadata.active_tenant_id` against an active membership and emit the verified top-level `tenant_id`; never use `user_metadata`.

## 7. Vercel configuration policy

The existing Vercel project must not be used as the ARIMA backend while it is configured as `fastapi` and the canonical Rust service is not deployed.

When the authenticated frontend is ready:

- Configure Vercel to build and serve the actual frontend directory, not the repository-root Python API.
- Configure one non-secret API origin variable (for example, `NEXT_PUBLIC_ARIMA_API_BASE_URL` for Next.js or `VITE_ARIMA_API_BASE_URL` for Vite) only after the canonical Rust API origin is verified.
- Expose only the API origin and other intentionally public settings to browser code.
- Keep database URLs, Supabase secret keys, webhook credentials, signing keys and deployment credentials in the backend's secret store.
- Use separate Preview and Production origins/credentials. Preview must not receive Production database access.
- Do not create a Vercel rewrite to the current Python compatibility service and describe it as Rust.
- Do not enable paid Vercel products or create recurring agent jobs without an explicit free-tier/cost review.

The current `web/` directory is an illustrative static preview; its actions do not create ERP records and it has no authenticated tenant-connected workflow. Treat it as a preview, not a production ERP frontend.

## 8. Performance and reliability defaults

- Reuse pooled database connections; keep the API runtime role least-privileged. The current Rust API pool is capped at 10 connections with a 5-second acquire timeout.
- Cache the public OIDC JWKS set for the existing 5-minute TTL; refresh on expiry or unknown key ID. Never cache user authorization decisions across tenants.
- Keep health checks cheap: liveness must not depend on PostgreSQL; readiness must verify a database round trip.
- Prefer bounded pagination and narrow response projections. Avoid N+1 database access and unbounded agent tool output.
- Put asynchronous side effects behind the existing transactional outbox. Delivery is at-least-once; consumers deduplicate by stable event ID. PostgreSQL remains the source of truth.
- Keep Redis optional. Do not use it for ledger truth, idempotency, stock balances, outbox durability or authorization.
- Measure p50/p95/p99 latency, error rates, pool saturation, database connections, outbox lag and cold starts before scaling or adding infrastructure.

## 9. Required release gates

Do not connect a frontend or agent to production until all of the following are verified against the exact commit being released:

- Rust formatting, Clippy, compilation and PostgreSQL integration tests pass.
- OIDC issuer/audience/JWKS verification and tenant isolation tests pass.
- Trusted membership provisioning and Auth hook reconciliation are implemented before enabling the hook.
- The source-controlled Supabase migration chain matches the hosted migration history.
- OpenAPI operations accurately distinguish implemented endpoints from contract-only operations.
- Frontend requests use the canonical Rust API origin and real user access tokens.
- Agent tools are read-only initially and cannot bypass application authorization.
- The deployed Rust service passes `/health/live`, `/health/ready`, authenticated `/api/v1/me`, and tenant-isolation smoke tests.

Until these gates pass, keep the existing Railway Python compatibility service (`ARIMA Ops / production`) and Vercel project isolated; do not transfer secrets or change production routing.
