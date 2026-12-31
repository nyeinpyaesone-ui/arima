# ARIMA Target Architecture

## Status and scope

This document defines the target architecture for the Rust migration. It is an implementation blueprint, not a declaration that every infrastructure component is deployed or every ERP capability is complete.

The accepted target is one Rust/Axum modular monolith with four logical layers (API, Application, Domain, Infrastructure), fourteen business modules (Identity, Organization, Finance, Sales, Procurement, Inventory, Warehouse, POS, Manufacturing, HR, CRM, Reporting, Integrations, Audit) and a four-container deployment topology: Rust Core container, PostgreSQL container, outbox-worker container and frontend container. [ADR-018](adr/ADR-018-fourteen-module-layered-architecture.md) records this target and supersedes ADR-012's flat-layout direction in stages; [module-ownership.md](module-ownership.md) maps files, tables, permissions, events and tests to the fourteen modules.

PostgreSQL remains the authoritative source of business and financial truth. Python/FastAPI and Alembic remain the compatibility and migration path until parity, recovery, and cutover gates are independently satisfied. Production (Railway `ARIMA Ops / production`, via the root Dockerfile) remains on the Python compatibility runtime; the former Render service was decommissioned on 2026-12-12.

## Architecture diagram

```mermaid
flowchart TB
  subgraph EDGE["1. External access"]
    CLIENT["Users and clients"]
    DNS["DNS and TLS"]
    PROXY["Reverse proxy / load balancer"]
    CLIENT --> DNS --> PROXY
  end

  subgraph UI["2. Frontend container — nginx static preview"]
    WEB["web/ assets + same-origin API proxy"]
  end

  subgraph APP["3. Rust Core container — modular monolith"]
    HTTP["API layer: Axum routes, validation, contract mapping"]
    AUTH["Identity platform: OIDC/JWKS, RBAC, tenant context"]
    USECASE["Application layer: use cases, transactions, authorization"]
    DOMAIN["Domain layer: 14 modules, rules and invariants"]
    PORTS["Infrastructure layer: SQLx, outbox enqueue, adapters"]
    HTTP --> AUTH
    HTTP --> USECASE
    AUTH --> USECASE
    USECASE --> DOMAIN
    DOMAIN --> PORTS
  end

  subgraph DATA["4. Data and messaging"]
    PG[("PostgreSQL container — authoritative business state")]
    REDIS[("Redis — optional cache / coordination")]
    OUTBOX[("Transactional outbox table")]
    BROKER["Message broker — optional transport"]
  end

  subgraph WORK["5. Outbox worker container"]
    WORKER["Leased outbox worker + webhook delivery"]
    ADAPTER["External integration adapters"]
    WORKER --> ADAPTER
    WORKER --> PG
  end

  subgraph OBS["6. Observability"]
    TELEMETRY["Structured logs, metrics and traces"]
  end

  PROXY --> WEB --> HTTP
  PORTS --> PG
  USECASE -. "cache only; never financial truth" .-> REDIS
  PORTS --> OUTBOX
  PG -. "worker claims/acks via SECURITY DEFINER functions" .-> WORKER
  OUTBOX -. "publish after commit" .-> BROKER
  HTTP -.-> TELEMETRY
  WORKER -.-> TELEMETRY
  PG -.-> TELEMETRY
  REDIS -.-> TELEMETRY
  BROKER -.-> TELEMETRY
```

## Layer responsibilities and implementation alignment

| Layer | Responsibility | Repository alignment and required boundary |
|---|---|---|
| External access | DNS, TLS, routing, request-size and rate limits | Deployment/edge configuration; accept only trusted proxy headers and terminate TLS at a controlled edge |
| Presentation | Browser UI and client integration | `web/` preview is served by the separate frontend container (`web/Dockerfile`, ADR-017) at `/app/` with same-origin proxies for `/api/`, `/health/` and `/app/config.json`; the Rust API keeps embedded `/app/` only for local development. It is not a production SPA. Clients consume versioned API contracts and contain no authoritative business rules |
| HTTP/API | Axum routing, extraction and response mapping | `rust-api/src/main.rs` merges 27 module routers under `/api/v1`; `validation.rs`, `contract.rs`, `observability.rs`, `logging.rs`; keep handlers thin and avoid duplicated domain rules |
| Identity/security | OIDC/JWKS verification, tenant resolution and RBAC | `rust-api/src/auth.rs`, `domain.rs`; fail closed and derive tenant identity from trusted claims plus database mapping |
| Application/domain | Use-case orchestration and the fourteen business modules' invariants | Existing modules under `rust-api/src/` mapped in `module-ownership.md`; each module owns its endpoints, use cases, domain rules, tables, permissions, events and tests; cross-module calls use owner-module interfaces or versioned events rather than direct table writes |
| Persistence | SQLx access, repositories and transaction-scoped tenant context | PostgreSQL container plus the existing Alembic lineage (39 revisions, single head `0038_erp_crm_mfg_ext`); every table has one owner in `module-ownership.md`; constraints and forced RLS enforce isolation; runtime role is non-owner and NOBYPASSRLS |
| Messaging | Transactional outbox and optional broker adapters | Outbox persistence/enqueue and the separate leased outbox worker container (`rust-api/src/bin/outbox-worker.rs`) exist; operator dead-letter requeue script/test and bounded idempotency pruning exist; versioned `.v1` event registry is the owner-approved first slice and not yet on `origin/main`; optional broker adapters and subscriptions are not implemented |
| Workers | Retryable asynchronous work and external integrations | Only the outbox worker entrypoint exists at `rust-api/src/bin/outbox-worker.rs`; additional standalone workers remain target capability only and require an accepted ADR |
| Observability | Logs, metrics, traces and health | Correlated JSON logs (`X-Request-Id`/`trace_id`), `/health/startup|live|ready` identity and internal Prometheus `/metrics` exist as a foundation; distributed traces, SLOs, alerting and load baselines remain qualification work |

## Data ownership and consistency

1. PostgreSQL is the source of truth for financial, inventory, identity-mapping, audit and operational records.
2. Business mutations, audit events, idempotency records and outbox events must commit atomically when they describe the same business action.
3. Posted journals, settlements, stock movements and audit history are immutable. Corrections use explicit reversal or adjustment records.
4. Every tenant-scoped query and mutation executes under transaction-scoped tenant context. Pooled connections must not leak tenant state.
5. Redis is optional and disposable. Cache misses or Redis outages must not change financial outcomes. Redis locks must never be the sole correctness control.
6. A broker is optional until a concrete asynchronous workflow requires it. Do not introduce one merely to match the diagram.
7. Outbox delivery is at-least-once; consumers deduplicate by stable event identity and make retries safe.

## Failure handling and resilience

- API readiness checks required dependencies; liveness remains independent of database availability.
- Database connection pools have bounded size, acquisition timeouts and explicit shutdown behavior.
- Mutating endpoints require idempotency keys or equivalent domain uniqueness constraints.
- Retry only transient failures and only for idempotent operations; use bounded exponential backoff with jitter.
- External integrations use timeouts, bounded retries, circuit breaking where justified, and durable reconciliation for uncertain outcomes.
- Worker leases/claims must recover after process termination; poison messages go to a controlled dead-letter/reconciliation path.
- Backups, restore drills, migration recovery and worker replay evidence are release gates.

## Security baseline

- Separate migration-owner credentials from application runtime credentials.
- Runtime database role: non-superuser, non-owner of protected tables, no BYPASSRLS and least-privilege grants.
- Enforce tenant isolation with PostgreSQL RLS in addition to application checks.
- Validate issuer, audience, signature, expiry and trusted tenant mapping for access tokens.
- Do not log credentials, authorization headers, payment secrets or unrestricted personal data.
- External integration credentials are managed by deployment secret stores, never committed.
- AI or automation integrations cannot directly commit authoritative financial or inventory state outside normal use cases and policies. AI runs/proposals carry server-assigned immutable `ai_generated` provenance; tool execution uses the read-only `arima_ai` role only when `ARIMA_DB_AI_URL` is set and otherwise falls back to the shared runtime DB pool (see `docs/software/operations/environment-variables.md` and the AI coordinator boundary in `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`) with allowlist/strict-schema/no-write-tool controls.

## Implementation and cutover gates

| Gate | Required evidence | Current status |
|---|---|---|
| Rust API foundation | Axum service, health endpoints, PostgreSQL connectivity and route modules | Present in repository; exact-head CI qualification is required for each proposed head |
| Domain parity | Contract-by-contract parity against current API and business behavior | In progress; not certified |
| Persistence/security | Migration-compatible schema, RLS tests, non-owner runtime role and tenant isolation tests | Development deployment verification at head `0038_erp_crm_mfg_ext` recorded 86/86 tenant-owned tables with forced RLS, non-owner NOBYPASSRLS runtime/worker roles, runtime read-only global permissions and revoked idempotency/outbox mutations; the catalog-driven RLS audit enforces full coverage; staging/full ERP negative/concurrency qualification not certified |
| Finance and inventory integrity | Concurrency, idempotency, immutable posting, reconciliation and rollback tests | Source modules and foundational unit/DB tests exist; complete invariant/concurrency qualification is not certified |
| Async processing | Transactional outbox, retry-safe workers and external adapter tests | Outbox persistence/enqueue, separate leased worker, operator requeue script/test and receiver contract fixture exist; live destination/staging qualification, multi-worker behavior and full replay/reconciliation automation remain open |
| Observability | Correlated structured logs, metrics, distributed traces and alertable SLOs | Correlated JSON logs, health identity/startup/readiness and internal Prometheus metrics foundation exist; distributed traces, alerting, SLOs and load baselines remain open |
| Container/deployment | Four-container topology: Rust Core, PostgreSQL, outbox worker, frontend; reproducible images and health checks | Both Rust API/worker Dockerfiles have numeric UID 10001, OCI labels, read-only smoke and pinned HIGH/CRITICAL scans; dedicated `web/Dockerfile` static nginx frontend image is built, runtime-checked and scanned in qualification CI (ADR-017); release manifest/digests and SBOM/provenance requested; staging preflight exists; exact-head image/staging qualification pending, root production runtime remains Python |
| Recovery | Backup/restore drill, migration recovery, worker replay and reconciliation evidence | Database backup/restore smoke and tested single-row operator dead-letter requeue script exist; staging worker replay/reconciliation, rollback rehearsal and full worker recovery qualification remain open |
| Production cutover | Staging sign-off, independent review, verified image digest and explicit release approval | Blocked pending all prior gates |

## Delivery sequence

1. Stabilize the Rust API and PostgreSQL qualification workflow; commit and use `Cargo.lock`.
2. Establish a traceable parity matrix from existing API contracts and Python behavior to Rust handlers and tests.
3. Complete schema/RLS and transaction qualification without creating a competing migration history.
4. Deliver the owner-approved module boundaries in stages (ADR-018): versioned `.v1` event registry with alias-only compatibility, owner-module application interfaces for cross-module writes, then the Cargo workspace split by bounded context.
5. Complete finance, inventory, procurement, POS and fulfillment parity with concurrency and idempotency tests.
6. Complete the outbox dispatcher and durable Rust worker lifecycle for confirmed asynchronous use cases; prove retries, crash recovery, idempotency, signatures and dead-letter reconciliation.
7. Add Redis only for measured cache/coordination needs; keep the API correct when Redis is unavailable.
8. Add production telemetry, SLOs, alerting, backup/restore and recovery qualification.
9. Build and scan the Rust Core, outbox worker and frontend images, validate staging, then perform a separately approved production cutover.

## Current repository constraints

- The current root `Dockerfile` still selects the Python application. The guided cutover to the existing Railway production environment (`ARIMA Ops / production`, which already deployed `main` successfully) was confirmed by the owner on 2026-12-12 — public URL, health endpoints, and production variables verified in the dashboards — and the GitHub Render environment was then deleted; deleting the Render service in its own dashboard remains the owner's step if not already done (`render.yaml` was removed in #37; checklist in `docs/software/operations/environment-variables.md`).
- Alembic remains the active migration lineage. Do not delete it or switch the production entrypoint until an equivalent, tested migration and rollback/recovery path is approved.
- The Rust crate currently depends on Axum, Tokio, SQLx/PostgreSQL, OIDC-related JWT/JWKS support, Serde and tracing (including JSON formatting). It also builds the standalone outbox worker binary (`rust-api/src/bin/outbox-worker.rs`); Redis and a message broker are not wired into this crate.
- `web/` is a dependency-free browser preview with static fixtures and limited workflow screens, served at `/app/` by the separate nginx frontend container in deployment (ADR-017) and embedded in the Rust API only for local development; do not claim a production SPA or that all screens are wired.
- Rust images and release workflow requests emit digest-pinned artifacts with SBOM/provenance and no `:latest`; `k8s/staging/` remains intentionally non-deployable until real digests and approved narrow NetworkPolicy exceptions are supplied and `scripts/operations/staging-deploy-preflight.py` passes (the default-deny NetworkPolicy manifest is checked in).
- Work from a clean branch off `main`; old PR references and the [retired master implementation snapshot](../operations/history/MASTER-IMPLEMENTATION-PLAN.md) and [remaining implementation snapshot](../operations/history/REMAINING-IMPLEMENTATION-PLAN.md) are historical only. Verify exact-head required checks for each new head.
