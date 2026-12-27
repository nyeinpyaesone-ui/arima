# ARIMA Target Architecture

## Status and scope

This document defines the target architecture for the Rust migration. It is an implementation blueprint, not a declaration that every infrastructure component is deployed or every ERP capability is complete.

The accepted target is one Rust/Axum modular monolith. PostgreSQL remains the authoritative source of business and financial truth. Python/FastAPI and Alembic remain the compatibility and migration path until parity, recovery, and cutover gates are independently satisfied. Production (Railway `ARIMA Ops / production`, via the root Dockerfile) remains on the Python compatibility runtime; the former Render service was decommissioned on 2026-12-12.

## Architecture diagram

```mermaid
flowchart TB
  subgraph EDGE["1. External access"]
    CLIENT["Users and clients"]
    DNS["DNS and TLS"]
    PROXY["Reverse proxy / load balancer"]
    CLIENT --> DNS --> PROXY
  end

  subgraph UI["2. Presentation"]
    WEB["Web frontend"]
  end

  subgraph APP["3. Rust application — modular monolith"]
    HTTP["Axum HTTP server / API routes"]
    AUTH["Identity, authentication and authorization"]
    VALID["Request validation and contract mapping"]
    USECASE["Application services / use cases"]
    DOMAIN["Domain modules and invariants"]
    PORTS["Repository and integration ports"]
    HTTP --> AUTH
    HTTP --> VALID
    AUTH --> USECASE
    VALID --> USECASE
    USECASE --> DOMAIN
    DOMAIN --> PORTS
  end

  subgraph DATA["4. Data and messaging"]
    PG[("PostgreSQL — authoritative business state")]
    REDIS[("Redis — optional cache / coordination")]
    OUTBOX[("Transactional outbox")]
    BROKER["Message broker — optional transport"]
  end

  subgraph WORK["5. Background processing"]
    WORKER["Rust workers"]
    ADAPTER["External integration adapters"]
    BROKER --> WORKER
    WORKER --> ADAPTER
    WORKER --> PG
  end

  subgraph OBS["6. Observability"]
    TELEMETRY["Structured logs, metrics and traces"]
  end

  PROXY --> WEB --> HTTP
  PORTS --> PG
  USECASE -. "cache only; never financial truth" .-> REDIS
  USECASE --> OUTBOX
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
| Presentation | Browser UI and client integration | Embedded dependency-free preview (`web/`) is served at `/app/`; it is not a production frontend. Clients consume versioned API contracts and contain no authoritative business rules |
| HTTP/API | Axum routing, extraction and response mapping | `rust-api/src/main.rs`; keep handlers thin and avoid duplicated domain rules |
| Identity/security | OIDC/JWKS verification, tenant resolution and RBAC | `rust-api/src/auth.rs`; fail closed and derive tenant identity from trusted claims plus database mapping |
| Application/domain | Use-case orchestration and finance, inventory, procurement, POS and operations invariants | Existing modules under `rust-api/src/`; keep business rules out of transport handlers and preserve explicit transaction boundaries |
| Persistence | SQLx access, repositories and transaction-scoped tenant context | PostgreSQL plus the existing Alembic migration lineage; constraints and RLS enforce isolation; runtime role is non-owner and NOBYPASSRLS |
| Messaging | Transactional outbox and optional broker adapters | Outbox persistence/enqueue and the separate leased outbox worker (`rust-api/src/bin/outbox-worker.rs`) exist; operator dead-letter requeue script/test and bounded idempotency pruning exist; optional broker adapters and subscriptions are not implemented |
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
| Persistence/security | Migration-compatible schema, RLS tests, non-owner runtime role and tenant isolation tests | Catalog audit records 67/67 tenant tables forced RLS with USING/WITH CHECK, non-owner NOBYPASSRLS runtime/worker roles, runtime read-only global permissions and revoked idempotency/outbox mutations; staging/full ERP negative/concurrency qualification not certified |
| Finance and inventory integrity | Concurrency, idempotency, immutable posting, reconciliation and rollback tests | Source modules and foundational unit/DB tests exist; complete invariant/concurrency qualification is not certified |
| Async processing | Transactional outbox, retry-safe workers and external adapter tests | Outbox persistence/enqueue, separate leased worker, operator requeue script/test and receiver contract fixture exist; live destination/staging qualification, multi-worker behavior and full replay/reconciliation automation remain open |
| Observability | Correlated structured logs, metrics, distributed traces and alertable SLOs | Correlated JSON logs, health identity/startup/readiness and internal Prometheus metrics foundation exist; distributed traces, alerting, SLOs and load baselines remain open |
| Container/deployment | Multi-platform Rust image, non-root runtime, health checks and reproducible build | Both Rust API/worker Dockerfiles have numeric UID 10001, OCI labels, read-only smoke and pinned HIGH/CRITICAL scans; release manifest/digests and SBOM/provenance requested; staging preflight exists; exact-head image/staging qualification pending, root production runtime remains Python |
| Recovery | Backup/restore drill, migration recovery, worker replay and reconciliation evidence | Database backup/restore smoke and tested single-row operator dead-letter requeue script exist; staging worker replay/reconciliation, rollback rehearsal and full worker recovery qualification remain open |
| Production cutover | Staging sign-off, independent review, verified image digest and explicit release approval | Blocked pending all prior gates |

## Delivery sequence

1. Stabilize the Rust API and PostgreSQL qualification workflow; commit and use `Cargo.lock`.
2. Establish a traceable parity matrix from existing API contracts and Python behavior to Rust handlers and tests.
3. Complete schema/RLS and transaction qualification without creating a competing migration history.
4. Complete finance, inventory, procurement, POS and fulfillment parity with concurrency and idempotency tests.
5. Complete the outbox dispatcher and durable Rust worker lifecycle for confirmed asynchronous use cases; prove retries, crash recovery, idempotency, signatures and dead-letter reconciliation.
6. Add Redis only for measured cache/coordination needs; keep the API correct when Redis is unavailable.
7. Add production telemetry, SLOs, alerting, backup/restore and recovery qualification.
8. Build and scan the Rust image, validate staging, then perform a separately approved production cutover.

## Current repository constraints

- The current root `Dockerfile` still selects the Python application. The guided cutover to the existing Railway production environment (`ARIMA Ops / production`, which already deployed `main` successfully) was confirmed by the owner on 2026-12-12 — public URL, health endpoints, and production variables verified in the dashboards — and the GitHub Render environment was then deleted; deleting the Render service in its own dashboard remains the owner's step if not already done (`render.yaml` was removed in #37; checklist in `docs/software/operations/environment-variables.md`).
- Alembic remains the active migration lineage. Do not delete it or switch the production entrypoint until an equivalent, tested migration and rollback/recovery path is approved.
- The Rust crate currently depends on Axum, Tokio, SQLx/PostgreSQL, OIDC-related JWT/JWKS support, Serde and tracing (including JSON formatting). It also builds the standalone outbox worker binary (`rust-api/src/bin/outbox-worker.rs`); Redis and a message broker are not wired into this crate.
- `web/` is a dependency-free embedded browser preview served at `/app/`, with static fixtures and limited workflow screens; do not claim a production frontend or that all screens are wired.
- Rust images and release workflow requests emit digest-pinned artifacts with SBOM/provenance and no `:latest`; `k8s/staging/` remains intentionally non-deployable until real digests and approved narrow NetworkPolicy exceptions are supplied and `scripts/operations/staging-deploy-preflight.py` passes (the default-deny NetworkPolicy manifest is checked in).
- Work from a clean branch off `main`; old PR references and the [retired master implementation snapshot](../operations/history/MASTER-IMPLEMENTATION-PLAN.md) and [remaining implementation snapshot](../operations/history/REMAINING-IMPLEMENTATION-PLAN.md) are historical only. Verify exact-head required checks for each new head.
