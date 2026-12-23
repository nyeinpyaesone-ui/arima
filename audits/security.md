# Security audit — arima

## Summary: 0 critical · 2 major · 9 minor (5 detailed below; 4 summarized at the end)

Static review at HEAD `81c4ea6` (merge on local `main`, unpushed). Scope is the delivery diff
`ef7f48d..81c4ea6` (123 files, obtained read-only with `git diff --name-status`). Security-relevant
changed files were read in full or in their security-relevant sections: `rust-api/src/auth.rs`,
`ai_agent.rs`, `ai_tools.rs`, `ap_payment_controls.rs`, `settlement.rs`, `domain.rs`, `main.rs`,
`migrations/versions/0036_ai_least_privilege.py`, `scripts/db/*.sql`, `scripts/dev-env-setup.sh`,
`.devcontainer/compose.yaml`, `k8s/staging/api.yaml`, the staging deploy workflow, the security
workflows, `.pre-commit-config.yaml`, `tests/test_tenant_rls.py` and the security operations docs.
Deleted files are the Supabase integration (workflows, migrations, tests, fixtures, docs), reviewed
as an intentional decommissioning per `AGENTS.md:16`; `grep` finds no residual Supabase references
and no live credentials were involved. No tests, builds, Compose, database or cluster were run; no
source file was modified; no secret value was read back or printed.

---

### [MAJOR] AI least-privilege pool is never used, and its query is incompatible with the AI role's grants

- Where: `rust-api/src/main.rs:300-311`, `rust-api/src/ai_agent.rs:318,536-545`,
  `rust-api/src/ai_tools.rs:173-211` (query at `:184`), `scripts/db/grant-runtime-privileges.sql:49-54`,
  `migrations/versions/0036_ai_least_privilege.py:66-72`, `.devcontainer/compose.yaml:28-29,75-76`,
  `k8s/staging/api.yaml:59-67`, `.github/workflows/arima-core-qualification.yml:169-175`,
  `scripts/dev-env-setup.sh:67,133-135`, `docs/operations/environment-variables.md:35`,
  `docs/operations/KUBERNETES-STAGING-PLAN.md:62,75`.
- Weakness: `ARIMA_DB_AI_URL` is optional and is set in **no** environment. Compose forwards
  `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` but never `ARIMA_DB_AI_URL`; the generated URL uses
  host `127.0.0.1` (unreachable from the app containers, which need `db:5432`); the staging secret
  contract contains only `RUST_DATABASE_URL`; CI sets only `ARIMA_DB_AI_USER`. `state.ai_database`
  is therefore always `None` in local, CI and staging, and the supplier tool executes on the
  `arima_runtime` pool (`ai_tools.rs:198-211`) instead of the `arima_ai` role created by 0036.
  Independently, the AI-pool query filters `WHERE tenant_id=$1` (`:184`), but `arima_ai` is granted
  only `SELECT(id, code, name, is_active)` (`grant-runtime-privileges.sql:54`,
  `0036...py:72`); referencing `tenant_id` requires a privilege the role does not have. No test
  calls `execute_read_tool` with `Some(ai_pool)`.
- Concrete failure / repro:
  1. `bash scripts/arima-rust.sh up`, then in `app-1` `env | grep ARIMA_DB_AI` shows USER and
     PASSWORD but no URL. `POST /api/v1/ai/agent/runs` with a supplier-search prompt runs the read
     as `arima_runtime` (broad DML), not `arima_ai`.
  2. Set `ARIMA_DB_AI_URL=postgres://arima_ai:<pw>@db:5432/arima_dev` in `app-1` and repeat: the
     tool fails with a permission-denied error at `ai_tools.rs:184` because `tenant_id` is
     referenced but not granted; the run is finalized as `tool_execution_failed`.
  The least-privilege boundary is thus both unexercised and unusable; the only working path is the
  broad runtime role.
- Fix: Forward `ARIMA_DB_AI_URL` (with `db:5432`) to both Compose app services, add the AI role and
  URL to the staging secret contract, and fail startup outside local mode when it is absent instead
  of silently falling back. Either grant `SELECT(tenant_id)` to `arima_ai` (keeping the explicit
  predicate as defence in depth) or drop the predicate and rely on forced RLS plus `set_tenant`
  (`ai_tools.rs:178-180`). Add a Rust integration test that supplies a separate AI pool. Keep
  bootstrap-only credentials out of the API process environment (run bootstrap as a separate step,
  or unset them before `cargo run`); the `db`-service copy at `compose.yaml:230-231` exists only
  because `dev-env-setup.sh:194-197` expands them inside that container, so pass them from the host
  instead.

---

### [MAJOR] No enforced secret scanning: the added pre-commit config is inert and points at a nonexistent CI backstop

- Where: `.pre-commit-config.yaml:1-14`; `.github/workflows/` (no gitleaks/secret-scan job in any
  workflow); `AGENTS.md:81`; `docs/operations/production-runbook.md:23,87`.
- Weakness: gitleaks exists only as a client-side pre-commit hook. The hook is not installed
  (`AGENTS.md:81`) and is skippable with `--no-verify`. The config comment promises a CI job in
  `templates/ci-workflow.yml`, but no `templates/` directory exists in the repository, and no
  workflow runs gitleaks or an equivalent. There is no server-side backstop, and GitHub native
  secret scanning/push protection is not recorded as enabled.
- Concrete failure / repro: add a file containing a live-looking credential (e.g. an OIDC client
  secret or database URL) and push a branch; no workflow scans the diff or history, so the secret
  reaches GitHub and can be pulled into a later deployment. The repo's own runbook records this as
  open gap #1 ("highest-priority security gap", `production-runbook.md:87`).
- Fix: Add a pinned gitleaks CI job on push/PR (plus a history scan), or enable GitHub secret
  scanning with push protection and record the exact settings in the runbook. Install the hook
  locally and remove the reference to the nonexistent template workflow.

---

### [MINOR] AI tool audit event can be lost after the AI read has already committed

- Where: `rust-api/src/ai_tools.rs:193-196` (`ai_tx.commit()`), `:224-237` (audit + main `tx.commit()`).
- Weakness: with an AI pool configured, the suppliers read commits on `ai_tx` first; the audit event
  is then written on the main-pool transaction. If that audit write (or commit) fails, the function
  returns `SERVICE_UNAVAILABLE` and the agent run is marked failed, but the successful read has no
  audit record.
- Concrete failure / repro: configure an AI pool and make the main-pool audit insert fail (pool
  exhaustion, statement timeout, failover). The suppliers read is committed, the caller returns
  `tool_execution_failed`, and `audit_events` contains no `ai.agent.tool.executed` row for that read.
- Fix: Write the audit event before committing `ai_tx` and roll back `ai_tx` if the audit fails (the
  result count is already known). Over-auditing on a later `ai_tx` commit failure is preferable to
  an unaudited read.

---

### [MINOR] verify-runtime-security does not assert arima_ai's suppliers privileges are exactly the four granted columns

- Where: `scripts/db/verify-runtime-security.sql:858-902` (explicit AI block),
  `:904-935` (catch-all), `scripts/db/grant-runtime-privileges.sql:54`.
- Weakness: the explicit block requires any-column `SELECT` and no `INSERT`/`UPDATE` on
  `suppliers`, while the catch-all deliberately excludes `suppliers` entirely. A future
  `GRANT SELECT ON suppliers TO arima_ai` (all columns, including `tenant_id`) or a grant on any
  other column would pass verification.
- Concrete failure / repro: run `GRANT SELECT ON TABLE public.suppliers TO arima_ai;` then
  `scripts/db/verify-runtime-security.sql`. It passes even though the AI role can now read every
  supplier column, not just the four the tool needs.
- Fix: Assert `NOT has_table_privilege(ai_user,'public.suppliers','SELECT')`, assert
  `has_column_privilege` is true for exactly `id, code, name, is_active` and false for `tenant_id`
  and every other column (catalog scan over `pg_attribute`), and cover
  `DELETE/TRUNCATE/REFERENCES/TRIGGER` on `suppliers`.

---

### [MINOR] Staging deploy overwrites the operator-owned OIDC ConfigMap with a placeholder issuer, and the smoke test cannot detect it

- Where: `k8s/staging/api.yaml:9-13`;
  `.github/workflows/kubernetes-staging-manifest-validation.yml:502` (`kubectl apply -k`),
  `:519-534` (smoke test); `docs/operations/KUBERNETES-STAGING-PLAN.md:84,113`.
- Weakness: the plan says the `arima-api-config` ConfigMap is created/verified out-of-band, but the
  deploy job copies `k8s/staging` (including `api.yaml`) and applies the whole set, resetting
  `ARIMA_OIDC_ISSUER`/`ARIMA_OIDC_JWKS_URL` to the `staging-identity.example.invalid` placeholder
  on every deploy.
- Concrete failure / repro: dispatch the staging workflow with `deploy=true`. The live ConfigMap
  is reset to the placeholder; every token from the real staging issuer is rejected with 401; the
  smoke test still passes because it only checks health endpoints and anonymous `/api/v1/me` → 401.
- Fix: Exclude `arima-api-config` from the applied kustomization (or fail the deploy if it contains
  `.invalid`/placeholder values), assert the live ConfigMap issuer equals the expected staging
  issuer, and add an authenticated smoke check before declaring success.

---

### [MINOR] Documented grant/verify rollout omits required role env vars and conflicts with the optional AI role

- Where: `docs/operations/pre-deployment-runbook.md:28-46` (exports only at `:30`, command at `:45`);
  `scripts/db/grant-runtime-privileges.sql:2-4`; `scripts/db/verify-runtime-security.sql:4,725-731`.
- Weakness: the runbook exports `MIGRATION_DATABASE_URL` and `ARIMA_DB_RUNTIME_USER` only, but the
  grant script requires `ARIMA_DB_AI_USER` and the verifier requires `ARIMA_DB_AI_USER` and
  `ARIMA_DB_MIGRATOR_USER`. Without `ARIMA_DB_AI_USER`, psql leaves `:"ai_user"` undefined and the
  grant script aborts on the first AI statement, so `REVOKE EXECUTE ... FROM PUBLIC`
  (`grant-runtime-privileges.sql:52`) and the suppliers column grant (`:54`) never run. The
  verifier also raises `AI role % does not exist` when `arima_ai` is absent, although migration
  0036 is documented as a no-op in that case.
- Concrete failure / repro: follow §2 exactly in a shell without `ARIMA_DB_AI_USER`; the
  `psql ... -f scripts/db/grant-runtime-privileges.sql` command errors on `FROM :"ai_user"` and
  stops, leaving the AI/PUBLIC hardening unapplied.
- Fix: Export `ARIMA_DB_AI_USER` (and `ARIMA_DB_MIGRATOR_USER` for the verifier) in §2, make the
  verifier's AI section conditional on role existence to match 0036 (or declare the role
  mandatory), and document the PUBLIC-EXECUTE revoke.

---

### [MINOR] RLS/role audit doc is stale relative to the migration head

- Where: `docs/architecture/rls-audit.md:3-5,16-21,64-79`.
- Weakness: the document is scoped to head `0028_ai_provenance` with 67 tenant tables and three DB
  roles; HEAD is `0036_ai_least_privilege` (`tests/test_migration_lineage.py:51`), migrations
  0031–0036 added roughly 12 more tenant-owned tables (collections, budget/encumbrance, cycle
  counts, AP payment controls), and `arima_ai` is not mentioned. It was modified in this delta but
  still describes the old state.
- Concrete failure / repro: compare the doc's counts/role list with
  `scripts/qualification/rls-audit.sql` output at HEAD; the table count and role inventory differ.
- Fix: Regenerate the audit at 0036 (including `arima_ai` and the 0031–0036 tables) or mark the
  document historical and link to a current one.

---

## Additional minor observations (summarized)

1. `tests/test_tenant_rls.py:1095,1136,1216` hardcode `arima_ai` while the role name is configurable
   via `ARIMA_DB_AI_USER`; renaming the role silently skips all three AI boundary tests.
2. `ARIMA_OIDC_CLIENT_ID` is consumed at `rust-api/src/main.rs:133` but forwarded by neither
   `.devcontainer/compose.yaml:35-38` nor the staging ConfigMap (`k8s/staging/api.yaml:9-13`), so
   browser PKCE sign-in never appears and operators must paste bearer tokens.
3. `.github/workflows/dependency-security.yml:71` and `deny.toml` do not apply the documented
   `RUSTSEC-2026-0459` exception (`.github/security-exceptions.md:29-40`), so that security gate
   stays red and can mask a genuinely new advisory.
4. Compose puts `ARIMA_DB_ADMIN_PASSWORD`, `ARIMA_DB_MIGRATOR_PASSWORD` and
   `ARIMA_DB_AI_PASSWORD` in the app containers and the AI password in the `db` container
   (`.devcontainer/compose.yaml:21-29,68-76,225-231`). They are bootstrap inputs, but they are also
   visible to the API process, while `docs/operations/environment-variables.md:25` says the admin
   identity must never be in an API service. Local-only, but it widens credential exposure.

---

## Controls verified — no finding

- **OIDC validation (Rust):** asymmetric algorithm allow-list (`auth.rs:366-368`), HTTPS issuer
  (`:171-176,391-393`), issuer/audience/exp/iat/sub validation (`:405-415`), future-`iat` check
  (`:423-433`), `user_metadata` claim rejection (`:370-375`), token size cap (`:18,394-396`),
  JWKS same-origin pinning with no credentials/query/fragment and no redirects (`:178-195,244-267,
  284-289`), bounded JWKS refresh (`:313-364`). Python parity applies the same algorithm, issuer,
  audience, required-claim and claim-path restrictions (`app/auth.py:89-164`).
- **Tenant context:** transaction-local `set_config('app.tenant_id', ..., true)`
  (`domain.rs:82-91`, `auth.rs:476-480`); principal lookup scoped by tenant/issuer/subject with
  active user/tenant checks (`auth.rs:482-535`).
- **AI tool boundary:** allowlisted single read-only tool and strict argument validation
  (`ai_tools.rs:61-73,107-115`); in-transaction authorization and principal/tenant/actor match
  (`ai_tools.rs:135-167`); prompt boundary treats tool output as data, the second model call has no
  tools, and output is validated (`ai_agent.rs:507-535,536-646`).
- **LLM provider hardening:** HTTPS except loopback, no embedded credentials/query/fragment
  (`ai_provider.rs:16-36`), redirects disabled (`:75-79`), bounded response and content
  (`:38-44,118-146`), key kept server-side (`:80-82,108-110`).
- **Outbox/webhook:** webhook URL HTTPS/loopback-only with no credentials/query/fragment and
  ≥32-char secret (`rust-api/src/bin/outbox-worker.rs:128-145`), short-lived HS256 delivery token
  with payload hash (`:263-287`), redirects disabled (`:466`); receiver fixture verifies the
  signature and payload hash with constant-time comparison
  (`scripts/qualification/webhook_receiver_fixture.py:206,244-267`).
- **PHP client:** rejects header injection and dot segments, HTTPS except loopback, redirects and
  inherited auth disabled (`integrations/php-client/src/Client.php:38-48,102-133,172-225`).
- **RLS and grants:** catalog audit requires ENABLE+FORCE RLS and tenant-predicated USING/WITH CHECK
  on every tenant-owned table (`scripts/qualification/rls-audit.sql:8-100`); AI role
  membership/SET escalation scan and table catch-all (`verify-runtime-security.sql:721-786,904-935`);
  two-tenant AI isolation test (`tests/test_tenant_rls.py:1214-1282`); `PUBLIC` EXECUTE revoked
  (`grant-runtime-privileges.sql:52`).
- **DB roles and migrations:** non-superuser `NOINHERIT NOBYPASSRLS` roles and fail-closed AI
  password guard (`scripts/db/bootstrap-roles.sql:11-72`, `scripts/dev-env-setup.sh:153-160`); single
  Alembic head 0036 with tested lineage (`tests/test_migration_lineage.py:37-61`); 0036 is
  conditional on role existence and its downgrade restores the least-privilege state
  (`0036_ai_least_privilege.py:52-99`).
- **AP payment controls:** post-lock tenant comparisons
  (`ap_payment_controls.rs:491-494,746-749,874-877,1078-1084`), creator≠approver
  (`:512-519`), append-only approvals (`grant-runtime-privileges.sql:32-35`), posting blocks
  HELD/REJECTED/unapproved payments (`settlement.rs:243-278`).
- **Web UI:** dynamic values are escaped or written via `textContent` (`web/app.js:142,512,
  930-999`); PKCE verifier/state/token stay in memory, state is checked, and callback origin/source
  are validated (`web/app.js:244-500`).
- **Secret handling:** no secret values committed; `.devcontainer/.env` is ignored and mode 0600
  (`scripts/dev-env-setup.sh:38,79`); Kubernetes secrets are referenced via `secretKeyRef`
  (`k8s/staging/outbox-worker.yaml:63-78`); no bearer tokens or credentials are logged
  (`rust-api/src/observability.rs`).

## Evidence method

- Enumerated the exact 123-file delta with `git diff --name-status ef7f48d..81c4ea6` (read-only).
- Read the changed security-relevant files and their exact diffs (`auth.rs`, Compose/staging
  manifests, `ai_tools.rs`, `settlement.rs`, DB scripts, tests); grepped the tree for RLS policy
  templates, `SECURITY DEFINER`, `PUBLIC` grants, `AssertSqlSafe`, secret/env names and logging of
  credentials.
- Static review only: no tests, builds, Compose, database or cluster were executed; no files were
  modified or committed; secret values are referenced by location only.
