# Rust module-pattern audit

- Audit date: 2026-12-15
- Scope: every source file under `rust-api/src/` including `rust-api/src/bin/outbox-worker.rs`
- Related decision: [ADR-012: flat Rust module layout](adr/ADR-012-rust-module-layout.md)
- Verification commands: `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check`,
  `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`,
  `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features`
  (DB-backed tests require the qualification database environment; see `docs/agents/DEVELOPER-GUIDE.md` — Test environment and skip/require semantics).

## Expected module pattern

The crate is a flat modular monolith (ADR-012). Each domain module owns its HTTP routing
function (`routes()`), request/response DTOs, handler functions, SQL access and domain
invariants. Shared transport and safety primitives live in dedicated modules. There is no
separate repository-trait or service layer, by accepted decision.

| Responsibility | Current location |
|---|---|
| Process composition, shared `AppState`, service routes (health/metrics/preview/me), router nesting under `/api/v1`, middleware layer | `main.rs`, `observability.rs`, `logging.rs`, `contract.rs` |
| OIDC/JWKS authentication, principal/tenant resolution, token tests | `auth.rs` |
| Shared database pool guard, authorization-in-transaction, transaction-local tenant config, audit, idempotency key/claim/complete, SHA-256 helper | `domain.rs` |
| Shared input validation helpers (exact decimals, currency normalization, bounded text) | `validation.rs` |
| Finance, ledger, invoice posting, settlement, treasury, reports, integrity | `finance.rs`, `finance_ops.rs`, `finance_reports.rs`, `finance_statement_reports.rs`, `finance_integrity.rs`, `invoice_posting.rs`, `settlement.rs`, `supplier_advances.rs`, `treasury.rs` |
| Inventory, stock operations, procurement, organization setup | `inventory.rs`, `stock_ops.rs`, `procurement/` (`mod.rs`, `suppliers.rs`, `purchase_orders.rs`, `goods_receipts.rs`), `org_inventory_setup.rs` |
| Sales/commerce, fulfillment/returns, POS, ERP extensions | `commerce.rs`, `fulfillment/` (`mod.rs`, `shipment.rs`, `returns.rs`), `pos.rs`, `pos_close.rs`, `erp_extensions.rs`, `operations.rs` |
| AI boundary (bounded planning, provider client, read-only tools, provenance) | `ai_agent.rs`, `ai_provider.rs`, `ai_tools.rs` |
| Leased outbox delivery worker | `bin/outbox-worker.rs` |

## Findings and observations

### 1. Request-path panic risks — fixed in this branch

A production scan for `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!` found
five request/worker-path panic sites outside test code:

| Location | Finding | Resolution |
|---|---|---|
| `rust-api/src/invoice_posting.rs` (tax account validation and two journal-line pushes) | `input.tax_account_id.unwrap()` relied on an earlier `is_none()` guard | Bound `tax_account_id` once from `(tax_is_positive, input.tax_account_id)` with an explicit `UNPROCESSABLE_ENTITY` return when tax is positive and no account is supplied; all later uses pattern-match `Some` without `unwrap` |
| `rust-api/src/fulfillment/returns.rs` (`post_return`) | `warehouse.unwrap()` on an `Option` that was only constructed as `Some` for sales returns | Removed the `Option` from the selected column tuple and read the source header's `warehouse_id` in the sales branch directly |
| `rust-api/src/bin/outbox-worker.rs` (`delivery_token`) | `serde_json::to_vec(...).expect("JSON values serialize")` while signing the delivery token | Changed token construction to return `Result<String, String>` and propagate serialization/key/encode errors so the worker records a signing failure instead of panicking |

Post-fix grep confirms no `.unwrap()` or `.expect()` remains in production API request paths
or worker delivery paths; remaining occurrences are inside `#[cfg(test)]` fixtures/assertions
(e.g. `auth.rs` test OIDC helper, DB-backed test setup) or are non-panicking
`unwrap_or_else`/`unwrap_or_default` fallbacks for clock/JSON envelope safety.

### 2. Handler guards and idempotency outcome handling — centralized

Handlers obtain the pool with `domain::require_database(&state)` (returning the contract
`503 "database unavailable"` response when no pool is configured), validate the header with
`domain::require_idempotency_key(&headers, detail)` (trimmed, 8..=200 bytes per
`api/openapi.yaml`, preserving each route's existing error detail), and claim/replay through
`domain::claim_idempotency_or_replay`:

```rust
let iid = match domain::claim_idempotency_or_replay(&mut tx, p.tenant_id, idem, &request).await {
    Ok(value) => value,
    Err(response) => return response,
};
```

`require_idempotency_key` wraps `domain::idempotency_key`; `claim_idempotency_or_replay` maps
`domain::claim_idempotency` failures to `"idempotency conflict"` and unwraps
`IdempotencyResult::into_new_id()`, which returns the new claim id or converts the `Replay`
status/body directly into a `Response`. There are no `unreachable!()` macros on request paths.
`domain.rs` exhaustively matches both variants in its DB-backed test, `finance_ops.rs` keeps a
`Result<_, StatusCode>` claim helper using `domain::claim_idempotency`, and `ai_agent.rs` matches
explicitly so it can wrap replayed bodies with response provenance; both matches remain
compiler-checked if the enum gains a variant.

### 3. Error transport — consistent after migration

All HTTP domain modules now return errors through the contract layer
(`crate::contract::error_response` / `ApiError` / normalized JSON) with stable envelope fields
and request correlation:

- `finance.rs`, `inventory.rs`, and `procurement/` previously kept local
  `(StatusCode, Json<Value>)` error helpers; this branch migrated their `error(...)` helpers
  and `finance.rs::principal` to `contract::error_response`, matching the other modules.
- `contract.rs` remains the single error envelope definition (`type`, `title`, `status`,
  `code`, legacy-compatible `detail`, `trace_id`); `observability.rs` middleware preserves the
  request id and normalizes any non-contract JSON error body additively.
- `error_value` uses a non-panicking fallback and `IntoResponse for ApiError` maps status/body
  consistently. No handler embeds database error text or secrets in client responses.

### 4. Input validation and decimal safety — aligned

- Request bodies are serde `Deserialize` DTOs extracted with `Json<T>`; field-level bounds
  (idempotency key length, date string length, prompt byte limit, line counts, pagination
  bounds) are checked in handlers/contract helpers before SQL.
- Monetary and quantity values arrive as strings, are bound as parameters into PostgreSQL
  `numeric` expressions/casts, and are returned via `::text`/`to_char`-style exact formatting.
  No handler converts ledger/stock values through `f64`/`f32`.
- Dynamic SQL is limited to branch-selected table/column identifiers and wrapped with
  `sqlx::AssertSqlSafe(...)`; all values remain bound parameters.

### 5. Async discipline — no blocking in request paths

- No `std::thread`, blocking `reqwest::blocking`, `tokio::runtime::block_on`, or synchronous
  filesystem/database calls exist in request paths.
- HTTP client code (`auth.rs` JWKS fetch, `ai_provider.rs`) uses async `reqwest` with bounded
  body sizes and timeouts; SQLx uses the Tokio runtime; the outbox worker awaits Tokio timers
  and bounded concurrency (`futures` join set / max in-flight 8).
- Embedded preview assets (`include_str!`) are compile-time constants; handlers return them
  without runtime file I/O.
- Production `unsafe` is absent; the only `unsafe` block is the `#[cfg(test)]` OIDC test
  environment setup in `auth.rs`.

### 6. Composition root and module ownership — aligned with ADR-012

- `main.rs` only declares modules, builds shared state/logging/DB pool, registers service
  routes and merges domain `routes()` under `/api/v1`, and attaches the observability
  middleware. Domain rules are not defined in `main.rs`.
- Handlers share `domain.rs`/`auth.rs`/`contract.rs` primitives; cross-module coupling is
  limited to those shared primitives and existing table ownership defined in ADR-013.
- New modules must follow the same `routes()` + DTO + handler + in-transaction shared-primitive
  pattern unless a new accepted ADR changes the layout.

## Residual checks and deferrals

- Compile-time crate isolation/cross-module import linting is deferred with ADR-012 (re-review
  by 2027-06-30).
- The flat layout stores SQL inline in handlers rather than in a repository abstraction;
  transaction, tenant, idempotency and audit invariants are enforced by the shared pattern and
  reviewed per change.
- Container/release and staging hardening are tracked in ADR-014 and
  `docs/software/operations/KUBERNETES-STAGING-PLAN.md`; RLS catalog evidence is in
  `docs/software/architecture/rls-audit.md`.
