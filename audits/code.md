# Code audit — arima (phase-4 QA panel)

**2026-12-23 re-run.** Overwrites the previous `audits/code.md`.

Scope is exactly the `changed_files` list in `.ship/context/2bd72b84433c/4-qa.yml` (52 files) plus
minimal surrounding context. Diff base recovered as `15f2244^..6e3629e` (the range reproduces the
pack's file list exactly, minus `.ship/*` pipeline state). Two logical changes are in range:

- **PR #141 / issue-112** — AI least-privilege: migration `0036`, `ai_agent.rs`, `ai_tools.rs`,
  `main.rs` AI pool, `scripts/db/*.sql`, CI workflows, tests.
- **`f23d57c`** — "extract shared `error_response` and `begin_tenant` helpers into `domain`",
  28 Rust ERP modules, ~2033/−1785.

No live URL (staging not deployed); judged from source.

## Summary: 0 critical · 1 major · 3 minor

**Tests: not run — see "Verification actually performed".** Two local gates were executed and pass;
the DB-backed suites were not.

---

## Correctness findings

### [MAJOR] The least-privilege AI role is never used at runtime — `ARIMA_DB_AI_URL` is set by no deployment

- **Where:** `rust-api/src/main.rs:300-311` (pool built solely from `ARIMA_DB_AI_URL`);
  `.devcontainer/compose.yaml:17-46` (`app-1`) and `:65-94` (`app-2`) `environment:`;
  `.github/workflows/arima-core-qualification.yml:170-174`; `k8s/` (no match at all).
  Consumer chain: `ai_agent.rs:318` → `ai_agent.rs:539` → `ai_tools.rs:119,173`.

- **Bug:** `main.rs:300` derives the AI pool from one variable, `ARIMA_DB_AI_URL`, and nothing
  else. Every deployment surface provisions `ARIMA_DB_AI_USER` / `ARIMA_DB_AI_PASSWORD`
  (`compose.yaml:28-29,76-77,157-158`; `arima-core-qualification.yml:174`) but **none sets
  `ARIMA_DB_AI_URL`**. Repo-wide, the only three references to that variable are the read in
  `main.rs:300`, its generation into `.devcontainer/.env` by `dev-env-setup.sh:67`, and the
  doc row at `docs/operations/environment-variables.md:34`. `compose.yaml` never maps it into the
  `app-1`/`app-2` containers, and `docker compose exec app-1 cargo run` (the documented way to run
  the API — AGENTS.md "Local stack and routing") inherits the *service* environment, not the host's.
  So `state.ai_database` is always `None`.

- **Failure scenario:** bring the stack up (`bash scripts/arima-rust.sh up`), then POST
  `/api/v1/ai/agent/runs` with a `procurement.search_suppliers` tool call. `ai_pool` is `None`, so
  `ai_tools.rs:173` takes the `else` branch and the supplier `SELECT` runs on the **main
  `arima_runtime` pool** — which `grant-runtime-privileges.sql:5` grants `SELECT` on *every* table
  in `public`. The `arima_ai` role that migration `0036` grants, that `bootstrap-roles.sql` creates,
  and that `verify-runtime-security.sql:851-935` + `test_tenant_rls.py` assert against is never
  connected to by the application. The control this change exists to add is inert, while
  `environment-variables.md:34` documents it as the wired mechanism. Same in CI: the API is launched
  at `arima-core-qualification.yml:490` with only `RUST_DATABASE_URL`, so no qualification run ever
  exercises the AI-role path either.

  Note this is *not* a privilege escalation today — the fallback query is still tenant-scoped by
  `WHERE tenant_id=$1` plus forced RLS, and `arima_runtime` may legitimately read `suppliers`. The
  harm is a delivered-but-inactive defense-in-depth layer plus a doc that asserts otherwise.

- **Fix:** add to the `app-1`/`app-2` `environment:` blocks, mirroring `RUST_DATABASE_URL` at
  `compose.yaml:33,81`:
  `ARIMA_DB_AI_URL: "postgres://${ARIMA_DB_AI_USER}:${ARIMA_DB_AI_PASSWORD}@db:5432/${ARIMA_DB_NAME}"`;
  set it in the qualification workflow's API step and in the staging manifests. More robustly,
  derive the URL in `main.rs` from `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` and the main database
  URL so a single absent variable cannot silently disable the control — and make `main()` log (or
  fail) when the AI role is provisioned but `ai_database` is `None`.

- **Related gap in the same path:** `dev-env-setup.sh:90-94` back-fills `ARIMA_DB_AI_USER` +
  `ARIMA_DB_AI_PASSWORD` into a *legacy* `.devcontainer/.env` but not `ARIMA_DB_AI_URL` (only the
  fresh-generation branch at `:67` writes it). Fixing compose alone still leaves legacy env files
  without the variable.

---

### [MINOR] AI tool read commits before its audit write; an audit failure loses the trail

- **Where:** `rust-api/src/ai_tools.rs:173-197` (`ai_tx` begin → `set_tenant` → `SELECT` →
  `commit`) versus `:224-237` (audit insert + `tx.commit()` on the *main*-pool transaction).
  Consumer: `ai_agent.rs:537-574`.

- **Bug:** on the `ai_pool` branch the supplier `SELECT` is committed on a separate connection at
  `:193-196` **before** the `ai.agent.tool.executed` audit row is written and committed on `tx` at
  `:224-237`. If the audit insert or `tx.commit()` fails, `execute_read_tool` returns
  `SERVICE_UNAVAILABLE` and `tx` is dropped (rolled back), so the audit event is lost even though
  the read completed.

- **Failure scenario:** a transient main-DB fault lands exactly between the two commits. AI tool
  usage leaves no `ai.agent.tool.executed` (or `denied`) audit record, while `ai_agent.rs:549-574`
  finalizes the run as `FAILED` / `tool_execution_failed`. The result is discarded, so no data is
  exposed — but non-repudiation of AI tool usage, the property the least-privilege design exists to
  guarantee, is silently broken. The non-`ai_pool` fallback path is safe: there the read is
  uncommitted and rolls back with `tx`.

- **Fix:** perform the read and the audit on the same connection/transaction, or treat audit-write
  failure as non-fatal on this path (log, then still return the result) so the trail cannot be lost
  after the fact.

- *Cross-ref:* `audits/security.md` logs the same item; verified here independently from source.

---

### [MINOR] Migration `0036` `downgrade()` is byte-identical to `upgrade()` and its docstring overstates it

- **Where:** `migrations/versions/0036_ai_least_privilege.py:52-75` (`upgrade`) and `:78-99`
  (`downgrade`) — the same seven-statement list in both.

- **Bug:** `CODING-STANDARDS.md` requires "a tested downgrade **or** documented irreversible
  rationale". The `downgrade()` docstring claims it will "restore the pre-0036 state", but it
  re-applies exactly what `upgrade()` applied. Before this change `bootstrap-roles.sql` did not
  create `arima_ai` at all and `grant-runtime-privileges.sql` did not touch it, so there is no
  pre-0036 grant set being reconstructed — the rollback is a no-op that leaves the role at the
  narrowed state while asserting it restored something else.

- **Failure scenario:** `alembic downgrade 0035_ap_payment_controls` on an environment where
  `arima_ai` pre-existed with grants beyond `USAGE ON SCHEMA public` + column-SELECT on `suppliers`
  does not bring those grants back. Direction is fail-closed (the role ends up *less* privileged),
  so this is not a security regression — but the stated rationale is inaccurate and the step is
  effectively irreversible without saying so.

- **Fix:** either make `downgrade()` actually reconstruct the prior state, or replace the body with
  an explicit no-op plus a comment declaring the step irreversible, and correct the docstring.

---

## Cleanup / simplification

### [MINOR] `fulfillment/mod.rs` kept both one-line wrappers the refactor was meant to delete

- **Where:** `rust-api/src/fulfillment/mod.rs:42-44` and `:67-72`.
- **What:** `fn error(status, detail) -> Response { domain::error_response(status, detail) }` and
  `async fn begin(pool, t) -> ... { domain::begin_tenant(pool, t).await }` are pure pass-throughs.
  Every other module in `f23d57c` deleted its equivalents; `domain.rs:93-100` states the goal as
  "Extracted once because every module repeated" them. This module is the sole holdout, so the
  deduplication is incomplete.
- **Fix:** delete both wrappers and call `domain::error_response` / `domain::begin_tenant` at the
  call sites, as the sibling modules now do. No behavior change.

---

## The 28-module helper extraction: verified mechanical, no findings

I did not eyeball ~4600 diff lines for this. I normalized both sides of every changed Rust file
(`domain::error_response`→`error`, `domain::begin_tenant`→`begin`, `begin_tenant(`→`begin(`,
`crate::contract::error_response`→`error`) and diffed the normalized old vs new. Every hunk that
survived was either rustfmt reflow (single-arg call split across lines, `match` arm wrapped in
braces) or one of the four genuine semantic changes already reported/covered above:

1. `domain.rs` — added `error_response` + `begin_tenant`. Logic is identical to the per-module
   copies it replaced (`pool.begin()` → `SERVICE_UNAVAILABLE`, then `set_tenant` →
   `SERVICE_UNAVAILABLE`); `set_config('app.tenant_id', $1, true)` remains transaction-local
   (`domain.rs:82-91`).
2. `main.rs` — the `ai_database` pool (finding 1).
3. `ai_agent.rs:318,539` — threads `ai_pool.as_ref()` through.
4. `ai_tools.rs:119,173-211` — the pool branch (finding 2).

No authorization, tenant-scope, idempotency, audit, or validation check was removed anywhere in the
extraction: the deleted per-module `authorized()` in `procurement/mod.rs` was a literal delegation
to `domain::authorize_in_transaction`, and the three procurement submodules now call it directly
with the same permission strings (`goods_receipts.rs:78-89,251-262`, `purchase_orders.rs:69-80`,
`suppliers.rs:38-46`). The `domain.rs:99-100` docstring states the goal as "Extracted once because
every module repeated" them.

---

## Verification actually performed

Ran locally, both green:

- `cargo fmt --manifest-path rust-api/Cargo.toml --all -- --check` → **exit 0**
- `cargo clippy --manifest-path rust-api/Cargo.toml --locked --all-targets --all-features -- -D warnings`
  → **exit 0** (2m42s, clean; confirms the extraction compiles across all targets with no unused
  `pub` items, no unreachable patterns, no missing imports)

**Not run** (no reachable Docker/Postgres for the app schema; podman fails `newuidmap`):
`cargo test`, `.venv/bin/pytest`, `scripts/qualification/*`, `verify-runtime-security.sql`,
`ruff`. Green clippy is a compile+lint result, **not** behavioral qualification — the DB-backed
tenant-isolation, idempotency and RLS suites remain unverified by this review.

**One experiment started and lost:** a local PostgreSQL 18.7 cluster was brought up to test whether
`REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC`
(`grant-runtime-privileges.sql:52`, new in this diff) breaks trigger-function firing for a non-owner
DML user — which would disable every `arima_guard_*` / `prevent_*` immutability trigger. The first
run completed but was invalid (my trigger DDL used pre-PG14 syntax and silently failed, so no
trigger existed to fire); the corrected re-run was killed mid-`initdb` by a session restart that
also removed my shell access. **Result inconclusive — do not read the absence of a finding below as
evidence either way.** Reasoning it is probably fine: every *directly-called* function in `public`
has an explicit `GRANT EXECUTE` (`0020` → outbox worker, `0029` → runtime, `0034` → runtime), so the
revoke only removes the default PUBLIC grant, and trigger functions are invoked by the trigger
manager rather than through a SQL call site. But that is reasoning, not measurement. Recommend
closing it by running `scripts/db/verify-runtime-security.sql` plus one guarded-write integration
test as `arima_runtime` in CI.

## Tree-movement caveat

The working tree was being edited concurrently during this review: `AGENTS.md` changed four times,
and `scripts/db/bootstrap-roles.sql` gained an empty-`ARIMA_DB_AI_PASSWORD` fail-closed guard
(current lines 46-60) that is **not** in the `15f2244^..6e3629e` diff I analyzed. Findings above are
anchored to the files as read; a verifier should re-confirm line numbers against current HEAD.
That guard, once committed, does close the empty-AI-password hole it describes.

## Not re-reported (already owned by another panel item)

- `0036` `$`-dollar-quote delimiter collision via `ARIMA_DB_AI_USER` — `audits/security.md` MINOR.
- `rust-clippy.yml` / `hadolint.yml` being inert template SARIF workflows (added by this diff:
  `rust-clippy.yml:44-49` runs `cargo clippy` at the repo root where there is no `Cargo.toml`, under
  `continue-on-error: true`) — documented as a known trap in AGENTS.md. Noted only so nobody cites
  them as qualification evidence.