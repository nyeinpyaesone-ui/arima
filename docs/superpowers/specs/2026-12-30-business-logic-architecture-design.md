# Design — Business logic architecture onto `arima` (DRAFT for owner approval)

- **Status:** Owner-approved 2026-12-30 (Approach B; first slice = versioned `.v1` event registry; alias-only compatibility). DRAFT implementation artifacts below; no code, migration, contract or deploy change has been made yet.
- **Source objective:** layered architecture (frontend → API → application → domain → infrastructure → PostgreSQL), 14 business modules, module-owned entities/use cases/endpoints/migrations/policies/events/tests with explicit inter-module interfaces and domain events, and a container split (Rust core, PostgreSQL, outbox worker, separate frontend).
- **Baseline:** `docs/software/architecture/BUSINESS-LOGIC-ARCHITECTURE.md` (verified source mapping), `ADR-009`, `ADR-010`, `ADR-012`, `ADR-014`.

## Intent and why

Close the gap between the requested clean, module-owned architecture and today's flat handlers that directly call shared `domain.rs` helpers and read/write other domains' tables in one transaction. Keep each domain independently testable without taking on microservice overhead.

## Constraints (verified)

- `ADR-009`: accepted modular monolith with bounded contexts, explicit application-service interfaces, domain-owned data, outbox for cross-domain async propagation; no microservices, broker, or second database.
- `ADR-010`: OpenAPI 3.1 normative, `/api/v1`, transaction-scoped tenant context, `Idempotency-Key`, append-only posted records, at-least-once signed webhooks.
- `ADR-012`: flat `rust-api/src/*.rs` single-crate layout deferred through 2027-06-30; **cross-module DB writes require explicit domain/ADR review**; **adding another deployable requires an accepted ADR**.
- `ADR-014`: only `arima-api` and `outbox-worker` images are defined; digest-pinned staging preflight rejects placeholder digests.
- Current wiring: 24 module `.routes()` merged once in `rust-api/src/main.rs`; 38 Alembic revisions on one head `0037_ap_hold_segregation`; 6 unversioned outbox event types emitted only by `enqueue_outbox` in `erp_extensions.rs`; `web/` embedded via `include_str!`.
- Remote-only verification for this workspace (`railway sandbox ssh --id 18515aeb-b97e-45a0-a752-4e95db0456e6`); no local builds/tests.

## Approaches

| | Approach | What it delivers | Trade-off |
|---|---|---|---|
| **A (recommended)** | **Module-owned interfaces inside the accepted monolith** | Explicit per-domain application-service functions (`<domain>::service`) that own their tables and transactions; cross-module calls go through those functions or registered `.v1` outbox events; versioned event constants and consumer contracts in one shared registry; per-domain tests; no container change | Diverges from the objective's separate frontend container (§5); respects ADR-012/ADR-014 |
| **B** | **Cargo workspace + separate frontend container now** | Per-domain crates for compile-time isolation; dedicated frontend image/manifest; supersede ADR-012 and amend ADR-014 | Large build/CI/release/staging surface while v0.1.0 cutover and staging gates remain open |
| **C** | **Documentation-only** | Keep the mapping doc and handoff drafts; no implementation | Does not satisfy the objective |

**Owner decision (2026-12-30): Approach B** — workspace + separate frontend container, with the `.v1` event registry as the first vertical slice and **alias-only compatibility** for the 6 existing unversioned event types. Approach B requires an ADR that supersedes `ADR-012` and amends `ADR-014` before the workspace split or frontend deployable lands. Because this covers multiple independent subsystems, implementation is split into separate plans, each producing working software: (1) versioned `.v1` event registry + alias-only compatibility + owner-module interfaces for one vertical slice, (2) separate frontend container + ADR-012/014 updates, (3) Cargo workspace split by bounded context.

## Design (Approach B, staged)

1. **Event contracts first (owner's chosen slice):** add a single versioned event registry in `rust-api/src/` defining `.v1` domain event types and payload schemas; map the 6 existing `erp_extensions.rs` strings to `.v1` names through an explicit alias table (alias-only compatibility: old and `.v1` names resolve to the same contract; new emissions use `.v1`, no dual-emit). Existing dead-letter replay and worker delivery keep working. Verify with unit tests for event-name uniqueness, payload shape, alias resolution, and replay compatibility.
2. **Owner-module interfaces:** for each targeted vertical slice, add a module-owned service function (e.g. `inventory::service::issue_stock`, `finance::service::post_journal`) that encapsulates its tables, permissions, audit, idempotency and transaction; callers in other modules invoke that function inside the caller's `sqlx::Transaction` rather than issuing cross-module SQL. No separate repository-trait layer (ADR-012).
3. **Migration ownership:** keep the single Alembic lineage; add a proposed table-ownership index (`docs/software/architecture/module-schema-ownership.md`, new file in a later slice) mapping every table to its owning bounded context, updated by each migration PR.
4. **Tests per slice:** Rust DB-backed tests for owner-module invariants, cross-tenant denial, duplicate/idempotency, and outbox event emission; OpenAPI coverage and release-metadata checks unchanged.
5. **Verification:** remote-only fmt/clippy/test/qualification via Railway sandbox SSH on the exact branch head; no local builds or deploys.

## Non-goals / anti-goals

- No microservices, second database, or message broker (ADR-009 remains in force).
- No React SPA or production Rust cutover; the frontend container serves the existing `web/` assets only.
- No new features for missing ERP capabilities (payroll, CRM pipeline, costing, valuation, picking) unless a separate vertical slice is approved.
- No changes to `api/openapi.yaml` routes unless a slice adds an endpoint.

## Decisions recorded (owner, 2026-12-30)

1. **Approach B** — Cargo workspace split and separate frontend container, staged across separate plans; superseding `ADR-012` and amending `ADR-014` is part of those plans, not implicit approval to deploy.
2. **First slice** — versioned `.v1` event registry (then owner-module interfaces where cross-module writes exist today).
3. **Event compatibility** — alias-only: old unversioned names remain accepted via the registry; new emissions use `.v1`; no dual-emit.

Implementation plan: `docs/superpowers/plans/2026-12-30-versioned-domain-events.md` for the first slice. Workspace split and frontend container each get a follow-on plan with its own ADR update and remote verification.
