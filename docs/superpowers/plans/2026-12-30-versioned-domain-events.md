# Versioned Domain Events Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Introduce a versioned `.v1` domain event contract registry with alias-only compatibility for the 6 existing unversioned outbox event types, and route all `enqueue_outbox` emissions through it.

**Architecture:** Approach B, first vertical slice (owner-approved 2026-12-30). Keep the current single-crate runtime for this increment; the Cargo workspace split and separate frontend container are follow-on plans with their own ADR updates. The outbox worker continues to deliver signed webhooks from `integration_outbox` without a broker or new deployable.

**Tech Stack:** Rust 1.100.1 (edition 2024), Axum, SQLx 0.9 (Postgres-only), PostgreSQL 17, Alembic, `jsonwebtoken` (`rust_crypto`), `serde_json`.

**Spec:** `docs/superpowers/specs/2026-12-30-business-logic-architecture-design.md` (owner decisions: Approach B; `.v1` first; alias-only compatibility).

## Global Constraints

- Bin-only `rust-api/` crate; `Cargo.lock` committed; every Cargo command uses `--locked`. `cargo clippy -D warnings` fails on unused `pub` items: add targeted `#[allow(dead_code)]` plus tests to not-yet-wired items.
- **Never run local builds/tests/qualification in `~/workspace/arima`.** Verify remotely via `railway sandbox ssh --id 18515aeb-b97e-45a0-a752-4e95db0456e6 -- '<command>'` (`/usr/local/bin/arima-cargo`, `/root/.arima-sandbox.env`, warm `CARGO_TARGET_DIR`), checking `git log -1` first. Skipped or unobserved output is not a pass.
- Alembic `migrations/` is the single schema lineage; no SQLx migrations, no schema change in this slice.
- Alias-only compatibility: legacy unversioned names resolve to the same `.v1` contract; new emissions use `.v1`; **no dual-emit**.
- No route additions or `api/openapi.yaml` changes; no `web/` changes; no commits/pushes/deploys without owner approval.
- Non-negotiables: tenant scope + transaction-local tenant context, exact `NUMERIC`, zero-padded 64-char lowercase SHA-256 hex, at-least-once outbox delivery, audit on sensitive mutations, fail-closed authorization.

## Review Focus

| Failure mode (uncovered by task tests) | Test that pins it | Owner task |
|---|---|---|
| Legacy dead-letter replay using an unversioned event type fails after the rename | `legacy_event_type_aliases_to_v1_contract` + `signed_delivery_token_preserves_legacy_event_type` | Task 1 / Task 2 |
| Ambiguous or duplicate `.v1` names / aliases silently route to the wrong contract | `all_event_names_and_aliases_are_unique` | Task 1 |
| Arbitrary string passed to `enqueue_outbox` creates an unregistered event | Typed `event: DomainEvent` parameter + `unknown_event_type_is_not_resolved` | Task 1 / Task 2 |
| Cross-tenant outbox claim or replay escapes tenant scope | Remote qualification `arima_outbox_*` tenant isolation tests | Task 3 |
| Existing 6 event payload shapes changed without a new version | Not pinned in this slice: payload JSON is unchanged and remains producer-owned; payload schemas belong to the follow-on event-contract plan | Out of scope |

---

### Task 1: Versioned event contract registry

**Files:**
- Create: `rust-api/src/domain_events.rs`
- Modify: `rust-api/src/main.rs` (declare `mod domain_events;` alongside existing module declarations)

**Interfaces:**
- Consumes: none.
- Produces:
  - `pub enum DomainEvent` with 6 variants: `PeopleEmployeeCreated`, `PeopleAttendanceRecorded`, `ManufacturingBomCreated`, `ManufacturingBomActivated`, `ManufacturingWorkOrderCreated`, `ManufacturingWorkOrderReleased`.
  - `pub fn canonical_event_type(event: DomainEvent) -> &'static str` returning `people.employee.created.v1`, `people.attendance.recorded.v1`, `manufacturing.bom.created.v1`, `manufacturing.bom.activated.v1`, `manufacturing.work_order.created.v1`, `manufacturing.work_order.released.v1`.
  - `pub fn resolve_event_type(name: &str) -> Option<DomainEvent>` accepting both canonical `.v1` names and the exact 6 legacy unversioned strings.
  - `pub fn aggregate_type(event: DomainEvent) -> &'static str` returning the current `aggregate_type` literals verbatim: `employee`, `attendance_entry`, `bill_of_material`, `bill_of_material`, `work_order`, `work_order` (in `DomainEvent::ALL` order).

- [ ] **Step 1: Write the failing test module in `rust-api/src/domain_events.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_event_names_and_aliases_are_unique() {
        let all = DomainEvent::ALL;
        let canonical: Vec<_> = all.iter().map(|e| canonical_event_type(*e)).collect();
        assert_eq!(canonical.len(), 6);
        assert_eq!(canonical.iter().collect::<std::collections::HashSet<_>>().len(), 6);
        for event in all {
            assert!(canonical_event_type(event).ends_with(".v1"));
            assert_eq!(resolve_event_type(canonical_event_type(event)), Some(event));
        }
    }

    #[test]
    fn legacy_event_type_aliases_to_v1_contract() {
        let aliases = [
            ("people.employee.created", DomainEvent::PeopleEmployeeCreated),
            ("people.attendance.recorded", DomainEvent::PeopleAttendanceRecorded),
            ("manufacturing.bom.created", DomainEvent::ManufacturingBomCreated),
            ("manufacturing.bom.activated", DomainEvent::ManufacturingBomActivated),
            ("manufacturing.work_order.created", DomainEvent::ManufacturingWorkOrderCreated),
            ("manufacturing.work_order.released", DomainEvent::ManufacturingWorkOrderReleased),
        ];
        for (legacy, expected) in aliases {
            assert_eq!(resolve_event_type(legacy), Some(expected));
            assert_eq!(canonical_event_type(expected), format!("{legacy}.v1"));
        }
    }

    #[test]
    fn unknown_event_type_is_not_resolved() {
        assert_eq!(resolve_event_type("people.employee.created.v2"), None);
        assert_eq!(resolve_event_type(""), None);
    }
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- domain_events` (remote only, per Global Constraints).
Expected: FAIL to compile (`mod domain_events` / missing symbols).

- [ ] **Step 3: Implement `rust-api/src/domain_events.rs`**

Define `DomainEvent` with `#[derive(Debug, Clone, Copy, PartialEq, Eq)]` and `pub const ALL: [DomainEvent; 6]`, implement `canonical_event_type`, `resolve_event_type` (single `match` over canonical and legacy names), and `aggregate_type` using the exact literals currently passed to `enqueue_outbox` in `erp_extensions.rs`. Add `#[allow(dead_code)]` on items not yet referenced outside tests. Declare `mod domain_events;` in `main.rs`.

- [ ] **Step 4: Run the test to verify it passes**

Run: `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- domain_events` (remote only).
Expected: 3 passed, 0 failed.

- [ ] **Step 5: Commit**

```bash
git add rust-api/src/domain_events.rs rust-api/src/main.rs
git commit -m "feat(events): add versioned .v1 domain event registry with alias-only compatibility"
```

### Task 2: Route outbox producers and delivery signature through the registry

**Files:**
- Modify: `rust-api/src/erp_extensions.rs` (`enqueue_outbox` and its 6 call sites; dead-letter replay path)
- Modify: `rust-api/src/bin/outbox-worker.rs` (add legacy/canonical alias test only; no delivery behavior change)

**Interfaces:**
- Consumes: `domain_events::{DomainEvent, canonical_event_type, resolve_event_type, aggregate_type}` from Task 1.
- Produces: `enqueue_outbox(tx, tenant, event: DomainEvent, aggregate_id: Uuid, payload: Value) -> Result<(), sqlx::Error>` writing `canonical_event_type(event)` and `aggregate_type(event)`; worker `delivery_token(&Event, &str)` unchanged.

- [ ] **Step 1: Write the failing tests**

In `rust-api/src/erp_extensions.rs` `mod tests` (DB-backed, matching the `inventory.rs` fixture pattern):

```rust
#[tokio::test]
async fn enqueue_outbox_writes_canonical_v1_event_type_and_aggregate() {
    // Connect to ARIMA_DB_ADMIN_URL and RUST_DATABASE_URL (or DATABASE_URL),
    // insert an isolated tenant, call enqueue_outbox with DomainEvent::PeopleEmployeeCreated
    // inside a runtime-role transaction, commit, assert the integration_outbox row has
    // event_type="people.employee.created.v1" and aggregate_type="employee", then clean up
    // the outbox row and tenant.
}
```

In `rust-api/src/bin/outbox-worker.rs` `mod tests`, add:

```rust
#[test]
fn signed_delivery_token_preserves_legacy_event_type() {
    let event = Event {
        id: Uuid::new_v4(),
        tenant_id: Uuid::new_v4(),
        event_type: "people.employee.created".to_owned(),
        aggregate_type: "employee".to_owned(),
        aggregate_id: Uuid::new_v4(),
        payload: json!({"employee_number":"E-1001"}),
        occurred_at: "2026-12-30T00:00:00Z".to_owned(),
        attempts: 1,
        lease_token: Uuid::new_v4(),
    };
    let secret = "qualification-webhook-secret-with-more-than-32-bytes";
    let token = delivery_token(&event, secret).expect("token must be signed");
    let claims = decode::<DeliveryClaims>(
        &token,
        &DecodingKey::from_secret(secret.as_bytes()).expect("valid test secret"),
        &Validation::new(Algorithm::HS256),
    )
    .expect("token must decode");
    assert_eq!(claims.claims.event_type, "people.employee.created");
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- enqueue_outbox_writes_canonical_v1_event_type_and_aggregate signed_delivery_token_preserves_legacy_event_type` (remote only).
Expected: FAIL to compile (`enqueue_outbox` still takes `&str`, not `DomainEvent`); the worker alias test passes.

- [ ] **Step 3: Implement producer wiring**

Change `enqueue_outbox` to take `event: DomainEvent` (drop `event_type: &str` and `aggregate_type: &str` args), bind `canonical_event_type(event)` and `aggregate_type(event)`. Replace all 6 literal event-type/aggregate-type argument pairs with the corresponding `DomainEvent::*` variant. Leave the dead-letter replay path untouched so legacy queued rows replay verbatim under alias-only compatibility.

- [ ] **Step 4: Run fmt, clippy, tests, coverage**

Run (remote only): `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check`, `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`, `cargo test --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features`, `bash scripts/qualification/check-openapi-coverage.sh`.
Expected: all exit 0; no new routes; no OpenAPI diff.

- [ ] **Step 5: Commit**

```bash
git add rust-api/src/erp_extensions.rs rust-api/src/bin/outbox-worker.rs
git commit -m "feat(events): emit versioned .v1 outbox events with legacy alias compatibility"
```

### Task 3: Remote qualification on the exact head

**Files:**
- None (verification only)

- [ ] **Step 1: Verify remote branch/commit matches local head**

Run: `railway sandbox ssh --id 18515aeb-b97e-45a0-a752-4e95db0456e6 -- 'git -C /work/arima-refactor-check log -1 --oneline'` (or the designated verification worktree).
Expected: same commit as `git log -1 --oneline` locally.

- [ ] **Step 2: Run full remote qualification**

Run: `arima-cargo` + `/root/run-refactor-base-verify.sh` equivalent chain (fmt, clippy, DB-backed `cargo test`, outbox qualification, OpenAPI coverage) detached to a sandbox log file; read the completed log.
Expected: `FMT_EXIT=0`, `CLIPPY_EXIT=0`, `TEST_EXIT=0`, `COVERAGE_EXIT=0`, outbox worker qualification green on both legacy and `.v1` event rows.

- [ ] **Step 3: Record evidence and handoff**

Record run ID / log path and exact commit in the PR description; flag any legacy consumer that requires alias table documentation before publish.
