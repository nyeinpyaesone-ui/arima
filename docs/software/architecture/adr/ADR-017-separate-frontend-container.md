# ADR-017: Separate frontend container for the browser preview

- Status: Accepted for development deployment; production cutover remains roadmap-gated
- Date: 2026-12-31
- Related: ADR-009, ADR-014, `docs/software/architecture/repository-structure.md`,
  `docs/software/operations/environment-variables.md`

## Context

ADR-009 accepts a modular-monolith backend with independently deployable supporting
containers. The development deployment topology separates the Rust Core API, PostgreSQL, the
outbox worker and the browser frontend. Until this decision, `web/` was embedded in the Rust
API with `include_str!` and served at `/app/`, so the frontend could not scale or be released
independently and the Rust API container carried static presentation assets.

The current browser client is a dependency-free HTML/CSS/JavaScript preview, not a production
SPA. A separate frontend origin without a same-origin BFF/reverse proxy would also require
CORS allow-list configuration and a different OIDC redirect origin. Repository policy requires
an accepted ADR before introducing a separate frontend deployment unit.

## Decision

1. Package the existing static `web/` assets in a separate frontend container built from
   `web/Dockerfile` using the digest-pinned `nginx:1.30.8-alpine` image. Keep the frontend
   source in `web/`; do not introduce a new frontend framework, package manager or source tree.
2. Serve the preview under `/app/` from the frontend container and reverse-proxy the
   same-origin API paths (`/api/`, `/health/`, `/app/config.json`) to the private Rust Core API
   origin configured by `ARIMA_API_UPSTREAM`. The frontend container exposes its own `/healthz`
   readiness endpoint and redirects `/` to `/app/`.
3. Preserve the Rust API's embedded `/app/` routes for local development and backwards
   compatibility. The separate frontend container is the deployment presentation unit; the
   modular-monolith backend keeps API, domain, application and database ownership.
4. Keep browser requests same-origin through the frontend reverse proxy. Do not add wildcard
   CORS or client secrets to static assets. Register the frontend origin's `/app/` redirect URI
   with the selected OIDC provider when browser sign-in is enabled.
5. The `web/` preview remains a limited preview, not a production SPA or a claim that all
   workflows are production-qualified. Production cutover and any future frontend framework
   still require the roadmap and architecture gates.

## Consequences

- Railway development can run four separate containers/services: Rust Core API, outbox worker,
  PostgreSQL and frontend, with the frontend depending on the API over Railway private
  networking.
- The frontend container is stateless and can be rebuilt or redeployed independently of the
  Rust API image; the static assets and proxy configuration are versioned with the repository.
- The frontend needs `ARIMA_API_UPSTREAM` configured for its environment. Local development
  continues to use the embedded `/app/` preview served by the API. Core qualification builds,
  runtime-checks and Trivy-scans the frontend image alongside the existing images.
- No additional business module or microservice is introduced by this decision; the Rust Core
  container remains a modular monolith.
