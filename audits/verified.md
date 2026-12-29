# Verified findings — arima (verified at HEAD 02ce193; disposition at HEAD 23c7ce4, local main ahead of origin/main)

> Historical audit snapshot — retained for traceability only. Per AGENTS.md, it does not override current source documents and does not qualify any commit newer than the HEAD cited inside.

Verification method: static re-reading of the cited source files only. I cannot execute
`cargo test`/`clippy`/build, run pytest against a live database, or run kubectl/compose in this
sandbox (no Docker/Podman/PostgreSQL/cluster available), per AGENTS.md. Every finding below was
confirmed by reading the actual file at the cited location and stating a concrete reproduction
condition derived from that code. Nothing was executed live; no finding is claimed as
"test-executed." Where the project's own docs record the same gap (runbook "open gaps"), that is
cited as corroborating evidence.

## Summary: 2 critical (verified) · 7 major · 6 minor · disposition at 23c7ce4: 12 fixed (static-only), 3 blocked (owner/infra) · (dropped: 0 fabricated, 0 unverified) · deduped: 0

All 15 panel findings are CONFIRMED genuine and reproducible from source. None were dropped
(fabrication / not-a-violation / already-fixed) and none were deduped (each is a distinct root
cause). No `[verifier-discovered]` findings were added — no new issue surfaced during verification.
Severity re-ranked where the verified record supports it; all panel severities stand.

Disposition as of 2026-12-24 (local HEAD `23c7ce4`, not pushed): 12 findings are fixed in source
(`e15b5b4`, `a3e8fb2`, `be4dba5`, `23c7ce4`) and verified by static re-reading only; 3 findings
(2, 8, 9) are owner/infra blockers that cannot be closed by repo code. No tests/builds/CI/cluster
commands were executed in this sandbox; CI qualification and any runtime verification are pending
push and owner action.

---

### [CRITICAL] AP auto-approve overrides explicit rejections → rejected supplier payment becomes APPROVED and postable
- raised by: ship-code-reviewer (finding 1)
- file:line: `rust-api/src/ap_payment_controls.rs:595-670`, decisively `:617-626` (`recompute_approval_status` auto-approve branch); exercised via `vote_on_payment` at `:416-591`; posting gate at `settlement.rs:252-285`
- severity: CRITICAL (verified)
- status: FIXED (static-only) — commit `e15b5b4`. `recompute_approval_status` now counts recorded
  `REJECTED` decisions before the auto-approval branch and returns/stores `REJECTED`
  (`rust-api/src/ap_payment_controls.rs:620-639`), so explicit rejections can no longer be
  overwritten. Not test-executed locally; CI qualification pending push.
- confirmation: source matches the claim exactly. `recompute_approval_status` enters the `auto` branch at line 617 and executes
  `UPDATE supplier_payments SET approval_status='APPROVED', approved_by=NULL, approved_at=NULL WHERE id=$1` then returns `"APPROVED"` — before any check of recorded `REJECTED` decisions. The `rejected_count > 0` short-circuit at `:646` lives only in the non-auto branch. `settlement.rs:254` posts only when `approval_status == "APPROVED"` (REJECTED → conflict at `:261-266`). So an explicitly rejected payment in an auto-approve range is silently reversed to APPROVED and becomes postable; the response is self-contradictory (`decision="REJECTED"` but `approval_status="APPROVED"`).
- reproduction condition: (1) create active rule `min_amount=0, max_amount=1000, auto_approve=true`; (2) create DRAFT supplier payment for 100.00; (3) as a non-creator approver with `finance.supplier_payments.approve`, POST `/finance/supplier-payments/{id}/reject` with a valid `Idempotency-Key`. `vote_on_payment` records the REJECTED approval, then `recompute_approval_status` sets `approval_status='APPROVED'`. Client receives `approval_status="APPROVED"` despite rejecting. (4) POST `/finance/supplier-payments/{id}/post` succeeds because `approval_status=="APPROVED"` — funds disbursed for a payment explicitly rejected. Financial control bypass / erroneous disbursement.
- fix: in the auto branch of `recompute_approval_status`, count recorded decisions first; if `rejected_count > 0` return `"REJECTED"` (only auto-approve when no rejection and `approved_count >= needed` or no rule requires manual approval). Do not unconditionally NULL `approved_by`/`approved_at` on a path that overrides a rejection.

### [CRITICAL] No scheduled PostgreSQL backup and no proven restore drill against real data
- raised by: ship-devops-reviewer (finding 7)
- file:line: `docs/operations/production-runbook.md:62,85-91`; `scripts/qualification/postgres-recovery-smoke.sh:1-80`; `docs/operations/KUBERNETES-STAGING-PLAN.md:62-68,115,126`
- severity: CRITICAL (verified)
- status: BLOCKED (owner/infra) — follow-up `73c03fa` adds the scheduled
  `k8s/staging/backup-cronjob.yaml` manifest (daily `pg_dump`, digest-pinned image), but
  backup/restore validation remains blocked: owner must supply `BACKUP_DESTINATION`,
  `arima-api-secrets`, offsite storage and a rehearsed live restore drill.
  `postgres-recovery-smoke.sh` remains fixture-level only.
- confirmation: the runbook itself records this as open gap #5 (line 91) and states at line 62 "The scheduled timer and the real restore drill are phase-7/provision items." `postgres-recovery-smoke.sh` is fixture-level only: it requires `ARIMA_ENABLE_RECOVERY_SMOKE=1`, refuses any database not on loopback named `arima_ci|arima_rust_test|arima_dev` (lines 45-48), and never touches a hosted/staging database. No backup CronJob/systemd timer/workflow and no restore script exist in the repo.
- reproduction condition: confirm there is no backup CronJob/timer/workflow and no restore script in the repo; the only restore test runs against a disposable CI database, not staging/production data. Any data-loss incident (volume/disk loss, corruption, destructive migration) would be unrecoverable without improvised provider-console heroics; the documented RPO/RTO (≤15 min / ≤4 h) is unverifiable.
- fix: implement scheduled database backups (managed PITR + offsite encrypted copy, or a Kubernetes CronJob/operator writing offsite backups with separate keys), add a restore script and a documented, rehearsed restore drill (restored DB, `alembic current` == head, RLS/ACL checks, measured RTO) as a gate before operations sign-off and any data-bearing staging/production deployment.

---

### [MAJOR] `supplier_payments.approved_by` never populated on approval
- raised by: ship-code-reviewer (finding 2)
- file:line: `rust-api/src/ap_payment_controls.rs:619` (auto branch explicitly `approved_by=NULL`) and `:654-660` (manual branch sets only `approved_at=now()`, omits `approved_by`); column added by migration `0035_ap_payment_controls.py:78`
- severity: MAJOR (verified)
- status: FIXED (static-only) — commit `e15b5b4`. Both the auto-approval and manual approval paths
  now set `approved_by=$2, approved_at=now()` (`rust-api/src/ap_payment_controls.rs:640-643,
  677-680`). Not test-executed locally; CI qualification pending push.
- confirmation: source matches. Line 619 `...SET approval_status='APPROVED', approved_by=NULL, approved_at=NULL...`; line 655 `...SET approval_status='APPROVED', approved_at=now()...` (no `approved_by`). Inconsistent with `purchase_orders.rs:366` and `supplier_advances.rs:279` which set `approved_by=$3, approved_at=now()`.
- reproduction condition: POST `/finance/supplier-payments/{id}/approve` (dual requirement satisfied) on a DRAFT payment → `approval_status='APPROVED'`, `approved_at=now()`, but `approved_by` remains `NULL`. An auditor querying `supplier_payments.approved_by` cannot determine the approving user; only recoverable by joining `ap_payment_approvals`.
- fix: on the manual-approve path set `approved_by = $approver_id` alongside `approved_at=now()`; on the auto-approve path either leave `approved_by`/`approved_at` as-is (system approval) or record a system actor, rather than unconditionally NULLing them.

### [MAJOR] Aging/trial-balance reports read under default READ COMMITTED → multi-snapshot inconsistency
- raised by: ship-code-reviewer (finding 3)
- file:line: `rust-api/src/finance_reports.rs:20-35` (`begin_report` uses `pool.begin()` at default READ COMMITTED), `:52-227` (`aging_report` details query `:103-120`, summary query `:142-160`, `as_of` query `:207-209` as separate statements), `:246-363` (`trial_balance` accounts query `:263-275`, totals query `:305-309`, per-currency balance checks `:322-335`)
- severity: MAJOR (verified)
- status: FIXED (static-only) — commit `a3e8fb2`. `begin_report` issues `SET TRANSACTION ISOLATION
  LEVEL REPEATABLE READ` before any report query (`rust-api/src/finance_reports.rs:20-38`), giving
  all aging/trial-balance statements one snapshot. Not test-executed locally.
- confirmation: `begin_report` (lines 26-35) calls `pool.begin()` with no `SET TRANSACTION ISOLATION LEVEL`, so each statement under default READ COMMITTED gets its own snapshot. Details/summary/`as_of` are separate fetches on the same tx; same for trial_balance accounts/totals/balance checks. Contrasts with `SERIALIZABLE` precedent in `inventory.rs:1628`, `treasury.rs:503`.
- reproduction condition: POST a balanced supplier-payment settlement (journal debit == credit) concurrently with a trial-balance request. If the journal commits between the accounts query (`:263`) and the totals query (`:305`), the account list and per-currency totals reflect different snapshots → report shows accounts that don't reconcile to totals, or a "balanced" flag that doesn't match the account list. Same class for aging: details vs `totals_by_currency` diverge if a receipt allocation commits between `:103` and `:142`.
- fix: issue `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` (or SERIALIZABLE) immediately after `pool.begin()` in `begin_report` (`finance_reports.rs:26-35`) so every statement in the report sees one snapshot.

### [MAJOR] DB transaction held across JWKS network fetch → connection-pool exhaustion DoS
- raised by: ship-security-reviewer (finding 4)
- file:line: `rust-api/src/auth.rs:455-464` (`authenticate_in_transaction` runs `verified_claims(token)` which may fetch JWKS over HTTP via `signing_key` at `:403` while the caller's transaction is open); invoked via `domain::authorize_in_transaction` (`domain.rs:56-64`) on an open transaction at `ap_payment_controls.rs:452,707,835,1036`, `ai_agent.rs:349,695,750`, `ai_tools.rs:142`
- severity: MAJOR (verified)
- status: FIXED (static-only) — commit `a3e8fb2`. `auth::authenticate` verifies the token/JWKS
  before opening its short transaction (`rust-api/src/auth.rs:441-457`); the in-transaction
  re-check was removed in favor of pure-CPU `domain::authorize_principal`
  (`rust-api/src/domain.rs:62-73`) used after pre-transaction authorization
  (e.g. `ap_payment_controls.rs:450`, `ai_agent.rs:349`). No runtime network I/O occurs while a
  pooled transaction is held. Not test-executed locally.
- confirmation: `authenticate_in_transaction` (auth.rs:455-465) calls `verified_claims(token)` at line 463 while holding the caller's open `tx`; `verified_claims` calls `signing_key(&issuer, &kid).await` (line 403) which fetches JWKS over HTTP on a cache miss. `domain.rs:56-64` confirms `authorize_in_transaction` calls `authenticate_in_transaction(token, tx)` on the open tx. `ap_payment_controls.rs:452` calls `domain::authorize_in_transaction(&h, &mut tx, permission)` after `pool.begin()` at `:441`. Pooled connection held during up-to-5s JWKS fetch. `authenticate()` (the non-transaction entry, auth.rs:438) correctly verifies before `begin()` — so the bug is specific to `authenticate_in_transaction`.
- reproduction condition: an authenticated principal holding any permission checked through `authorize_in_transaction` sends ~10 concurrent requests timed to a JWKS cache miss (cold start / just after 300s TTL, or unknown `kid` forcing refresh). Each request holds a DB connection during the up-to-5s fetch. Pool capped at 10 (`DATABASE_MAX_CONNECTIONS`, `main.rs:53`) → pool exhausted; every DB-backed endpoint returns SERVICE_UNAVAILABLE (DoS) until leases/TTL expire.
- fix: verify the token before opening the transaction (use `authenticate`/`domain::authorize`, which run `verified_claims` pre-`begin`), and pass the already-validated `Principal` into `authorize_in_transaction` so it performs no network fetch while holding a transaction.

### [MAJOR] AP hold/release-hold share one permission with no segregation or placer binding
- raised by: ship-security-reviewer (finding 5)
- file:line: `rust-api/src/ap_payment_controls.rs:672-805` (`hold_payment`, permission `finance.supplier_payments.hold`) and `:807-929` (`release_hold`, same permission). `hold_payment` stores only `hold_reason` — no `hold_by` (`:767`, `:778`).
- severity: MAJOR (verified)
- status: FIXED (static-only) — commit `be4dba5`. Migration `0037_ap_hold_segregation` adds
  `supplier_payments.hold_by` (tenant FK to users) and the separate
  `finance.supplier_payments.release_hold` permission; `hold_payment` records `hold_by` and
  `release_hold` requires the new permission and refuses self-release by the placer
  (`rust-api/src/ap_payment_controls.rs:789,801,839,914-920`; Alembic head now `0037`). Operators
  must grant the new release permission explicitly. Not test-executed locally.
- confirmation: both `hold_payment` (line 681) and `release_hold` (line 816) authorize with `principal(&h, &pool, "finance.supplier_payments.hold")`. `hold_payment` UPDATE at line 767 sets only `approval_status='HELD', hold_reason=$1` — no `hold_by`. So any principal with the hold permission can reverse any hold; no record of who placed it.
- reproduction condition: supervisor places a hold (`HELD`) on a suspicious draft payment to block posting pending review. A peer with the same `hold` permission releases it (`HELD` → `PENDING`), removing the review gate. If that peer also holds `finance.supplier_payments.approve` and is not the payment's creator, the approval SoD (approver ≠ creator) is satisfied, the payment is approved, and `settlement::post_supplier_payment` can post it — unauthorized payment execution enabled by a reversible hold control.
- fix: split the right (separate `release_hold` permission or require release by a different role), record `hold_by` on `supplier_payments`, and enforce that the releaser differs from the placer.

### [MAJOR] No server-side secret scanning in CI; client-side gitleaks hook not installed
- raised by: ship-devops-reviewer (finding 8)
- file:line: `.pre-commit-config.yaml:1-14`; `.github/workflows/` (no gitleaks/trufflehog/secret-scan job); `docs/operations/production-runbook.md:23,87`
- severity: MAJOR (verified)
- status: FIXED (static-only; CI run pending push) — commit `23c7ce4` adds
  `.github/workflows/secret-scan.yml` (checksum-pinned gitleaks v8.30.1, full-history
  `fetch-depth: 0`, push/PR to `main` + dispatch, `gitleaks git --redact --verbose --exit-code 1`).
  The gitleaks binary cannot execute in this sandbox (`Illegal instruction`), so the workflow run
  and branch-protection required-check enforcement remain to be confirmed server-side.
- confirmation: grep over `.github/workflows/*` returns no gitleaks/trufflehog/secret-scan job. `.pre-commit-config.yaml` configures gitleaks v8.30.1 but references a CI workflow template that does not exist in this repo; no `.git/hooks/pre-commit` installed, so bypassable with `--no-verify`, not enforced server-side. Corroborated by production-runbook.md:23 ("No `gitleaks`, `secret-scan` or equivalent job in any workflow") and open gap #1 (line 87).
- reproduction condition: commit a credential (database password, webhook secret, OIDC client secret) to any branch and push; no CI job scans the diff or history.
- fix: add a required gitleaks (or trufflehog) CI job scanning commits/history on push/PR and main, gated by branch protection; install the local pre-commit hook; or enable GitHub native secret scanning + push protection and record exact settings in the runbook.

### [MAJOR] No external uptime check, alert delivery, or on-call runbook
- raised by: ship-devops-reviewer (finding 9)
- file:line: `docs/operations/production-runbook.md:63,90`; `docs/operations/KUBERNETES-STAGING-PLAN.md:66, §7 Operations gate`; `k8s/staging/api.yaml:68-87`; `k8s/staging/outbox-worker.yaml:43-62`
- severity: MAJOR (verified)
- status: BLOCKED (owner/infra) — not repo-code-fixable. External uptime checks, a real alert
  channel, and an on-call runbook require owner-selected provider/channel/rotation;
  `docs/operations/production-runbook.md` records this as open gap #3 (lines 63, 89).
- confirmation: `/health/live`, `/health/startup`, `/health/ready` and worker `/health/live|ready` exist and are probed by Kubernetes (liveness/readiness probes present in api.yaml and outbox-worker.yaml), but there is no external uptime check, no alert destination/channel, no scrape/alert rules for `/metrics` or worker metrics, and no on-call/escalation runbook. `/metrics` is correctly internal-only (ClusterIP, no Ingress) but alerting/scrape config is a listed staging prerequisite, not implemented. Corroborated by production-runbook.md:63 (open gap #4, line 90).
- reproduction condition: stop the staging API or database; no external check fires an alert to a real channel (there is no channel configured).
- fix: add external uptime checks on `/health/live` + `/health/ready` (and key URLs) from outside the cluster, wire alert rules for health, DB readiness, outbox pending age/dead letters, and worker readiness to a named real channel (PagerDuty/Slack/email) with an on-call rotation, and document the on-call runbook. Keep `/metrics` excluded from any future ingress.

### [MAJOR] No default-deny NetworkPolicy manifest exists; staging is not deployable
- raised by: ship-devops-reviewer (finding 10)
- file:line: `k8s/staging/` (no NetworkPolicy file; directory contains only `api.yaml`, `kustomization.yaml`, `namespace.yaml`, `outbox-worker.yaml`, `worker-config.yaml`); `scripts/operations/staging-deploy-preflight.py:153-190,216-280` (`validate_network_policies` requires a default-deny policy); `docs/operations/production-runbook.md:56,89`; `docs/operations/KUBERNETES-STAGING-PLAN.md:1`; `.github/workflows/kubernetes-staging-manifest-validation.yml`
- severity: MAJOR (verified)
- status: BLOCKED (owner/infra) — follow-up `73c03fa` adds the default-deny
  `k8s/staging/network-policy.yaml` manifest and wires it into `kustomization.yaml`, and
  `staging-deploy-preflight.py` validates it while rejecting empty/wildcard/broad rules.
  Narrow CNI, DB destination/port, DNS and approved webhook egress exceptions and live-cluster
  policy validation remain owner-gated, so staging cannot deploy yet.
- confirmation: grep for `kind: NetworkPolicy` over `k8s/` returns no matches. `validate_network_policies` (preflight.py:153-190) requires a default-deny policy selecting all pods (`podSelector == {}`) with `policyTypes: [Ingress, Egress]` and no rules; `validate_documents` (line 259-261) fails with `Namespace/{NAMESPACE} is missing` if no Namespace. The deploy job refuses to apply if no NetworkPolicy exists. Corroborated by production-runbook.md:56 ("gap / owner — Intentionally absent until CNI, DB destination/port, DNS and approved webhook egress are known. The deploy preflight fails closed without it") and open gap #3 (line 89).
- reproduction condition: `kubectl kustomize k8s/staging` and grep for `kind: NetworkPolicy` returns nothing; `staging-deploy-preflight.py` on any rendered set without a default-deny policy exits 1 with "default-deny policy ... is required."
- fix: author a default-deny NetworkPolicy (and narrow exceptions for API→PostgreSQL, API→OIDC/JWKS, worker→webhook receiver, DNS) in `k8s/staging/`, add it to `kustomization.yaml`, and validate with `staging-deploy-preflight.py --network-policies-only` plus the CI live-policy check. Document CNI/DB destination/port/DNS decisions the policy depends on.

---

### [MINOR] OIDC `nbf` not declared as required; not-before enforcement relies on library default
- raised by: ship-security-reviewer (finding 6)
- file:line: `rust-api/src/auth.rs:405-412` (`verified_claims`: `validation.required_spec_claims = ["exp","iat","iss","sub"]`; no explicit `validation.validate_nbf`)
- severity: MINOR (verified)
- status: FIXED (static-only) — commit `be4dba5`. `verified_claims` now sets
  `validation.validate_nbf = true` (`rust-api/src/auth.rs:413-415`), making not-before enforcement
  declarative rather than relying on the library default. `nbf` remains optional in
  `required_spec_claims` by design because OIDC tokens may omit it. Not test-executed locally.
- confirmation: source matches. `required_spec_claims` (line 409) omits `nbf`; `validate_nbf` is never set to `true`. Not-before enforcement depends on the jsonwebtoken library default only.
- reproduction condition: an OIDC token issued without `nbf` (permitted by OIDC) or using `nbf` to delay validity (e.g. key rollover) is accepted with no activation-delay check; enforcement is implicit and could be silently dropped by a future library default change.
- fix: add `nbf` to `required_spec_claims` and set `validation.validate_nbf = true` explicitly so not-before validation is declarative and independent of library defaults.

### [MINOR] `ARIMA_DB_AI_URL` not wired; AI falls back to `arima_runtime` pool
- raised by: ship-devops-reviewer (finding 11)
- file:line: `.devcontainer/compose.yaml:17-45,64-92` (sets `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` but never `ARIMA_DB_AI_URL`); `k8s/staging/api.yaml:59-67` (no AI URL); `scripts/dev-env-setup.sh:67` (generated `.env` AI URL uses host `127.0.0.1`, not container `db:5432`)
- severity: MINOR (verified)
- status: FIXED (static-only) — commit `23c7ce4` (plus CI env in
  `.github/workflows/arima-core-qualification.yml:173-175`). `ARIMA_DB_AI_URL` is wired in Compose
  app-1/app-2 (`.devcontainer/compose.yaml:30,79`), generated `.devcontainer/.env`
  (`scripts/dev-env-setup.sh:130`, container URL `db:5432`; host bootstrap override to loopback at
  `:198`), and staging API secret reference (`k8s/staging/api.yaml:74-78`); documented in
  `docs/operations/environment-variables.md` and `KUBERNETES-STAGING-PLAN.md`. Not test-executed.
- confirmation: compose app-1/app-2 environment (lines 28-29, 75-76) set `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` but no `ARIMA_DB_AI_URL`; staging `api.yaml` env block (lines 63-67) has only `RUST_DATABASE_URL`. The dedicated `arima_ai` role is provisioned but its URL is never forwarded, so AI tool execution falls back to the main `arima_runtime` pool.
- reproduction condition: start the staging API or `bash scripts/arima-rust.sh up` without `ARIMA_DB_AI_URL`; `ARIMA_DB_AI_URL` is absent from the API process environment in both Compose and staging.
- fix: add `ARIMA_DB_AI_URL: "postgres://${ARIMA_DB_AI_USER}:${ARIMA_DB_AI_PASSWORD}@db:5432/${ARIMA_DB_NAME}"` to both Compose app services (and the generated `.env` using `db:5432`), add the `arima_ai` role/grants and `ARIMA_DB_AI_URL` to the staging `arima-api-secrets`/`api.yaml`, and document in plan §4.

### [MINOR] `dev-env-setup.sh` hardcodes Docker despite documented Podman auto-detection
- raised by: ship-devops-reviewer (finding 12)
- file:line: `scripts/dev-env-setup.sh:168-171` (hardcodes `docker`/`docker compose`; existing-volume guard at `:33` inspects only Docker volumes) vs `scripts/arima-rust.sh:38-71` (auto-detects docker then podman via `ARIMA_CONTAINER_RUNTIME`)
- severity: MINOR (verified)
- status: FIXED (static-only) — commit `23c7ce4`. `dev-env-setup.sh` now resolves
  `ARIMA_CONTAINER_RUNTIME` docker/podman (auto-detect + compose provider) and has a runtime-aware
  volume guard (`scripts/dev-env-setup.sh:14-68`); `--generate-env-only` works without a runtime.
  Not executed locally.
- confirmation: source matches. Line 168 `command -v docker >/dev/null || { echo "Docker Engine is required..."; exit 1; }`; line 169 `docker compose version`; line 170 `docker compose ... up -d db`. No Podman branch, no `ARIMA_CONTAINER_RUNTIME` support, contradicting `arima-rust.sh`'s multi-runtime auto-detection.
- reproduction condition: on a Podman-only host, `scripts/dev-env-setup.sh` fails at line 168 ("Docker Engine is required") even though `scripts/arima-rust.sh` would select Podman.
- fix: reuse the runtime resolution from `arima-rust.sh` (auto-detect docker then podman, honor `ARIMA_CONTAINER_RUNTIME=docker|podman`) for the volume guard and `compose` invocation in `dev-env-setup.sh`.

### [MINOR] `ARIMA_OIDC_CLIENT_ID` missing from staging ConfigMap and local Compose
- raised by: ship-devops-reviewer (finding 13)
- file:line: `k8s/staging/api.yaml:7-13` (ConfigMap sets ISSUER/JWKS/AUDIENCE/TENANT_CLAIM but not CLIENT_ID); `.devcontainer/compose.yaml:35-38` (no CLIENT_ID); `scripts/dev-env-setup.sh:68-76` (generator does not emit it)
- severity: MINOR (verified)
- status: FIXED (static-only) — commit `23c7ce4`. Public `ARIMA_OIDC_CLIENT_ID` (empty
  placeholder) added to the staging API ConfigMap (`k8s/staging/api.yaml:11-14`), both Compose app
  services (`.devcontainer/compose.yaml:39,88`), and generated `.env`
  (`scripts/dev-env-setup.sh:133`), with provider redirect-URI registration documented. Not
  test-executed.
- confirmation: staging ConfigMap (api.yaml lines 9-13) has `ARIMA_OIDC_AUDIENCE`, `ARIMA_OIDC_TENANT_CLAIM`, `ARIMA_OIDC_ISSUER`, `ARIMA_OIDC_JWKS_URL` but no `ARIMA_OIDC_CLIENT_ID`. Compose app-1/app-2 (lines 35-38, 82-85) likewise omit `ARIMA_OIDC_CLIENT_ID`. `GET /app/config.json` returns `client_id: null`; browser Authorization Code + PKCE sign-in buttons stay hidden.
- reproduction condition: inspect the staging API ConfigMap or a running local Compose app service; `ARIMA_OIDC_CLIENT_ID` is absent, so `/app/config.json` serves `client_id: null`.
- fix: add the public (non-secret) `ARIMA_OIDC_CLIENT_ID` to the staging API ConfigMap, local Compose app services, and the generated `.env` (empty entry); register the `{origin}/app/` redirect URI with the provider.

### [MINOR] Base k8s manifests use a mutable `:staging` tag with `IfNotPresent`
- raised by: ship-devops-reviewer (finding 14)
- file:line: `k8s/staging/api.yaml:53-54` (`image: ghcr.io/.../arima-rust-api:staging`, `imagePullPolicy: IfNotPresent`); `k8s/staging/outbox-worker.yaml:37-38` (same for worker)
- severity: MINOR (verified)
- status: FIXED (static-only) — commit `23c7ce4`. Both base Deployments use
  `imagePullPolicy: Always` for the mutable `:staging` template tag
  (`k8s/staging/api.yaml:59-60`, `k8s/staging/outbox-worker.yaml:39-40`), and comments/docs state
  base manifests are template-only and must be applied exclusively through kustomize/the gated
  digest-pinned deploy, never `kubectl apply -f`.
- confirmation: source matches. api.yaml:53-54 and outbox-worker.yaml:37-38 use mutable `:staging` tag with `imagePullPolicy: IfNotPresent`. The gated deploy path overrides via kustomization `images` digest pinning, but direct `kubectl apply -f` would use the mutable tag; with `IfNotPresent`, a cached stale image is served silently and an uncached pull resolves `:staging` non-deterministically.
- reproduction condition: `kubectl apply -f k8s/staging/api.yaml` (outside kustomize) uses `image: ...:staging` with `IfNotPresent`; an already-cached `:staging` image would not be refreshed on redeploy.
- fix: document that base manifests must only be applied through kustomize/the gated deploy (digest-pinned), and either drop `imagePullPolicy: IfNotPresent` for the mutable `staging` tag (use `Always`) or align base references to immutable digests.

### [MINOR] Deploy runbook preflight always fails; full preflight not run on the pinned render
- raised by: ship-devops-reviewer (finding 15)
- file:line: `docs/operations/KUBERNETES-STAGING-PLAN.md:170-182` (§10); `scripts/operations/staging-deploy-preflight.py:259-270` (requires `Namespace/arima-staging`); `.github/workflows/kubernetes-staging-manifest-validation.yml`
- severity: MINOR (verified)
- status: FIXED (static-only) — commit `23c7ce4`. The staging deploy workflow keeps
  `namespace.yaml` in the validation render, allows `Namespace` there, combines/flattens the
  pinned render with live NetworkPolicies, runs full `staging-deploy-preflight.py` on the combined
  manifest, and strips `namespace.yaml` only from a separate temporary apply set
  (`.github/workflows/kubernetes-staging-manifest-validation.yml:439-506`); plan §5/§10 and
  `docs/operations/KUBERNETES-STAGING-PLAN.md` updated accordingly. Regression test updated
  statically; not executed locally.
- confirmation: §10 (KUBERNETES-STAGING-PLAN.md:175) removes `namespace.yaml` from the temp `kustomization.yaml` (`sed -i '/^  - namespace\.yaml$/d'`), then runs `staging-deploy-preflight.py` on the rendered copy (line 180). `validate_documents` (preflight.py:259-261) unconditionally requires `Namespace/arima-staging` → always fails with `Namespace/arima-staging is missing`. CI runs preflight only in "template must fail" mode and `--network-policies-only` against live policies, but never full `validate_documents` on the pinned render actually applied.
- reproduction condition: follow the documented §10 commands exactly; preflight exits 1 with `Namespace/arima-staging is missing`.
- fix: keep `namespace.yaml` in the preflight input set and strip it only for the apply set (or add an apply-set mode), update §10 accordingly, and invoke full `staging-deploy-preflight.py` on the pinned rendered manifest inside the deploy job before `kubectl apply`.

---

## Dropped / deduped ledger
- Dropped (fabrication / not-a-violation / already-fixed): 0. All 15 panel findings were confirmed against actual source at HEAD 02ce193; none were already fixed and none are inferences from naming.
- Dropped (unverified — cannot state a concrete failure): 0. Every finding has a concrete reproduction condition stated from static source inspection.
- Deduped (merged into another finding): 0. Each finding is a distinct root cause; no two findings share the same root cause.
- `[verifier-discovered]` additions: 0. No new issue surfaced during verification; the panel did not miss a whole area in this pass.

## Verification limitation (stated explicitly)
No `cargo test`/`clippy`/build, live DB/PostgreSQL, pytest, docker/compose, or kubectl/cluster commands were executed in this sandbox (none available). Confirmation is by static file re-reading only, against the cited `file:line` locations, with concrete reproduction conditions stated. Findings are marked "verified" in the sense of "confirmed present in source at HEAD 02ce193 with a reproducible condition," not "executed via test run."

## Persistence
This report is the canonical, non-transient list of what phase 5 (Fix) must close. Written to `audits/verified.md`; per-finding disposition statuses were added on 2026-12-24 at local HEAD `23c7ce4` (not pushed). Verification of fixes is static source re-reading only; no test/CI/cluster execution was performed in this sandbox.
