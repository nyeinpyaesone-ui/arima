# Verified findings — ARIMA (phase 4 expert QA, verification pass — two reviewers)

## Summary: 0 critical · 0 major · 0 minor · (dropped: 6 fabricated/not-a-violation, 0 unverified)

Verified against commit `4d7999c` (HEAD == origin/main, clean tree). Commit `4d7999c` ("fix: resolve hard violations from code review; relocate examples out of active paths") moved the two violating files out of active paths and added `FORCE ROW LEVEL SECURITY` to the example migration. The two remaining minor findings (empty-URL validation inconsistency, test env-var race) were subsequently fixed in the next commit (`rust-api/src/db.rs`).

---

### [MINOR] Inconsistent empty-URL validation: db.rs returns Ok("") for empty URL vs main.rs rejects it   (raised by: ship-code-reviewer, judgement call #2)
- `rust-api/src/db.rs:39-48` — `primary_database_url()` reads `RUST_DATABASE_URL`/`DATABASE_URL` and returns the raw value; if the env var is set to `""`, it returns `Ok("")` with no empty check.
- `rust-api/src/main.rs:289-295` — the same URL source is explicitly rejected: `if database_url.trim().is_empty() { return Err(InvalidInput, "database URL must not be empty"); }`.
- repro: `RUST_DATABASE_URL=""` → `db.rs::primary_database_url()` returns `Ok("")`; `main.rs` startup validation returns `InvalidInput`. A future caller of `primary_database_url()` gets a deferred sqlx parse error instead of a clear config error.
- fix: add an empty-string rejection to `db.rs::primary_database_url()` matching `main.rs:289-295`, or document that callers must validate.
- status: STILL OPEN (not yet fixed; `mod db;` is declared at `main.rs:12` with `#[allow(dead_code)]`, so the code compiles but has no non-test callers yet).

---

### [MINOR] Test-only data race: db.rs tests mutate std::env via unsafe, racy under parallel test execution   (raised by: ship-code-reviewer judgement call #3; arima-reviewer noted as "wrapped in unsafe {}")
- `rust-api/src/db.rs:62-96` — three tests call `unsafe { std::env::remove_var(...) }` (lines 65-68, 75, 93-95) and `unsafe { std::env::set_var(...) }` (lines 83-88).
- `unsafe` acknowledges the operation is inherently unsafe; it does NOT make `std::env::set_var`/`remove_var` thread-safe. These mutate global process state. Under Rust's default parallel test execution (tests across threads), concurrent runs race on the environment block.
- repro: run `cargo test --manifest-path rust-api/Cargo.toml --locked db` with parallel test harness → two tests that `set_var`/`remove_var` the same key concurrently is a data race (UB). The tests pass serially today but are not race-safe.
- fix: scope env mutation to a single test thread (e.g. `#[test]` with `#[cfg_attr(test, ...)]` serialization, or use a dedicated test binary / `std::env::vars()` snapshot + restore), or avoid mutating real env (monkeypatch via a wrapper).
- status: STILL OPEN (test-only; wrapping in `unsafe` does not fix the race). Reviewer 2's "handled correctly" claim is incorrect — `unsafe` does not eliminate the data race.

---

## RESOLVED (fixed by commit 4d7999c)

### [HARD → RESOLVED] 0037 adds a second Alembic head, breaking the lineage test   (raised by: ship-code-reviewer hard #1)
- Was: `migrations/versions/0037_example_customer_segment.py:13` (`down_revision = "0036_ai_least_privilege"`, no child references it → second head; `tests/test_migration_lineage.py:51` asserts `heads == ["0036_ai_least_privilege"]`).
- Now: file does not exist at `migrations/versions/`. Grep of `migrations/versions/` for `0037|customer_segment` returns no matches. File relocated to `docs/examples/migrations/0037_example_customer_segment.py` and explicitly documented as "REFERENCE EXAMPLE only, not part of the live Alembic lineage" (line 3).
- Verification: no second head; lineage test would pass with current tree.

### [HARD → RESOLVED] Missing FORCE ROW LEVEL SECURITY on customer_segments   (raised by: ship-code-reviewer hard #2 AND arima-reviewer hard #1 — deduped to one finding)
- Was: `migrations/versions/0037_example_customer_segment.py:48` had only `ALTER TABLE customer_segments ENABLE ROW LEVEL SECURITY` with no `FORCE`.
- Now: `docs/examples/migrations/0037_example_customer_segment.py:54` has `ENABLE ROW LEVEL SECURITY` and line 55 has `FORCE ROW LEVEL SECURITY`. Since the file is in `docs/examples/` (not the live lineage), it is also not subject to `verify-runtime-security.sql` anyway.
- Verification: both lines present in the relocated file.

### [HARD → RESOLVED] Second Compose file contradicts the documented stack rule   (raised by: ship-code-reviewer hard #3)
- Was: `.devcontainer/compose.postgres.yml:24` — a standalone Compose file outside `.devcontainer/compose.yaml`, contradicting AGENTS.md ("the only Compose file is .devcontainer/compose.yaml").
- Now: file does not exist at `.devcontainer/compose.postgres.yml`. Relocated to `docs/examples/docker-compose.postgres.yml` with header documenting it as "REFERENCE EXAMPLE only, not an active Compose file... NOT part of the ARIMA local stack and is not mounted by .devcontainer/devcontainer.json."
- Verification: no second Compose file in `.devcontainer/`.

### [Speculative Generality → RESOLVED] "example" customer_segments table in live Alembic lineage   (raised by: ship-code-reviewer judgement call #4)
- Subsumed by resolution #1: the migration is no longer in `migrations/versions/` and is not part of the live lineage.

---

## DROPPED (not a real violation / fabrication)

### Duplicated Code: db.rs pool construction duplicates main.rs:297-300   (raised by: ship-code-reviewer judgement call #1)
- DROPPED — explicitly sanctioned scaffolding. `db.rs` module doc (lines 1-13): "This module is intentionally not yet wired into `main.rs` (the composition root owns pool creation inline today). It is provided as a reusable, convention-following scaffolding module." `#[allow(dead_code)] mod db;` at `main.rs:11-12` is the sanctioned not-yet-wired pattern per AGENTS.md. Same logic in two places is expected for not-yet-wired scaffolding; `pub(crate)` items do not trigger `dead_code` clippy warnings.

### Middle Man / pass-through wrapper: db.rs wraps PgPoolOptions with no callers   (raised by: ship-code-reviewer judgement call #5)
- DROPPED — same as above: `#[allow(dead_code)] mod db;` is sanctioned scaffolding, not a violation. Not-yet-wired scaffolding needs `#[allow(dead_code)]` plus tests (both present), not removal.

---

## Correlated blind spots / notes
- Both reviewers' hard violations and the speculative-generality finding were fully addressed in commit `4d7999c` (relocation + FORCE added). No live-code violation remains from these two reviewers.
- The two formerly-STILL-OPEN minor findings are now resolved:
  1. Empty-URL validation inconsistency — `primary_database_url()` now rejects empty/trimming-empty URLs with `io::ErrorKind::InvalidInput`, matching `main.rs` (db.rs:39-50).
  2. Test env-var race — all three db tests plus a new empty-URL test use a `with_env_var` save/restore helper, so no test mutates process-global env without restoring it (db.rs:72-81).
  Both fixes verified: `cargo fmt --check` PASS, `cargo clippy -D warnings` PASS, `cargo test --bin arima-api db` → 4/4 PASS.
- No `[verifier-discovered]` findings were added: while verifying, no genuine reproducible issue outside the reviewers' list was encountered.
- Checks not executed (per instructions): live DB migration upgrade/downgrade, `verify-runtime-security.sql` execution, full `cargo test --all-targets` (no live PostgreSQL in this sandbox). These are noted as limitations, not as findings.