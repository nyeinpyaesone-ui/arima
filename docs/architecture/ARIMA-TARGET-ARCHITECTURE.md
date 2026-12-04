# ARIMA Target Architecture

## Status

This document defines the target architecture for the Rust migration. It is an implementation blueprint, not a declaration that every infrastructure component is already deployed. The current Rust API is a modular monolith with Axum, Tokio, SQLx, PostgreSQL connectivity, authentication, health endpoints, and domain route modules. The root production Dockerfile and Render service remain on the Python runtime pending parity and release qualification.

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

## Layer responsibilities and contracts

| Layer | Responsibility | Required boundary |
|---|---|---|
| External access | DNS, TLS, routing, request-size and rate limits | Only trusted proxy headers are accepted; TLS terminates at a controlled edge |
| Presentation | Browser UI and client integration | Calls versioned API contracts; contains no authoritative business rules |
| HTTP/API | Axum routing, extraction, response mapping | Thin transport layer; no duplicated domain rules |
| Identity/security | OIDC/JWKS verification, tenant resolution, RBAC | Fail closed; derive tenant identity from trusted claims and database mapping |
| Application | Use-case orchestration and transaction boundary | Authorize before mutation; one explicit transaction for each atomic business operation |
| Domain | Finance, inventory, procurement, POS, fulfillment and operations invariants | Pure rules where possible; no HTTP, cache, or broker dependency |
| Persistence | SQLx queries, repositories, transaction-scoped tenant context | PostgreSQL constraints and RLS enforce isolation; runtime role is non-owner and NOBYPASSRLS |
| Messaging | Outbox and broker adapters | Publish only committed events; consumers are idempotent and tolerate retries |
| Workers | Retryable asynchronous work and external integrations | Never bypass the same authorization, tenant, audit, and idempotency rules |
| Observability | Logs, metrics, traces and health | Correlation IDs; redact secrets and sensitive payloads |

## Data ownership and consistency

1. PostgreSQL is the source of truth for financial, inventory, identity-mapping, audit, and operational records.
2. Business mutations, audit events, idempotency records, and outbox events must commit atomically where they describe the same business action.
3. Posted journals, settlements, stock movements, and audit history are immutable. Corrections use explicit reversal/adjustment records.
4. Every tenant-scoped query and mutation must execute under transaction-scoped tenant context. Pooled connections must not leak tenant state.
5. Redis is optional and disposable. Cache misses or Redis outages must not change financial outcomes. Do not use Redis locks as the only correctness control.
6. The broker is optional until a concrete asynchronous workflow requires it. Do not introduce a broker merely to match the diagram.
7. Outbox delivery is at-least-once; consumers must deduplicate by stable event identity and make retries safe.

## Failure handling and resilience

- API readiness checks required dependencies; liveness remains independent of database availability.
- Database connection pools have bounded size, acquisition timeouts, and explicit shutdown behavior.
- Mutating endpoints require idempotency keys or equivalent domain uniqueness constraints.
- Retry only transient failures and only for idempotent operations; use bounded exponential backoff with jitter.
- External integrations use timeouts, bounded retries, circuit breaking where justified, and durable reconciliation for uncertain outcomes.
- Worker leases/claims must be recoverable after process termination; poison messages go to a controlled dead-letter/reconciliation path.
- Backups, restore drills, migration rollback/forward strategy, and recovery evidence are release gates.

## Security baseline

- Separate migration-owner credentials from application runtime credentials.
- Runtime database role: non-superuser, non-owner of protected tables, no BYPASSRLS, and least-privilege grants.
- Enforce tenant isolation with PostgreSQL RLS in addition to application checks.
- Validate issuer, audience, signature, expiry, and trusted tenant mapping for access tokens.
- Do not log credentials, authorization headers, payment secrets, or unrestricted personal data.
- External integration credentials are managed by deployment secret stores, never committed.
- AI or automation integrations cannot directly commit authoritative financial or inventory state outside normal use cases and policies.

## Implementation and cutover gates

| Gate | Required evidence | Current status |
|---|---|---|
| Rust API foundation | Axum service, health endpoints, PostgreSQL connectivity, route modules | Present in repository; CI qualification still required |
| Domain parity | Contract-by-contract parity against current API and business behavior | In progress; not certified |
| Persistence/security | Migration-compatible schema, RLS tests, non-owner runtime role, tenant isolation tests | Not certified |
| Finance and inventory integrity | Concurrency, idempotency, immutable posting, reconciliation and rollback tests | Not certified |
| Async processing | Transactional outbox, retry-safe workers and external adapter tests | Target design; not certified |
| Observability | Correlated structured logs, metrics, distributed traces and alertable SLOs | Partial foundation; not certified |
| Container/deployment | Multi-platform Rust image, non-root runtime, health checks and reproducible build | Rust Dockerfile exists; root production runtime remains Python |
| Recovery | Backup/restore drill, migration recovery, worker replay and reconciliation evidence | Not certified |
| Production cutover | Staging sign-off, independent review, verified image digest and explicit release approval | Blocked pending all prior gates |

## Delivery sequence

1. Stabilize the existing Rust API and PostgreSQL qualification workflow; commit and use `Cargo.lock`.
2. Establish a traceable parity matrix from existing API contracts and Python behavior to Rust handlers and tests.
3. Complete schema/RLS and transaction qualification without creating a competing migration history.
4. Complete finance, inventory, procurement, POS and fulfillment parity with concurrency and idempotency tests.
5. Add transactional outbox and Rust workers only for confirmed asynchronous use cases.
6. Add Redis only for measured cache/coordination needs; keep the API correct when Redis is unavailable.
7. Add production telemetry, SLOs, alerting, backup/restore and recovery qualification.
8. Build and scan the Rust image, validate staging, then perform a separately approved production cutover.

## Current repository constraints

- The current root `Dockerfile` and `render.yaml` still select the Python application.
- Alembic remains the active migration lineage. Do not delete it or switch the production entrypoint until an equivalent, tested migration and rollback/recovery path is approved.
- The Rust crate currently depends on Axum, Tokio, SQLx/PostgreSQL, OIDC-related JWT/JWKS support, Serde and tracing. Redis, a broker, and a standalone worker runtime are not yet wired into this crate.
- Do not claim a frontend implementation exists in this repository unless a frontend source tree is added and verified.
