# ARIMA Production Runbook

The box should be rebuildable from this file. Every box: check it or mark N/A + reason.

## Topology (accepted four-container target, ADR-018)
- **Rust Core API container** (`rust-api/Dockerfile`, binary `arima-api`) — lower layers ship inside one container.
- **Frontend container** (`web/Dockerfile`, pinned `nginx:1.30.8-alpine`) — serves `/app/` and proxies same-origin API paths to `ARIMA_API_UPSTREAM`.
- **Outbox worker container** (`Dockerfile.outbox-worker`, binary `outbox-worker`) — leased event delivery only.
- **PostgreSQL container/service** — authoritative data, constraints and forced RLS.
- **Redis** — optional, non-authoritative cache/coordination; not required for correctness.

Production currently runs the Python compatibility runtime from the root `Dockerfile` on Railway;
the Rust Core cutover is governed by `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` and
requires explicit owner approval.

## Required services
- [ ] Rust Core / compatibility API — start from the built image; health probes `/health/startup`, `/health/live`, `/health/ready`.
- [ ] Outbox worker — start the separate worker image; health probes `/health/live`, `/health/ready` (default port `ARIMA_OUTBOX_HEALTH_PORT=10001`).
- [ ] PostgreSQL — managed/container database with migration-owner and runtime roles separated.
- [ ] Reverse proxy / TLS termination (frontend container or ingress) in front of API.
- [ ] Frontend container — `ARIMA_API_UPSTREAM` set to the private API origin with no trailing slash.
- [ ] Redis (optional) — only if measured cache/coordination need exists; mark N/A otherwise.
- [ ] Error monitoring and uptime checks — monitoring/template guidance exists; deployment wiring is owner-provided.

## Required environment variables (prod)
Set on the server/secret store only; file perms `600`; never commit. Full catalog in
`docs/software/operations/environment-variables.md`.
```
DATABASE_URL / RUST_DATABASE_URL   # runtime DB role, secret
MIGRATION_DATABASE_URL             # migrator role only, secret; never in API/worker containers
ARIMA_OUTBOX_DATABASE_URL          # outbox worker role, secret
ARIMA_OIDC_ISSUER                  # OIDC issuer URL
ARIMA_OIDC_AUDIENCE                # expected token audience
ARIMA_OIDC_JWKS_URL                # optional explicit JWKS URL (same-origin with issuer)
ARIMA_OIDC_TENANT_CLAIM            # trusted tenant claim name
ARIMA_OIDC_CLIENT_ID               # public browser client id, not a secret
ARIMA_API_UPSTREAM                 # frontend nginx proxy target, private API origin
PORT / RUST_LOG / ARIMA_LOG_FORMAT # runtime settings
ARIMA_LLM_*                        # optional AI provider settings; API key is secret
ARIMA_OUTBOX_WEBHOOK_URL           # routable HTTPS receiver, not example.invalid
ARIMA_OUTBOX_WEBHOOK_SECRET        # shared HS-JWT delivery signing secret (>=32 chars), secret
ARIMA_OUTBOX_HEALTH_PORT           # worker health listen port, default 10001
```
Outbox tuning (`ARIMA_OUTBOX_POLL_INTERVAL_MS`, `_BATCH_SIZE`, `_LEASE_SECONDS`,
`_MAX_ATTEMPTS`, `_BASE_DELAY_SECONDS`, `_MAX_DELAY_SECONDS`) is optional; defaults and bounds
are in `docs/software/operations/outbox-worker.md`.

## Deployment steps
1. Build immutable images from the reviewed commit (`rust-api/Dockerfile`, `Dockerfile.outbox-worker`, `web/Dockerfile`) and record digests/SBOMs; never deploy a mutable `:latest` reference.
2. Run Alembic migrations with the migration-owner role (`ARIMA_DB_RUNTIME_USER` exported where migrations require it); never run migrations from CI automatically to production.
3. Re-run `scripts/db/grant-runtime-privileges.sql` and verify with `scripts/db/verify-runtime-security.sql` and `scripts/qualification/rls-audit.sql`.
4. Deploy the promoted artifacts (Rust Core, outbox worker, frontend) with secrets already present on the host; do not rebuild in production.
5. Restart services cleanly; preserve PostgreSQL volume/data.
6. Verify: `/health/ready`, `/app/`, `/app/config.json`, frontend `/healthz`, authenticated `/api/v1/me`, one representative business flow, outbox worker poll log.

## Process supervision
- Container platform restart policies / Kubernetes probes manage the API, worker, frontend and database.
- Worker logs delivery attempts and dead letters; API logs structured JSON request events with `x-request-id`.
- Local Compose uses `scripts/arima-rust.sh up|check|down|logs`.

## Domain / TLS / redirects
- [ ] TLS terminates at a controlled ingress/proxy; HTTP redirects to HTTPS.
- [ ] Frontend `/` redirects to `/app/`; `/app/` assets served from the frontend container.
- [ ] API paths (`/api/`, `/health/`, `/app/config.json`) proxy same-origin to the private API origin.
- [ ] OIDC redirect URI for the deployed frontend origin (`/app/`) is registered with the identity provider.
- [ ] No wildcard CORS and no client secrets in static assets.

## Security
- [ ] API and worker use least-privilege non-owner `NOBYPASSRLS` roles; migrator credentials are absent from runtime containers.
- [ ] Runtime containers run non-root (`10001:10001`) with read-only filesystem/capability drop where supported.
- [ ] Trivy/cargo-audit scans are green or covered by a time-bound documented exception.
- [ ] Webhook signatures and timestamps are verified by receivers; outbox delivery is at-least-once.
- [ ] PostgreSQL and private services are not exposed publicly; only the frontend/ingress is public.
- [ ] Secret scan (gitleaks full history) is green; `.env` files remain ignored.

## Backups & ops
- [ ] Scheduled PostgreSQL backup with defined retention; restore verification recorded.
- [ ] Restore drill evidence recorded in ship/release artifacts before production cutover.
- [ ] Uptime check on `/health/ready` and frontend `/healthz` with an alert channel.
- [ ] Ops metrics tracked: `/metrics` (API request counters/latency), worker delivery attempts/failures/dead letters, disk/database capacity.
- [ ] Idempotency pruning scheduled/operated deliberately via `public.arima_prune_idempotency_keys` (runtime role has no DELETE).
- [ ] Dead-letter replay only through authorized operator path with audit record.

## Email deliverability
- N/A — ARIMA does not send transactional email from this repository.

## Rollback
- Keep previous immutable image digests for Rust Core, worker and frontend; redeploy the previous digest and restart.
- Database migrations are forward-only with tested downgrade where documented; restore from verified backup for destructive failures.
- Record the rollback point and artifact digests in release/ship evidence before promoting.

## Remaining before scale / production cutover
- External configuration: OIDC issuer/audience/client/redirect registration and routable HTTPS webhook receiver.
- Proven staging deployment with real image digests and approved default-deny NetworkPolicy exceptions; current staging manifests are intentionally non-deployable.
- Full restore drill, worker crash/replay evidence and staged concurrency/RLS-negative qualification.
- Resolve Railway free-plan service limit (4 services) or plan change before adding the frontend service in the development environment.
- Complete ADR-018 staged work (`.v1` event registry, owner-module interfaces, workspace split) as planned.
