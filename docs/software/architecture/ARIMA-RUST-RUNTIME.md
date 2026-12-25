# ARIMA Rust ERP runtime

This document is the single runtime map for the existing ARIMA Rust implementation. It consolidates the runtime contract without introducing parallel modules, duplicate tables, or a second migration history.

## Runtime contract

| Concern | Canonical implementation | Boundary |
|---|---|---|
| Runtime | Rust stable, Tokio, Axum | One modular-monolith API process; the local development topology may run two identical instances behind Nginx. |
| Database access | PostgreSQL through SQLx | PostgreSQL is authoritative. Rust connects with `RUST_DATABASE_URL`; use a native `postgres://` or `postgresql://` URL. |
| Schema evolution | Existing Alembic migration lineage | Keep `alembic.ini` and `migrations/versions/` as the canonical schema history. Do not create duplicate SQLx migrations for existing tables. |
| Identity | OIDC discovery / JWKS | Verify issuer, audience, signature, expiry and subject; resolve the external identity to an active local user and tenant. |
| Authorization | Tenant-scoped RBAC and PostgreSQL RLS | Derive permissions from local role assignments. Set tenant context transaction-locally; never trust user-editable JWT metadata for authorization. |
| Finance | Double-entry ledger, journals, invoice posting and settlement | Use PostgreSQL numeric values for money; post business and ledger effects atomically. |
| Inventory | Receipts, issues, reservations, transfers and adjustments | Use the existing inventory and stock-operation handlers and tenant-scoped records. |
| ERP workflows | Procurement, sales/commerce, fulfillment, returns, POS and treasury | Extend the existing domain modules and API contracts; do not create a second implementation of an existing workflow. |
| Operations | Audit events, idempotency, liveness, readiness and internal metrics | Write audit and idempotency records in the same transaction as the business mutation. Readiness checks PostgreSQL; liveness/startup do not. Idempotency pruning and dead-letter requeue are operator-only, bounded, tenant-scoped and audited; runtime/worker roles cannot perform them through API privileges. |

## Existing source map

- Application composition and process startup: `rust-api/src/main.rs`
- OIDC/JWKS verification and local identity resolution: `rust-api/src/auth.rs`
- Shared authorization, tenant context, audit and idempotency primitives: `rust-api/src/domain.rs`
- Accounting and ledger: `finance.rs`, `finance_ops.rs`, `finance_integrity.rs`, `finance_reports.rs`, `finance_statement_reports.rs`
- Invoice posting and settlements: `invoice_posting.rs`, `settlement.rs`
- Inventory and stock operations: `inventory.rs`, `stock_ops.rs`, `org_inventory_setup.rs`
- Procurement: `procurement/` — `mod.rs` (input types, shared helpers, router) with `suppliers.rs`, `purchase_orders.rs`, `goods_receipts.rs`
- Sales/commerce and fulfillment/returns: `commerce.rs`, `fulfillment/` — `mod.rs` (input types, shared helpers, router) with `shipment.rs`, `returns.rs`
- POS and shift close: `pos.rs`, `pos_close.rs`
- Treasury: `treasury.rs`
- Shared operational documents and operational routes: `operations.rs`
- AI planner, provider and read-only tools: `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs` (bounded, provenance-tagged, no write tools; uses the read-only `arima_ai` pool when `ARIMA_DB_AI_URL` is set and otherwise falls back to the main runtime pool — see `docs/software/operations/environment-variables.md` and the AI coordinator boundary in `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md`)
- API contract and transport/observability primitives: `contract.rs`, `observability.rs`, `logging.rs` and `api/openapi.yaml`
- Durable outbox worker: `rust-api/src/bin/outbox-worker.rs` (operator requeue script: `scripts/operations/requeue-outbox-dead-letter.sh`)

The modules above are already registered by the single router in `main.rs`. Add new behavior to the owning module and shared domain primitives; do not register duplicate routes or copy domain logic into another module.

## Database and tenant safety rules

1. Keep the Alembic migration chain intact and apply it through the existing bootstrap path before starting Rust services.
2. Use the runtime database role for API traffic. Migration and administrator credentials must not be embedded in the API process.
3. Establish tenant context with transaction-local `set_config('app.tenant_id', ..., true)`; do not use session-persistent tenant state with pooled connections.
4. Keep forced RLS policies and least-privilege grants as the database enforcement boundary. Application filters are additional defense, not a replacement.
5. Keep authorization attributes in trusted server-managed claims or local RBAC tables. Reject `user_metadata` as an authorization source.
6. Keep business writes, audit events and idempotency completion in one database transaction. A failed audit/idempotency write must fail the business operation.
7. Use exact PostgreSQL `numeric` arithmetic for financial amounts. Do not convert money to binary floating point.
8. Do not add a new migration for a table or policy that already exists in the Alembic history. For schema changes, inspect the current migration head and existing policies first, then add one forward-only Alembic migration.

## Build, setup and run

The canonical local workflow is:

```bash
bash scripts/arima-rust.sh setup
bash scripts/arima-rust.sh build
bash scripts/arima-rust.sh check
bash scripts/arima-rust.sh up
bash scripts/arima-rust.sh logs
bash scripts/arima-rust.sh down
```

- `setup` provisions the existing local PostgreSQL roles and applies the existing Alembic lineage.
- `build` compiles the locked Rust release binary.
- `check` runs formatting, Clippy and PostgreSQL-backed Rust tests.
- `up` provisions the local stack, builds the binary, starts both API instances and verifies the Nginx health route.
- `down` stops the API/proxy containers without deleting the PostgreSQL volume.

The committed `rust-api/Cargo.lock` and `--locked` build/test commands are the reproducibility boundary. Do not broaden dependency versions or regenerate the lockfile casually.

## Health and observability contract

- `GET /health/live`: process liveness only; it must remain independent of PostgreSQL availability.
- `GET /health/startup`: process initialization complete and HTTP serving; no database dependency.
- `GET /health/ready`: readiness; returns success only when the configured PostgreSQL connection can execute a bounded `SELECT 1`; failure returns `503` with a `not_ready` health payload.
- Health responses include `status`, `version` and the non-secret build `revision`.
- `GET /metrics`: internal Prometheus text metrics for build identity, bounded HTTP request/latency/error counters, database readiness and pool size/idle/max. It is never exposed publicly and does not call worker-only outbox metrics functions.
- Request correlation uses `X-Request-Id`; error responses carry a stable envelope plus matching `trace_id`, and structured JSON logging is the default (`ARIMA_LOG_FORMAT=text` for local text output).
- `GET /api/v1/me`: authenticated identity and effective permission view.

## Qualification and release boundary

Rust Core qualification is **exact-head**: check the required checks (`Rust compile and release build`, `Rust and PostgreSQL qualification`) on the current PR SHA and verify critical DB-backed tests were not skipped; historical runs, zero-job/`startup_failure` observations or stale-head successes are not current evidence. `security-scans.yml` is path-filtered to lockfile/manifest/Dockerfile/policy changes, so its green runs apply only to those exact heads. PHP integration qualification is likewise commit-specific until Composer and PHPUnit execute.

Images and release artifacts follow ADR-014: numeric UID 10001, OCI labels, read-only/dropped-capability smoke, pinned cargo-audit/Trivy HIGH/CRITICAL scans, version-only GHCR tags captured as digests in `release-manifest.json`, and SBOM/provenance requests. Staging manifests remain zero-digest templates until the operator pins real digests and supplies approved narrow NetworkPolicy exceptions; the default-deny NetworkPolicy manifest is checked in and `scripts/operations/staging-deploy-preflight.py` must pass.

Keep the Python API and current production deployment unchanged until Rust API parity, security review, staging smoke tests, backup/restore, rollback and operational ownership are independently evidenced. This document does not authorize a production deployment or hosted identity-provider mutation.
