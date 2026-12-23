# Verified findings — ARIMA (phase 4 expert QA, verification pass)

## Summary: 1 critical (verified) · 11 major · 15 minor · (dropped: 0 fabricated, 1 unverified)

Static verification at HEAD `81c4ea6` against each cited file:line. No shell in this session, so the
123-file delta could not be re-derived with git; files outside `rust-api/` and `migrations/` (ops
docs, CI workflows, scripts, k8s) were verified against their content at HEAD as instructed. Where a
finding is already recorded as an open item in the repo's own docs, that is noted.

---

### [CRITICAL] Customer-receipt posting always fails: the settlement header query reads `approval_status` from `customer_receipts`, which has no such column   (raised by: ship-code-reviewer)
- `rust-api/src/settlement.rs:207` builds one `SELECT … approval_status … FROM {table}` for both settlement kinds; `{table}` is `customer_receipts` for the receipt path (`settlement.rs:119-130`). `migrations/versions/0009_commerce_treasury.py:138-155` creates `customer_receipts` without `approval_status`; the column exists only on `supplier_payments` (`migrations/versions/0035_ap_payment_controls.py:77`).
- repro: `POST /api/v1/finance/customer-receipts/{id}/post` with a valid DRAFT receipt, Idempotency-Key and allocations → PostgreSQL `42703 column "approval_status" does not exist`, swallowed by `Err(_)` at `settlement.rs:219-224` → `503 {"detail":"settlement document unavailable"}`. Every customer-receipt posting fails; the supplier-payment path works because 0035 added the column there. `settlement.rs` has only a decimal unit test, so nothing covers this.
- fix: build the select list per branch (`approval_status` only when `!receipt`), or add the column to `customer_receipts` if the control is intended there; add a DB-backed test for both post routes.

### [MAJOR] AI supplier search filters on `tenant_id`, which the `arima_ai` role is not granted   (raised by: ship-code-reviewer, ship-security-reviewer)
- `rust-api/src/ai_tools.rs:184` (`WHERE tenant_id=$1` on the AI-pool branch) vs `scripts/db/grant-runtime-privileges.sql:54` and `migrations/versions/0036_ai_least_privilege.py:72` (`GRANT SELECT (id, code, name, is_active) ON suppliers`). PostgreSQL requires SELECT on every column referenced by a query, including in `WHERE`. Tenant scoping is already enforced by forced RLS on `suppliers`, so the predicate is redundant.
- repro: with `ARIMA_DB_AI_URL` set (see next finding), call `procurement.search_suppliers` → `execute_read_tool` opens `ai_tx` as `arima_ai` (`ai_tools.rs:173-180`) → `42501 permission denied for table suppliers` → 503 → run finalized FAILED `tool_execution_failed` (`ai_agent.rs:537-573`).
- fix: drop `tenant_id=$1` on the AI branch (keep `set_tenant` + RLS) or grant `tenant_id` and update 0036/grant script/verifier; add a DB test that runs `execute_read_tool` with a real `arima_ai` pool.

### [MAJOR] `ARIMA_DB_AI_URL` is set in no environment, so AI tools always run on the broad runtime pool   (raised by: ship-devops-reviewer, ship-security-reviewer)
- `rust-api/src/main.rs:300-311` (optional; `ai_database = None` when unset). `.devcontainer/compose.yaml:17-45,64-92` forward `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` but never `ARIMA_DB_AI_URL`; `scripts/dev-env-setup.sh:67,134` writes a `127.0.0.1` URL (unreachable as `db:5432` from the app containers); `k8s/staging/api.yaml:59-67` mounts only `RUST_DATABASE_URL`; CI sets only `ARIMA_DB_AI_USER` (`.github/workflows/arima-core-qualification.yml:173`).
- repro: start the local stack or staging API → `env | grep ARIMA_DB_AI_URL` is empty → `ai_agent.rs:318` passes `None` → `ai_tools.rs:198-211` executes the suppliers read on the `arima_runtime` pool. The 0036 least-privilege boundary is never exercised outside tests.
- fix: forward `ARIMA_DB_AI_URL` (with `db:5432`) to both app services, add the AI role/URL to staging secrets + `api.yaml`, and fail startup outside local mode when absent. Already tracked as an open item at `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md:119`. Note: wiring this without fixing the `tenant_id` grant turns the tool into a hard failure.

### [MAJOR] Auto-approve overrides recorded rejections and the dual-approval requirement   (raised by: ship-code-reviewer)
- `rust-api/src/ap_payment_controls.rs:617-626`: the `auto` branch sets APPROVED and returns before the rejected/approved counts at `:646-652`; the no-rule default is `auto=true` (`:613-616`); rule creation accepts `requires_dual_approval` and `auto_approve` independently (`:255-256`).
- repro: tenant with no approval rule and a DRAFT supplier payment; an approver `POST`s `/finance/supplier-payments/{id}/reject` → REJECTED row inserted, recompute sets `approval_status='APPROVED'`, response `{"decision":"REJECTED","approval_status":"APPROVED"}`, and `settlement.rs:245-278` then lets the payment post. Also: a rule with `requires_dual_approval=true` + `auto_approve=true` yields APPROVED after one approval though `needed = 2`.
- fix: evaluate rejections first and never auto-approve once any decision exists; reject the dual+auto combination at rule creation (or define precedence); add DB tests for both.

### [MAJOR] Hold/release-hold API contract cannot express the `reason` the handler requires   (raised by: ship-code-reviewer)
- `api/openapi.yaml:1184` and `:1218` reference `ApprovalVoteRequest` (`api/openapi.yaml:3774-3780`: only `comment`, `additionalProperties: false`), while `rust-api/src/ap_payment_controls.rs:40-43` (`HoldInput { reason }`) and `:689-695` (400 when reason is empty) require it; `release_hold` also takes `Json<HoldInput>` although it ignores it (`:807-812`).
- repro: a generated/strict client sends `POST .../hold {"comment":"duplicate vendor"}` → `reason = None` → `400 "hold reason is required (1-1000 chars)"`. The only working body (`{"reason": …}`) violates the published schema.
- fix: add a `HoldRequest` schema with a required `reason`, use it for hold, give release-hold an optional/empty body (or dedicated schema), and align the extractors.

### [MAJOR] Aging and trial-balance reports read multiple snapshots in one READ COMMITTED transaction   (raised by: ship-code-reviewer)
- `rust-api/src/finance_reports.rs:20-35` (`begin_report` sets no isolation level) with `:121-174` (detail query then summary query) and `:263-317` (trial-balance account rows then currency totals). Sibling modules set SERIALIZABLE explicitly (`inventory.rs:1628`, `treasury.rs:503`), showing the intended pattern.
- repro: tenant with one POSTED invoice outstanding 100; between the detail query and the summary query another session posts and commits a receipt allocation → the response contains `invoices[0].outstanding = "100.0000"` while `totals_by_currency[0].total = "0.0000"` for the same `as_of`; trial balance can likewise list account activity absent from `totals_by_currency`.
- fix: `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY` immediately after `pool.begin()` in `begin_report` (before `set_tenant`), with a concurrent-write test.

### [MAJOR] Budget/cycle-count mediator migration hardcodes `arima_runtime` instead of the configured runtime role   (raised by: ship-code-reviewer)
- `migrations/versions/0034_budget_cycle_mediators.py:228` (`GRANT EXECUTE … TO arima_runtime`). Sibling migrations read `ARIMA_DB_RUNTIME_USER` and fail closed (`0027_idempotency_retention.py:70-74`, `0029_stock_reconciliation_repair.py:126-132`); the role name is configuration (`docs/operations/environment-variables.md:26`).
- repro: deploy with `ARIMA_DB_RUNTIME_USER=arima_app` and no `arima_runtime` role → `GRANT … TO arima_runtime` raises `role "arima_runtime" does not exist` and `alembic upgrade head` aborts at 0034. If `arima_runtime` exists but is not the app identity, the app role lacks EXECUTE and the mediated budget/cycle-count endpoints return 503.
- fix: reuse an env-driven identifier helper (fail closed when unset), as 0027/0029 do.

### [MAJOR] Staging deploy overwrites the operator-owned OIDC ConfigMap with placeholders, and the smoke test cannot detect it   (raised by: ship-devops-reviewer, ship-security-reviewer [security rated minor])
- `k8s/staging/api.yaml:9-13` sets `ARIMA_OIDC_ISSUER`/`ARIMA_OIDC_JWKS_URL` to `staging-identity.example.invalid` and audience `authenticated` (and no `ARIMA_OIDC_CLIENT_ID`); it is included via `k8s/staging/kustomization.yaml:5`. `.github/workflows/kubernetes-staging-manifest-validation.yml:364-376` copies the manifests, `:412-435` injects only `ARIMA_BUILD_REVISION`, and `:502` runs `kubectl apply -k`; the smoke test (`:520-534`) checks only health endpoints and anonymous `/api/v1/me` → 401.
- repro: dispatch the workflow with `deploy=true` → the live `arima-api-config` is reset to the placeholder issuer on every deploy; all real staging tokens are rejected (401) while the job stays green. This contradicts `docs/operations/KUBERNETES-STAGING-PLAN.md:106` ("does not create Secrets/ConfigMaps") and `:113` (operator creates/verifies them).
- fix: exclude `arima-api-config` from the applied kustomization (or fail closed on `.invalid`/placeholder values or a mismatch with an expected issuer supplied by the pipeline), add an authenticated post-deploy check, and wire `ARIMA_OIDC_CLIENT_ID` if browser sign-in is expected.

### [MAJOR] Documented manual staging deploy always fails preflight, and the deploy job never runs full preflight on the render it applies   (raised by: ship-devops-reviewer)
- `docs/operations/KUBERNETES-STAGING-PLAN.md:170-182` removes `namespace.yaml`, renders, then runs `scripts/operations/staging-deploy-preflight.py`, which unconditionally requires a `Namespace/arima-staging` document with `restricted` labels (`staging-deploy-preflight.py:259-270`). The workflow also removes `namespace.yaml` (`kubernetes-staging-manifest-validation.yml:376`) and only runs preflight in expected-failure mode (`:145`) and `--network-policies-only` against live policies (`:362`) before applying the pinned render (`:502`).
- repro: follow §10 exactly → preflight exits 1 with `Namespace/arima-staging is missing`. In CI, a pinned-render invariant violation outside the template-path checks would not be caught before `kubectl apply`.
- fix: keep `namespace.yaml` in the preflight copy and strip it only for apply (or add an apply-set flag), update §10, and run full preflight on the pinned rendered manifest inside the deploy job.

### [MAJOR] No scheduled backup job and no proven restore drill for the authoritative PostgreSQL   (raised by: ship-devops-reviewer [rated CRITICAL])
- `docs/operations/production-runbook.md:62` records only a backup strategy, `:91` records the implementation as open gap #5. `scripts/qualification/postgres-recovery-smoke.sh:4-7,45-48` is a CI fixture dump/restore, disabled unless `ARIMA_ENABLE_RECOVERY_SMOKE=1` and restricted to loopback databases named `arima_ci|arima_rust_test|arima_dev`; it never touches a hosted database.
- repro/consequence: an incident on the authoritative DB (volume loss, corruption, destructive migration) has no documented command or rehearsed restore path reaching a hosted database; the RPO ≤ 15 min / RTO ≤ 4 h target is unverifiable. No backup CronJob/timer/workflow exists in the repo.
- fix: provision the scheduled PITR/offsite backup, add a restore script, and rehearse a drill with captured evidence before operations sign-off.
- Why not CRITICAL: no concrete failing repro is executable in this static session, a fixture-level restore smoke exists, and the runbook itself records it as an owner/phase-7 provision item.

### [MAJOR] No external uptime check, alert delivery or on-call runbook   (raised by: ship-devops-reviewer)
- `docs/operations/production-runbook.md:63` (gap) and `:90` (open gap #4); only Kubernetes liveness/readiness probes exist (`k8s/staging/api.yaml:68-87`).
- repro/consequence: an API/DB/worker outage or growing outbox backlog is discovered by users; no alert fires to any channel. fix: add external `/health/live` + `/health/ready` checks, alert rules (health, DB readiness, outbox age/dead letters, worker readiness) to a named channel, and document on-call/escalation.

### [MAJOR] No server-side secret scanning in CI; the client-side gitleaks hook points at a nonexistent CI backstop   (raised by: ship-devops-reviewer, ship-security-reviewer)
- `.pre-commit-config.yaml:1-14` configures client-side gitleaks and references `templates/ci-workflow.yml`, but no `templates/` directory exists; no workflow under `.github/workflows` matches gitleaks/trufflehog/secret-scan; `AGENTS.md` records that no `.git/hooks/pre-commit` is installed; `docs/operations/production-runbook.md:23,87` records it as the highest-priority open gap.
- repro: commit a live-looking credential and push a branch → no workflow scans the diff or history; the secret reaches GitHub undetected.
- fix: add a pinned gitleaks CI job on push/PR (plus a history scan), or enable GitHub native secret scanning + push protection and record the settings; install the local hook and drop the dead template reference.

---

### [MINOR] `supplier_payments.approved_by` is never populated; non-DRAFT recompute returns a payment status as the approval status   (raised by: ship-code-reviewer)
- `rust-api/src/ap_payment_controls.rs:619` (auto branch sets `approved_by=NULL`), `:653-660` (dual path sets only `approved_at`), `:609-611` (returns `supplier_payments.status` when not DRAFT). repro: after a dual approval the row has `approval_status='APPROVED', approved_at=now(), approved_by=NULL`; a recompute on a POSTED payment returns `"POSTED"` as the approval status. fix: set `approved_by` to the deciding approver and return a distinct value/error for non-DRAFT rows.

### [MINOR] Vendor bank-detail verification is not wired end-to-end   (raised by: ship-code-reviewer)
- `rust-api/src/ap_payment_controls.rs:958-974` (list), `:1060` (verify select), `:1099` (verify update); no code inserts into `ap_vendor_bank_detail_changes` (whole-repo grep shows only those SELECT/UPDATEs plus migration/grants/tests/docs), and `migrations/versions/0035_ap_payment_controls.py:117-121` makes `bank_account_id` reference the company's treasury `bank_accounts`. repro: the verify endpoint can only act on rows inserted out-of-band, no payment consumes a VERIFIED row, and the control protects nothing. fix: add the request/create path and enforce verified details where used, or drop the table/endpoints until the design exists.

### [MINOR] Outbox worker contract doc omits `ARIMA_OUTBOX_MAX_IN_FLIGHT` and `ARIMA_OUTBOX_HEALTH_PORT`   (raised by: ship-code-reviewer)
- `docs/operations/outbox-worker.md:39-48` vs `rust-api/src/bin/outbox-worker.rs:168` (max in flight, default 8, range 1-32) and `:470` (health port, default 10001); doc line 48 says "at most eight" as if fixed. fix: document both variables and the concurrency default/range.

### [MINOR] SECURITY DEFINER mediators accept an unvalidated `p_tenant_id` and reset tenant context   (raised by: ship-code-reviewer)
- `migrations/versions/0034_budget_cycle_mediators.py:108-114,141-144,173-176,206-209` call `set_config('app.tenant_id', p_tenant_id, true)` with only a NULL check, and are executable by the runtime role (`:228`); `migrations/versions/0029_stock_reconciliation_repair.py:37-40` shows the intended context-mismatch guard. repro: any caller (or SQL injection) passing another tenant's UUID gains a cross-tenant write primitive. fix: add the same guard, or stop resetting context and rely on RLS.

### [MINOR] Pre-deployment runbook's grant/verify step does not export the role env vars the scripts require   (raised by: ship-code-reviewer, ship-security-reviewer)
- `docs/operations/pre-deployment-runbook.md:28-46` exports only `MIGRATION_DATABASE_URL` and `ARIMA_DB_RUNTIME_USER`; `scripts/db/grant-runtime-privileges.sql:2-4` reads `ARIMA_DB_AI_USER`; `scripts/db/verify-runtime-security.sql:4,729-731` also needs the AI role and `ARIMA_DB_MIGRATOR_USER`, and raises when `arima_ai` is absent although 0036 is documented as a no-op in that case. repro: follow §2 without `ARIMA_DB_AI_USER` → the AI/PUBLIC hardening statements in the grant script do not run (or the script errors), and verify raises `AI role … does not exist`. fix: export the variables and make the AI block conditional on role existence (or declare the role mandatory).

### [MINOR] `.env.example` header points at the wrong file path/command   (raised by: ship-devops-reviewer)
- `.env.example:1-2` says to run `./scripts/dev-env-setup.sh` to generate `.env`, but the script writes `.devcontainer/.env` (`scripts/dev-env-setup.sh:78-79`, mode 0600) and only migrates a legacy `.env` if one exists. fix: update the comment to reference `.devcontainer/.env` / `bash scripts/arima-rust.sh up`.

### [MINOR] `dev-env-setup.sh` hardcodes Docker despite documented Podman auto-detection   (raised by: ship-devops-reviewer)
- `scripts/dev-env-setup.sh:33` (Docker-only volume guard), `:168-170` (requires `docker`), `:187-197` (`docker compose exec`) vs `scripts/arima-rust.sh:38-71` (Docker→Podman auto-detection, `ARIMA_CONTAINER_RUNTIME`) and the `AGENTS.md` local-stack section. repro: on a Podman-only host a direct `dev-env-setup.sh` run fails with "Docker Engine is required", and a Podman `arima-postgres-data` volume is missed by the guard. fix: reuse the runtime resolution.

### [MINOR] `ARIMA_OIDC_CLIENT_ID` is neither forwarded by Compose nor set in the staging ConfigMap   (raised by: ship-devops-reviewer, ship-security-reviewer)
- `.devcontainer/compose.yaml:35-38,82-85` forwards issuer/JWKS/audience/tenant claim but not the client id; `k8s/staging/api.yaml:9-13` does not set it; it is served at `/app/config.json` (`rust-api/src/main.rs:130-137`) and documented at `docs/operations/environment-variables.md:39`. repro: set it in `.devcontainer/.env` → `/app/config.json` still returns `client_id: null` and the preview hides Sign in. fix: forward it in both environments.

### [MINOR] Security scan workflow passes OCI build args that no Dockerfile consumes   (raised by: ship-devops-reviewer)
- `.github/workflows/security-scans.yml:84-93` passes `OCI_VERSION/OCI_REVISION/OCI_CREATED`; neither `rust-api/Dockerfile` nor `Dockerfile.outbox-worker` declares matching `ARG`/`LABEL` (grep). fix: remove the unused args, or declare `ARG OCI_*` + `LABEL org.opencontainers.image.*` in the Dockerfiles.

### [MINOR] Release manifest/notes claim `provenance=mode=max`, but the publisher uses `provenance: true` (mode=min)   (raised by: ship-devops-reviewer)
- `.github/workflows/release.yml:170-173` and `:212` record `provenance=mode=max`; `.github/workflows/reusable-container-publish.yml:188,208` set `provenance: true`, whose BuildKit default is `mode=min`. fix: set `provenance: mode=max` in the publish steps, or correct the manifest/notes.

### [MINOR] AI tool audit event can be lost after the AI read has already committed   (raised by: ship-security-reviewer)
- `rust-api/src/ai_tools.rs:193-196` commits `ai_tx` before the audit event is written on the main transaction at `:224-237`. repro: AI pool configured and the main-pool audit insert fails (pool exhaustion, statement timeout, failover) → the suppliers read is committed, the caller returns `tool_execution_failed`, and `audit_events` has no `ai.agent.tool.executed` row for that read. fix: write the audit event before committing `ai_tx` and roll back `ai_tx` if it fails.

### [MINOR] `verify-runtime-security.sql` does not assert `arima_ai`'s suppliers privileges are exactly the four granted columns   (raised by: ship-security-reviewer)
- `scripts/db/verify-runtime-security.sql:869` only requires `has_any_column_privilege(...,'SELECT')`, and the catch-all (`:904-935`) excludes `suppliers` entirely; `DELETE/TRUNCATE/REFERENCES/TRIGGER` on suppliers are not checked. repro: `GRANT SELECT ON TABLE public.suppliers TO arima_ai;` (all columns incl. `tenant_id`) still passes verification. fix: assert no table-level SELECT, assert `has_column_privilege` is true only for `id, code, name, is_active` and false for `tenant_id` and every other column (catalog scan over `pg_attribute`), and cover the missing privileges.

### [MINOR] RLS/role audit doc is stale relative to the migration head   (raised by: ship-security-reviewer)
- `docs/architecture/rls-audit.md:3-6,16-21,64-79` is scoped to head `0028_ai_provenance`, 67 tenant tables and three roles; HEAD is `0036_ai_least_privilege` (`migrations/versions/0036_ai_least_privilege.py`) and `arima_ai` is not mentioned. fix: regenerate the audit at 0036 (including `arima_ai` and the 0031–0036 tables) or mark it historical and link to a current one.

### [MINOR] AI boundary tests hardcode `arima_ai` while the role name is configurable   (raised by: ship-security-reviewer)
- `tests/test_tenant_rls.py:1095,1136,1216` skip unless a role literally named `arima_ai` exists, while the role name comes from `ARIMA_DB_AI_USER` (read at `:50` in the same file). repro: rename the role → all three AI boundary tests silently skip. fix: use the configured role name.

### [MINOR] Compose exposes bootstrap admin/migrator/AI credentials to the app containers (and the AI password to `db`)   (raised by: ship-security-reviewer)
- `.devcontainer/compose.yaml:21-29,68-76` (app-1/app-2) and `:225-231` (`db`) vs `docs/operations/environment-variables.md:25` ("Never place this identity in an API service") and `:27`. Local-only, but the API process can read the admin and migrator credentials. fix: pass only what the app needs and run bootstrap as a separate step.

---

## Dropped ledger

- **[unverified] `dependency-security.yml` fails on the documented `RUSTSEC-2026-0459` exception** (raised by ship-devops-reviewer [MAJOR]; ship-security-reviewer minor #3). The ignore mismatch is real textually: `security-scans.yml:56-59` passes `--ignore RUSTSEC-2026-0459`, while `dependency-security.yml:71` and `deny.toml:7` (`ignore = []`) do not. But the cited vulnerable artifact is wrong at HEAD: `rust-api/Cargo.lock:1008-1012` resolves `libsqlite3-sys` **0.40.0**, not 0.30.1 (the exception record `.github/security-exceptions.md:29-40` is stale on this point), so I cannot state that cargo-audit actually reports the advisory or that the workflow fails. Re-check the advisory range for 0.40.0, then either apply the ignore consistently or retire the stale exception.
- Fabricated: none.

## Correlated blind spots

- The most serious verified issues (customer-receipt posting; the AI `tenant_id` grant mismatch) live in SQL strings only evaluated at runtime; nothing in the repo executes them in a test (settlement.rs has only a decimal unit test, and no test supplies a real AI pool).
- Four findings were duplicated nearly verbatim across the code/devops/security audits (AI least-privilege, staging OIDC ConfigMap, secret scanning, runbook role exports); they are merged above. No reviewer checked the actual `Cargo.lock` version behind the RUSTSEC exception, which is why that finding is unverified.
