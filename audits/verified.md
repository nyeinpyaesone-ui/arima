# Verified findings — arima (phase-4 QA panel)

**Date:** 2026-12-23 · **Verified against HEAD:** `0cc77c8` (branch `fix/devops-audit-remediation`; local `origin/main` ref stale at `6e3629e` = panel start; the five fix commits `0cbbbbb`, `6eea775`, `cd05c06`, `9fe4093`, `0cc77c8` are all ancestors of HEAD — working tree inspected directly) · **Method:** read-only source re-verification of every raw finding; no Docker/PostgreSQL executed (repo rule: CI only).

## Verdict summary

| Verdict | Critical | Major | Minor | Total |
|---|---|---|---|---|
| CONFIRMED (still present at HEAD) | 0 | 1 | 4 | 5 |
| FIXED (by post-audit commits) | 0 | 2 | 3 | 5 |
| REJECTED (fabrication / not reproducible) | 0 | 0 | 0 | 0 |
| UNVERIFIABLE (needs live env) — as findings | 0 | 0 | 0 | 0 |
| **[verifier-discovered]** | 0 | 1 | 0 | 1 |

**Ranked verified list: 0 critical · 2 major · 4 minor.** Raw panel input: 11 findings (code 1M+3m, security 2m, devops 2M+3m); one cross-audit duplicate merged (code MINOR-1 == security MINOR-2); 0 dropped as fabricated; 2 open verification items recorded below (not findings).

Layer A evidence caveat: CI run 51255200258 (branch `devcontainer-qa` @ `6e3629e`) is green for Rust+PostgreSQL qualification and compile/release build, but **predates all five fix commits** — the fixes themselves are not covered by any observed CI run. `rust-clippy.yml` / `hadolint.yml` are non-gating template SARIF workflows (AGENTS.md Known traps) and are not cited anywhere in this report.

---

## Findings table

| Raw ID | Area | Raw sev | VERIFIED sev | Verdict | Evidence at HEAD (`0cc77c8`) | Fix commit |
|---|---|---|---|---|---|---|
| CODE-MAJ-1 | runtime wiring | MAJOR | **MAJOR** | CONFIRMED | `rust-api/src/main.rs:300-311`; `.devcontainer/compose.yaml:17-46,65-94` (no `ARIMA_DB_AI_URL` in app-1/app-2); `scripts/arima-rust.sh:69-116,148`; `.github/workflows/arima-core-qualification.yml:490`; `k8s/staging/` (no match) | — (6eea775 fixed the adjacent bootstrap-credentials path only) |
| CODE-MIN-1 | AI audit trail | MINOR | **MINOR** | CONFIRMED (merged w/ SEC-MIN-2) | `rust-api/src/ai_tools.rs:173-197` (ai_tx commit :193-196) vs `:224-237` (audit on main tx); consumer `rust-api/src/ai_agent.rs:536-575` | — |
| CODE-MIN-2 | migration 0036 | MINOR | **MINOR** | CONFIRMED | `migrations/versions/0036_ai_least_privilege.py:52-75` == `:78-99` (byte-identical statement lists); docstring `:81-84` | — |
| CODE-MIN-3 | refactor cleanup | MINOR | **MINOR** | CONFIRMED | `rust-api/src/fulfillment/mod.rs:42-44,67-72` (pure pass-through wrappers) | — |
| SEC-MIN-1 | migration 0036 | MINOR | **MINOR** | CONFIRMED | `migrations/versions/0036_ai_least_privilege.py:38-49` (`$exec$`/`$$` delimiters), `:17-21`, `:24-30` (`$` unescaped) | — |
| SEC-MIN-2 | AI audit trail | MINOR | (merged) | CONFIRMED | duplicate of CODE-MIN-1 — see dedupe mapping | — |
| DEV-MAJ-1 | local bootstrap | MAJOR | — | FIXED | `compose.yaml:28-29,76-77,157-158`; `dev-env-setup.sh:90-94,133-142,153-160`; `bootstrap-roles.sql:46-60` | `6eea775` |
| DEV-MAJ-2 | staging deploy gate | MAJOR | — | FIXED (residual → VDF-1) | `kubernetes-staging-manifest-validation.yml:345-357`; `staging-deploy-preflight.py:153-190,193-213,284-315`; `tests/test_staging_deploy_preflight.py:239-301` | `9fe4093` |
| DEV-MIN-3 | staging observability | MINOR | — | FIXED | `kubernetes-staging-manifest-validation.yml:403-430`; `rust-api/src/logging.rs:8-28`; `main.rs:89,98`; `observability.rs:74` | `0cc77c8` |
| DEV-MIN-4 | docs accuracy | MINOR | — | FIXED | `AGENTS.md` — zero `workflow_call`/release-pipeline matches; `:33` now "deploy only via the gated dispatch" | `0cbbbbb` |
| DEV-MIN-5 | docs accuracy | MINOR | — | FIXED | `docs/operations/pre-deployment-runbook.md:20-21` (head 0036), `:71` (lineage row), `:76` (reversibility note) | `cd05c06` |
| VDF-1 | staging deploy gate | — | **MAJOR** | **[verifier-discovered]** | `scripts/operations/staging-deploy-preflight.py:175-189` | — |

(DEV-MIN-3/4/5 numbering per the triage brief; in `audits/devops.md` they are the 1st/2nd/3rd minors.)

---

## Notes on CONFIRMED findings

### CODE-MAJ-1 — Least-privilege AI role is inert at runtime: `ARIMA_DB_AI_URL` is set by no deployment (MAJOR)
Re-verified line-by-line at HEAD. `main.rs:300-311` still builds the AI pool solely from `ARIMA_DB_AI_URL`. Commit `6eea775` wired the AI-role **credentials** path (compose db-service forwarding, bootstrap guard, dev-env fail-closed check) but did **not** forward `ARIMA_DB_AI_URL` to any API surface:
- `.devcontainer/compose.yaml` app-1 `:17-46` and app-2 `:65-94` map `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` (`:28-29`, `:76-77`) and the db service gets them (`:157-158`) — but no service maps `ARIMA_DB_AI_URL`. `docker compose exec` (`arima-rust.sh:148` `run`, `:69-116` `start_api`) inherits the container env, so the API never sees the variable → `state.ai_database` is `None`.
- CI launches the API with only `RUST_DATABASE_URL` (`arima-core-qualification.yml:490`) → no qualification run exercises the AI-role path.
- `k8s/staging/` contains no `ARIMA_DB_AI_URL` (repo grep: zero matches) and `KUBERNETES-STAGING-PLAN.md` never mentions `arima_ai` — staging has no AI-role wiring at all.
- Related gap still present: `dev-env-setup.sh:90-94` back-fills `ARIMA_DB_AI_USER`+`ARIMA_DB_AI_PASSWORD` into a legacy `.devcontainer/.env` but not the URL (only fresh generation at `:67` writes it) — so even adding the compose mapping later would silently yield an empty URL for legacy env files.

Repro: bring the stack up (`bash scripts/arima-rust.sh up`), POST `/api/v1/ai/agent/runs` with a `procurement.search_suppliers` tool call → `ai_tools.rs:173` takes the `else` branch and the supplier SELECT runs on the main `arima_runtime` pool. The control issue-112/PR-141 exists to add is inert in every environment.
Severity rationale: kept at MAJOR, not critical — the fallback is still tenant-scoped (`WHERE tenant_id=$1` + forced RLS) and `arima_runtime` may legitimately read `suppliers`, so no data exposure today; the harm is a delivered-but-inactive defense-in-depth layer and an unmet feature purpose.
**Correction to the raw finding:** the audit's "doc that asserts otherwise" framing is overstated — `docs/operations/environment-variables.md:34` honestly states "Optional; when unset the AI tool path falls back to the main application pool." The core defect (no deployment sets the variable; the control never engages) is unaffected.
Fix: map `ARIMA_DB_AI_URL` into app-1/app-2 `environment:` (mirroring `RUST_DATABASE_URL`), handle the legacy-env case in `dev-env-setup.sh`, set it in the qualification API step and staging manifests; or derive the URL in `main.rs` from `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` and log/fail when the AI role is provisioned but `ai_database` is `None`.

### CODE-MIN-1 + SEC-MIN-2 — AI tool read commits before its audit write; audit failure loses the trail (MINOR, merged)
Both audits describe the same defect in the same code; merged (see dedupe). Re-verified: on the `ai_pool` branch the supplier SELECT is committed on `ai_tx` at `ai_tools.rs:193-196` **before** the `ai.agent.tool.executed`/`denied` audit row is written and committed on the main-pool `tx` at `:224-237`. A transient main-DB fault between the two commits → `execute_read_tool` returns `SERVICE_UNAVAILABLE`, `tx` rolls back, the read already happened (result discarded, no exposure) but no audit record exists; `ai_agent.rs:549-574` finalizes the run `FAILED`/`tool_execution_failed`. Non-repudiation of AI tool usage is silently broken. The non-`ai_pool` fallback path is safe (uncommitted read rolls back with `tx`). Line numbers match both audits exactly.
Note: a fix ("AI tools single-transaction audit gap") exists on an **unmerged** feature branch (reflog `4e4d1a6`/`3865e9d`) — it is not in this tree; do not count it as closed.
Fix: perform read+audit on one connection/transaction, or treat audit-write failure as non-fatal on this path (log, still return the result).

### CODE-MIN-2 — Migration 0036 `downgrade()` byte-identical to `upgrade()`; docstring overstates (MINOR)
Re-verified: `0036_ai_least_privilege.py:52-75` and `:78-99` contain the same seven-statement list (revoke-all → `USAGE ON SCHEMA public` + column-SELECT on `suppliers`). The `downgrade()` docstring (`:81-84`) claims it "restore[s] the pre-0036 state"; in the standard flow the pre-0036 state is *role absent* (bootstrap-roles.sql creates `arima_ai` as part of this very changeset — the code audit's diff-anchored analysis, `15f2244^..6e3629e`), so the rollback is a no-op re-application that leaves the role at the narrowed state. For a manually provisioned role with grants beyond that baseline, the downgrade does not reconstruct them (fail-closed direction, so not a security regression). `CODING-STANDARDS.md` requires "a tested downgrade **or** documented irreversible rationale" — neither is met by a byte-identical re-apply with an inaccurate docstring.
**Conflict note:** `audits/security.md` re-verified this same area as "FIXED … matching the pre-0036 state". That verdict rests on assuming `arima_ai` pre-existed with exactly `USAGE` + column-SELECT; the code audit's diff-anchored analysis shows it did not. The byte-identical duplication is the verified fact; this finding stands on the code audit's analysis.
Fix: replace the body with an explicit no-op + irreversibility comment and correct the docstring, or genuinely reconstruct the prior grant set.

### CODE-MIN-3 — `fulfillment/mod.rs` kept both one-line wrappers the refactor was meant to delete (MINOR)
Re-verified: `fulfillment/mod.rs:42-44` (`fn error` → `domain::error_response`) and `:67-72` (`async fn begin` → `domain::begin_tenant`) are pure pass-throughs; sibling modules deleted their equivalents in `f23d57c`. No behavior change; cleanup only.

### SEC-MIN-1 — Migration 0036 role-name interpolation can collide with its dollar-quote delimiters (MINOR)
Re-verified: `_conditional_sql` (`0036:38-49`) still wraps statements in `EXECUTE $exec$…$exec$` inside `DO $$ … $$;`; `_ai_literal` (`:24-30`) doubles `'` only; `$` is neither escaped by `identifier_preparer.quote` nor accounted for in the delimiters. A role name containing `$exec$` (or `$$`) truncates the string early; per the audit's grammar trace the result is always a syntax error (odd quote count) → the block aborts **fail-closed**, trailing text never executes. Threat model is identical to the previously fixed literal injection (env-var control implies migrator credentials), so this is a migration-breaking robustness defect, not an executable injection. Untouched by all five fix commits.
Fix: validate `ARIMA_DB_AI_USER` before interpolation (e.g. `re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", ai_role)` with a clear error) or build the DO block without dollar-quoted dynamic SQL.

---

## Notes on FIXED findings

- **DEV-MAJ-1 (AI-role credentials never reach DB bootstrap; empty-password `arima_ai`) — FIXED by `6eea775`.** Both documented failure paths are closed: (A) silent empty-password role creation — `dev-env-setup.sh:153-160` now rejects an AI password shorter than 32 URI-safe chars (exit 1) on **both** host and in-container paths, and `bootstrap-roles.sql:46-60` adds a DO-block guard that raises on an empty `ai_password` (covers direct psql invocations); (B) host-path hard failure (`CREATE ROLE ""` → zero-length identifier) — `compose.yaml:157-158` now forwards `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` into the db service, so `run_admin_sql`'s `--set ai_user/ai_password` (`dev-env-setup.sh:194-197`) resolves to real values inside the container. CI is unaffected: the role-provisioning step uses a run-scoped `AI_PASSWORD` (`arima-core-qualification.yml:206,223-226`) and the smoke stack generates a 48-hex AI password before compose starts (`:247` → `dev-env-setup.sh:66`), so the new guard passes there. The audit's suggested "CI assertion that the password is non-empty" is subsumed by the stronger fail-closed guards (prevent rather than detect). Residual (not a finding): the verifier still checks role attributes/grants, never password strength; the strength check lives only in the script path.
- **DEV-MAJ-2 (deploy gate checked NetworkPolicy existence, not default-deny; preflight off the deploy path) — FIXED by `9fe4093`.** The deploy job now exports the live policies (`kubectl get networkpolicy -n arima-staging -o yaml`) and runs `staging-deploy-preflight.py --network-policies-only` over them (`kubernetes-staging-manifest-validation.yml:345-357`), on the path that deploys, after cluster-identity checks and before digest pinning/apply. The script's shared `validate_network_policies` (`staging-deploy-preflight.py:153-190`) requires a default-deny policy (podSelector `{}`, policyTypes ⊇ {Ingress, Egress}, no rules) and rejects explicit broad CIDRs; the `--network-policies-only` mode fails closed (`:305-315`) and handles `kubectl` List/NetworkPolicyList wrappers (`:193-213`). Regression tests for the new mode exist (`tests/test_staging_deploy_preflight.py:239-301`). The existence check (`:340-343`) remains as a first line. **Residual bypass discovered during verification — see VDF-1 below.**
- **DEV-MIN-3 (staging reports build revision "unknown") — FIXED by `0cc77c8`.** The deploy job injects `ARIMA_BUILD_REVISION: "<API image digest>"` into the `arima-api-config` ConfigMap `data:` block of the temporary manifest copy (`kubernetes-staging-manifest-validation.yml:403-430`), failing closed if the anchor is restructured (`:424-428`). The injected `sha256:…` value passes the consumer's charset/length filter (`logging.rs:17-24`) and is exposed via `/health` + `/metrics` payloads (`main.rs:89,98`), startup logs (`logging.rs:52`) and the metrics label (`observability.rs:74`). The digest is an immutable identity, satisfying plan §4's requirement.
- **DEV-MIN-4 (AGENTS.md claimed a `workflow_call` release-pipeline deploy path) — FIXED by `0cbbbbb`.** Repo grep of `AGENTS.md`: zero matches for `workflow_call` or "release pipeline"; the k8s bullet now reads "deploy only via the gated dispatch in the CI section" (`AGENTS.md:33`). The `workflow_call` contract in the staging workflow (`:35-60`) remains unwired, but AGENTS.md no longer overstates it (the plan §5.4 phrasing was already accurate per the audit).
- **DEV-MIN-5 (pre-deployment-runbook stale at 0035; P6-7 regression) — FIXED by `cd05c06`.** `docs/operations/pre-deployment-runbook.md:20-21` records the head as `0036_ai_least_privilege`; the §2 lineage table includes the 0036 row (`:71`, with the role-conditional effect and runtime-compatibility note); the reversibility note references the 0036 downgrade (`:76`). P6-7 is no longer regressed.

---

## [verifier-discovered] findings

### VDF-1 — Live NetworkPolicy content check misses allow-all rules that carry no explicit broad CIDR (MAJOR)
Discovered while verifying DEV-MAJ-2's fix. `validate_network_policies` (`staging-deploy-preflight.py:175-189`) rejects broad CIDRs **only** when a rule carries an explicit `ipBlock.cidr` in `BROAD_CIDRS`. Kubernetes allow-all formulations that contain no `ipBlock` — an empty egress rule (`egress: [{}]`) or a `to: [{podSelector: {}}]` peer (empty selector matches all pods) — pass the check. Under K8s union semantics, a default-deny policy plus such a second policy re-opens unrestricted egress for the selected pods.
Repro: supply live policies `[default-deny (podSelector {}, [Ingress,Egress], no rules), allow-all-egress (podSelector {}, policyTypes [Egress], egress: [{}])]` → `staging-deploy-preflight.py --network-policies-only` exits 0 (default-deny present ✓; no broad-CIDR string in any rule ✓) → the deploy job proceeds with pods having unrestricted egress. This is the canonical shape of the audit's own "debugging allow-all egress rule" example — the CIDR-explicit variant (`ipBlock: 0.0.0.0/0`) is caught (`tests/test_staging_deploy_preflight.py:280-294`), the empty-rule variant is not.
Scope: the same ruleset backs the manual path (plan §6.6/§10 runs the full preflight over render + policies), so the gap is systematic, not deploy-path-specific. Latent today: P6-3 still true (no NetworkPolicy exists in `k8s/staging/`; the existence check fails closed until the owner supplies an approved policy). Same impact class as the DEV-MAJ-2 the panel rated MAJOR; fix is cheap.
Fix: in `validate_network_policies`, also reject non-narrow exception rules (rules with no `to`/`from` peers, empty `podSelector`/`namespaceSelector` peers) or require every non-default-deny rule to carry a narrow `ipBlock`/`podSelector`/`namespaceSelector`; add the empty-rule and empty-podSelector cases to `tests/test_staging_deploy_preflight.py`.

---

## Open verification items (NOT findings — carried per triage brief)

1. **Guarded-write-as-`arima_runtime` coverage / trigger firing under `REVOKE EXECUTE … FROM PUBLIC`** (the code reviewer's inconclusive experiment). Coverage audit at HEAD:
   - `scripts/db/verify-runtime-security.sql` performs **no DML** — catalog/ACL assertions only; it does not cover guarded writes.
   - CI ordering is favorable: pytest (`arima-core-qualification.yml:518-540`) runs **after** `grant-runtime-privileges.sql` (`:410`, including the `:52` revoke) with `RUST_DATABASE_URL` = `arima_runtime` (`:170`), and `tests/conftest.py:56-64` exposes that as `runtime_engine`.
   - One enforcement canary exists: `tests/test_finance.py:377-452` (`test_posted_invoice_lines_are_immutable_for_tenant_runtime_role`) attempts `UPDATE sales_invoice_lines …` as `arima_runtime` with tenant context set, expecting `DBAPIError`. Runtime retains UPDATE on that table (not in the revoke list, `grant-runtime-privileges.sql:9-44`) and the `{table}_posted_immutable` trigger exists (`0018_financial_document_immutability.py:60-66`), so the trigger is the only possible error source. `tests/test_finance.py` is untouched by all five fix commits, so green run 51255200258 (which ran the full suite, `ARIMA_REQUIRE_DB_TESTS=1`) covered this test → empirical evidence the guard trigger **did fire** for a non-owner DML user under the revoke, for that guard/table/role combination.
   - Remaining gaps: the canary is **not** in the `--require` list (`:530-540`) — deletion or rename would pass CI silently; there is no runtime-role enforcement test for `arima_guard_ai_agent_run` (`ai_agent_runs`; runtime retains UPDATE, only DELETE revoked) or `arima_prevent_posted_journal_mutation` (`journal_lines`); `test_finance.py:482-511` (runtime INSERT into `accounting_periods`) is a compatibility check only — it passes even if the trigger never fires. Generalizing from one guard function to all is reasoning (trigger manager invokes trigger functions outside the SQL call-site privilege check), not measurement.
   - Recommended closure: add `test_posted_invoice_lines_are_immutable_for_tenant_runtime_role` to `--require`; add explicit runtime-role enforcement tests for the `ai_agent_runs` and `journal_lines` guards.
2. **No CI run at HEAD `0cc77c8`.** Green run 51255200258 covers `6e3629e` only. None of the five fix commits touch `rust-api/` sources or `tests/test_finance.py`, so API/runtime verdicts remain representative; what is uncovered is the dev-env/compose path (`6eea775`) and the staging-workflow changes (`9fe4093`, `0cc77c8`). Recommended before the gate: dispatch `arima-core-qualification.yml` and the staging-manifest validate job at HEAD (both are runner-side; no cluster needed for validate).

---

## Dedupe mapping

- **CODE-MIN-1** (`audits/code.md` "AI tool read commits before its audit write…") **== SEC-MIN-2** (`audits/security.md` same title, "carried over, still present") → merged into one MINOR finding; both audits cited. Same root cause, same lines (`ai_tools.rs:173-237`, `ai_agent.rs:537-574`).
- **SEC-MIN-2's prior-audit cross-reference** ("[was MINOR] `execute_read_tool` audit on main pool — STILL PRESENT") is the same item, not a separate finding.
- **Conflict, not a duplicate:** security audit's prior-audit re-verification "[was MINOR] migration 0036 downgrade … FIXED" vs code audit CODE-MIN-2 ("still overstated"). Same subject matter, contradictory verdicts; resolved in favor of the code audit's diff-anchored analysis (byte-identical duplication confirmed at HEAD; pre-0036 standard state was role-absent). See CODE-MIN-2 note.
- **DEV-MIN-3** (ARIMA_BUILD_REVISION): checked for overlap with the code audit — none (code audit does not mention it). No merge.
- **DEV-MAJ-1 vs CODE-MAJ-1:** related area (AI-role wiring) but distinct defects — DEV-MAJ-1 was credentials-never-reach-bootstrap (FIXED by `6eea775`); CODE-MAJ-1 is runtime-pool-never-receives-the-URL (CONFIRMED). Not merged.

---

## Final ranked list (verified only — what phase 5 / the gate judge consumes)

### [CRITICAL]
None.

### [MAJOR]
1. **CODE-MAJ-1 — Least-privilege AI role inert at runtime: `ARIMA_DB_AI_URL` set by no deployment** (raised by: ship-code-reviewer; CONFIRMED at HEAD after `6eea775`).
   - `rust-api/src/main.rs:300-311` · `.devcontainer/compose.yaml:17-46,65-94` · `scripts/arima-rust.sh:69-116,148` · `arima-core-qualification.yml:490` · `k8s/staging/` (no match) · repro: stack up → POST `/api/v1/ai/agent/runs` with `procurement.search_suppliers` → supplier SELECT runs on the main `arima_runtime` pool because `ai_database` is `None` everywhere.
   - fix: map `ARIMA_DB_AI_URL` into app-1/app-2 compose env (+ legacy-env handling in `dev-env-setup.sh:90-94`), set it in the CI API step and staging manifests, or derive it in `main.rs` from `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` and fail/log when the AI role is provisioned but the pool is `None`.
2. **VDF-1 — Live NetworkPolicy content check misses allow-all rules without an explicit broad CIDR** ([verifier-discovered]; residual of the FIXED DEV-MAJ-2, same impact class, latent until P6-3 resolves).
   - `scripts/operations/staging-deploy-preflight.py:175-189` · repro: live policies = default-deny + `egress: [{}]` → `--network-policies-only` exits 0 → deploy proceeds with unrestricted staging egress (K8s union semantics).
   - fix: reject non-narrow exception rules (no peers / empty selectors) in `validate_network_policies`; extend `tests/test_staging_deploy_preflight.py`.

### [MINOR]
3. **CODE-MIN-1 (+SEC-MIN-2) — AI tool read commits before its audit write; audit failure loses the trail** (raised by: ship-code-reviewer + ship-security-reviewer; CONFIRMED).
   - `rust-api/src/ai_tools.rs:173-197` vs `:224-237` · repro: transient main-DB fault between the ai_tx commit (`:193-196`) and the audit commit (`:235-237`) → read committed, audit row rolled back, run finalized `FAILED`/`tool_execution_failed` (`ai_agent.rs:549-574`), no `ai.agent.tool.executed`/`denied` record.
   - fix: same-transaction read+audit, or treat audit-write failure as non-fatal on the `ai_pool` path (log + return result).
4. **CODE-MIN-2 — Migration 0036 `downgrade()` byte-identical to `upgrade()`; docstring overstates** (raised by: ship-code-reviewer; CONFIRMED; security audit's contrary "FIXED" verdict addressed above).
   - `migrations/versions/0036_ai_least_privilege.py:52-75` == `:78-99`; docstring `:81-84`.
   - fix: explicit no-op + irreversibility comment with corrected docstring, or genuinely reconstruct the prior grant set.
5. **SEC-MIN-1 — Migration 0036 role-name interpolation can collide with its dollar-quote delimiters** (raised by: ship-security-reviewer; CONFIRMED; fail-closed abort, not executable injection).
   - `migrations/versions/0036_ai_least_privilege.py:38-49,17-21,24-30`.
   - fix: validate `ARIMA_DB_AI_USER` against `[A-Za-z_][A-Za-z0-9_]*` before interpolation, or drop dollar-quoted dynamic SQL.
6. **CODE-MIN-3 — `fulfillment/mod.rs` kept both one-line wrappers the refactor was meant to delete** (raised by: ship-code-reviewer; CONFIRMED; cleanup only).
   - `rust-api/src/fulfillment/mod.rs:42-44,67-72`.
   - fix: delete the wrappers; call `domain::error_response`/`domain::begin_tenant` at call sites.

**Dropped ledger:** 0 rejected as fabricated; 0 downgraded to unverified. One framing correction folded into CODE-MAJ-1 (the `environment-variables.md:34` "docs assert otherwise" claim is overstated — the doc honestly documents the optional fallback; core defect unaffected). Two open verification items (trigger-firing coverage; no CI at HEAD) are recorded above as verification gaps, not findings, per the triage brief.

---

## P6 context (status lines, not panel findings)

- **P6-1 (no CI secret scan / pre-commit backstop): still open.** Re-verified: zero `gitleaks|secret-scan|trufflehog` matches across `.github/workflows/`. `.pre-commit-config.yaml` exists (client-side, gitleaks v8.30.1) but the hook is not installed; `docs/operations/production-runbook.md:23` still claims "(no `.pre-commit-config.yaml`)" — stale within this changeset.
- **P6-2 (HSTS / proxy headers): still accurate, correctly deferred** (no ingress/TLS layer exists; ClusterIP-only by design).
- **P6-3 (no default-deny NetworkPolicy): still accurate.** `k8s/staging/` contains no NetworkPolicy; the deploy gate fails closed without one. DEV-MAJ-2's fix sharpens the gate for when a policy is supplied; it does not change P6-3. VDF-1 becomes live only when P6-3 is resolved.
- **P6-4 (no external uptime check / alert channel): still accurate.**
- **P6-5 (backup strategy specified, unimplemented): still accurate.**
- **P6-6 (exact-head qualification at current HEAD): open** — see verification item 2 (no CI run at `0cc77c8`).
- **P6-7 (pre-deployment-runbook stale): regressed at audit time (stale at 0035 with 0036 in the changeset); FIXED by `cd05c06`** — confirmed at HEAD.
- **P6-8 (GH013 v0.1.0 tag block): unchanged.** Consequence stands: it blocks the first tag-driven image publish, so the manual staging deploy path (`image-tag=<published tag>`) cannot be exercised until a new tag publishes images.

## Reviewer caveats carried forward

- The code reviewer ran **no DB-backed tests locally** (podman `newuidmap` failure); its MAJOR/minors are static-analysis findings. All cited line numbers were re-read at HEAD and match.
- Security reviewer's prior-audit spot-checks hold at HEAD: `verify-runtime-security.sql:721-786` (AI-role membership/`SET` scan via `pg_temp.arima_forbidden_acl`, fail-closed) ✓; `grant-runtime-privileges.sql:52` (`REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC`) ✓.
- The code reviewer's mid-review observation that `bootstrap-roles.sql` gained an empty-AI-password guard (now `:46-60`) is expected tree movement (`6eea775`), verified present.
- `rust-clippy.yml` / `hadolint.yml` are non-gating template SARIF workflows (AGENTS.md Known traps); neither is cited as evidence anywhere in this report.