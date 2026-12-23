# DevOps audit — arima

**Re-run: 2026-12-23** (supersedes the 2026-12-22 audit at `fix/issue-112-ai-db-least-privilege`).
Scope: ship run `2bd72b84433c` phase-4 QA panel — the scope-pack `changed_files` list plus the
orchestrator-designated focus areas (staging deploy workflow + `k8s/staging/`, hadolint/rust-clippy
templates, qualification workflow + OpenAPI coverage, pre-commit/gitleaks vs P6 findings,
local bootstrap scripts/SQL, deploy repeatability). HEAD `main` @ `6e3629e` + dirty worktree.
Method: read-only inspection (`read`/`glob`/`grep`; no shell available in this session, so no
`git diff`/CI-run verification — statements about CI outcomes are repo-evidence based).

## Summary: 0 critical · 2 major · 3 minor

---

### [MAJOR] AI-role credentials never reach the DB bootstrap: documented local flow silently creates `arima_ai` with an empty password; host bootstrap path fails hard
- Area: local bootstrap / environment hygiene (focus 5)
- Gap: The issue-112 AI least-privilege feature wires `arima_ai` credentials through
  `scripts/dev-env-setup.sh` → `scripts/db/bootstrap-roles.sql`, but `.devcontainer/compose.yaml`
  never forwards `ARIMA_DB_AI_USER`/`ARIMA_DB_AI_PASSWORD` to any container
  (`compose.yaml:17-44` app-1/app-2 env, `:144-152` db env — every other role credential is
  forwarded, the AI pair is not). `run_admin_sql` (`dev-env-setup.sh:175-191`) therefore resolves
  the AI pair from container env that does not exist, and `\getenv ai_user/ai_password`
  (`bootstrap-roles.sql:7-8`) cannot find them either.
- Repro (path A — documented flow, silently wrong state): `bash scripts/arima-rust.sh setup`
  (`arima-rust.sh:49-52` → `dev-env-setup.sh --in-container` in app-1; also the Dev Container
  post-create per `DEVELOPER-GUIDE.md:18-22`). `: "${ARIMA_DB_AI_PASSWORD:=}"`
  (`dev-env-setup.sh:115`) stays empty → `bootstrap-roles.sql:46-56` runs
  `CREATE ROLE arima_ai ... PASSWORD ''` — valid SQL — so the role exists with an **empty password**
  while the generated `.devcontainer/.env` carries an unrelated random `ARIMA_DB_AI_PASSWORD` /
  `ARIMA_DB_AI_URL` (`dev-env-setup.sh:65-67`) that will never authenticate against it. CI cannot
  see this: it runs only the in-container path, empty passwords are valid SQL, and
  `verify-runtime-security.sql` checks role attributes/grants, never password strength.
- Repro (path B — hard failure): `bash scripts/dev-env-setup.sh` (no flag) on a host with the Docker
  daemon up — the literal command in `environment-variables.md:20` ("Run ./scripts/dev-env-setup.sh").
  The host `run_admin_sql` executes inside the **db** container where `$ARIMA_DB_AI_USER` is unset
  (compose does not pass it) → `--set ai_user=` is empty → `format('%I', '')` yields `""` →
  `CREATE ROLE ""` → `ERROR: zero-length delimited identifier` → `ON_ERROR_STOP=1` aborts bootstrap
  after `.env` was already created. Deterministic for fresh and legacy envs alike.
- Consequence: the changeset's own stated purpose (least-privilege `arima_ai` with generated
  credentials, `environment-variables.md:34`) is unreachable through every documented local path;
  a LOGIN role with an empty password is left in the local DB — a hygiene regression in a
  security-focused change — and one documented entry point dies mid-bootstrap. Staging/prod are
  unaffected (roles are provisioned out-of-band per `KUBERNETES-STAGING-PLAN.md` §3; migration
  `0036` is conditional on role existence, `0036_ai_least_privilege.py:33-49`); the Rust AI path
  currently falls back to the main pool (`environment-variables.md:34`), which masks the mismatch.
- Fix: mirror the `ARIMA_DB_OUTBOX_PASSWORD` pattern — add `ARIMA_DB_AI_USER: ${ARIMA_DB_AI_USER:-arima_ai}`
  and `ARIMA_DB_AI_PASSWORD: ${ARIMA_DB_AI_PASSWORD:-}` to the `db` and `app` service `environment`
  in `.devcontainer/compose.yaml`; then make the AI block fail closed (or explicitly skip with a
  warning) when `ai_password` is empty, in `dev-env-setup.sh` or `bootstrap-roles.sql`, so an empty
  password can never silently become the role's password. Add one CI assertion that the in-container
  bootstrap role password matches `.devcontainer/.env` (or at least is non-empty).

### [MAJOR] Staging deploy gate checks NetworkPolicy *existence*, not default-deny; the preflight validator that enforces default-deny + broad-CIDR rejection never runs on the CI deploy path
- Area: deploy / security (focus 1, focus 6)
- Gap: `kubernetes-staging-manifest-validation.yml:340-343` gates deployment on
  `kubectl get networkpolicy -n arima-staging | grep -q .` — *any* policy satisfies it, while the
  error message promises "default-deny isolation". The real validator
  (`scripts/operations/staging-deploy-preflight.py:216-243`: default-deny shape,
  `BROAD_CIDRS` rejection, narrow exceptions) runs only in the validate job against the
  checked-in template — where it is *required to fail* (`:140-144`) — and its regression tests.
  The deploy job never invokes it against the pinned render (which also excludes `namespace.yaml`
  by design, `:357`, so the full preflight cannot run as-is).
- Repro/condition: today the gate fails closed because no policy exists (P6-3, still accurate).
  The gap materializes the moment the owner supplies the approved policy: any policy — e.g. a
  debugging allow-all egress rule — passes the existence check and the workflow deploys with no
  effective egress restriction. The manual path in `KUBERNETES-STAGING-PLAN.md` §6.6/§10 runs the
  preflight (validating policy content) before apply; the *preferred* CI path (§10: "Preferred: run
  the gated workflow") has the weaker gate — an inversion.
- Consequence: staging API/worker pods could reach arbitrary destinations (DB exfiltration, webhook
  spoofing, IMDS on a cloud cluster) — precisely the posture the preflight was written to prevent.
  Contained blast radius (staging-only, ClusterIP, no Ingress, dedicated staging DB), so not
  critical, but the documented default-deny invariant is not enforced where deployment actually
  happens.
- Fix: in the deploy job, after the cluster-identity checks, export the live policy
  (`kubectl get networkpolicy -n arima-staging -o yaml`) and run `staging-deploy-preflight.py` over
  the pinned render + `k8s/staging/namespace.yaml` (validation-only; the deploy still must not apply
  it) + the exported policy — or apply the script's default-deny/broad-CIDR rules to the exported
  policy directly. Either way the content check must run on the path that deploys.

### [MINOR] k8s API ConfigMap omits `ARIMA_BUILD_REVISION` that the staging plan requires and the app consumes; the CI deploy path has no injection mechanism
- Area: deploy / observability
- Gap: `KUBERNETES-STAGING-PLAN.md:84` requires "Set `ARIMA_BUILD_REVISION` to the immutable
  commit/digest identity for staging"; `k8s/staging/api.yaml:6-13` (arima-api-config) does not
  contain it; `rust-api/src/logging.rs:12-25` consumes it and reports `"unknown"` otherwise. The
  deploy job applies the checked-in template verbatim (digest pins only, `:345-388`), so the only
  way to set it today is committing a per-release value into the repo — circular.
- Consequence: staging `/health`, `/metrics` and startup logs report build revision "unknown";
  operators cannot correlate the running build with a release from inside the cluster and must rely
  on the GH Actions step summary (`:566-582`).
- Fix: inject `ARIMA_BUILD_REVISION` (e.g. `${GITHUB_SHA}` or the resolved digest pair) into the
  temporary ConfigMap copy the deploy job already builds, or add a kustomize override; document the
  choice in plan §4.

### [MINOR] AGENTS.md claims staging deploy can come "from the release pipeline" via `workflow_call`, but no workflow calls the staging workflow; release.yml never deploys staging
- Area: deploy / documentation accuracy
- Gap: AGENTS.md (k8s staging bullet, unchanged by the 2026-12-23 stability edits) says the actual
  deploy is "workflow_dispatch … or `workflow_call` from the release pipeline with image digests".
  `release.yml` calls only `arima-core-qualification.yml` (`:90`) and
  `reusable-container-publish.yml` (`:264`); a repo-wide grep finds zero callers of
  `kubernetes-staging-manifest-validation.yml`. The `workflow_call` contract
  (`:35-60`, `auto-deploy`/`api-digest`/`worker-digest`) is dead code until a caller is wired —
  including the "called workflows inherit the caller's event" comment at `:185-187`, which only
  matters if a caller exists. (`KUBERNETES-STAGING-PLAN.md` §5.4 phrases it accurately as "a
  workflow_call caller on main *may*" pass digests — the plan is fine; AGENTS.md overstates.)
- Consequence: an operator reading AGENTS.md expects release-driven (or automatic) staging deploy;
  every staging deploy is in fact a manual dispatch. Confusion risk at the worst time (a release
  night), plus an untested code path that has never been exercised by any caller.
- Fix: either wire a `main`-ref caller (e.g. an explicit deploy workflow invoked by release.yml with
  the publisher digests) or reword AGENTS.md to state the dispatch path is the only live one and the
  `workflow_call` contract is unwired.

### [MINOR] pre-deployment-runbook.md is stale again: head listed as `0035`, lineage table ends at `0035`, but this changeset introduces `0036` (P6-7 regression)
- Area: deploy / documentation
- Gap: `docs/operations/pre-deployment-runbook.md:20-21` says the head is "currently
  `0035_ap_payment_controls`" and the §2 lineage table (`:58-78`) covers 0027–0035 only — while the
  same changeset adds `migrations/versions/0036_ai_least_privilege.py` and
  `tests/test_migration_lineage.py:51` asserts the single head is `0036_ai_least_privilege`. P6-7
  ("pre-deployment-runbook.md was stale at 0031") was fixed in phase 6 to 0035; it has regressed.
- Consequence: an operator following §1/§2 records the wrong Alembic head when merging this change
  and sees no 0036 row in the rollout table (the migration is role-conditional and safe, but the
  operator checklist omits it entirely).
- Fix: update the head reference to `0036_ai_least_privilege`, add the lineage row (effect:
  conditional revoke/grant for `arima_ai`; runtime compatibility: safe when the role is absent),
  extend the reversibility note.

---

## P6 open-findings status delta (vs `.ship/handoffs/6-prod_prep.yml`; not re-reported as new)

- **P6-1 (no CI secret scan / pre-commit backstop): still open, partially improved.** Grep for
  `gitleaks|secret-scan|trufflehog` across `.github/workflows/` → zero matches on main: the
  server-side gap is unchanged. Improved: `.pre-commit-config.yaml` (gitleaks v8.30.1) now exists
  and AGENTS.md describes it accurately (fixes prior audit's minor #2); however the hook is still
  not installed (`.git/hooks/pre-commit` absent) and `production-runbook.md:23` still claims
  "(no `.pre-commit-config.yaml`)" — stale within this very changeset. The gitleaks CI work exists
  only on the unmerged `feat/supabase-db-tls-wiring` branch (reflog `d9cc748`, `87bbab7`–`784b679`).
- **P6-2 (HSTS / proxy headers): still accurate, correctly deferred.** No ingress/TLS termination
  point exists (ClusterIP-only by design); nothing regressed.
- **P6-3 (staging cannot deploy — no default-deny NetworkPolicy): still accurate.** `k8s/staging/`
  still contains no NetworkPolicy (`tests/test_staging_deploy_preflight.py:217-227` asserts this);
  the deploy gate still fails closed without one. New, distinct: the existence-only gate weakness is
  reported above as a MAJOR finding (it becomes live the moment a policy is supplied).
- **P6-4 (no external uptime check / alert channel): still accurate.** No monitoring/alerting config
  in-repo; plan §3 lists observability as a staging prerequisite.
- **P6-5 (backup strategy specified, unimplemented): still accurate.** CI recovery smoke remains
  fixture-level (`postgres-recovery-smoke.sh`); timer + restore drill remain phase-7 items.
- **P6-6 (exact-head qualification at current HEAD): unchanged/unverifiable from repo.** HEAD
  `6e3629e` + dirty worktree; no CI-run evidence in-repo; release.yml re-qualifies tagged heads.
- **P6-7 (pre-deployment-runbook stale): regressed.** Fixed to 0035 in phase 6; stale at 0035 again
  with 0036 in this changeset — see MINOR finding above.
- **P6-8 (GH013 v0.1.0 tag block): unchanged** per AGENTS.md. Added consequence worth recording: it
  blocks the first tag-driven image publish, so the manual staging deploy path
  (`image-tag=<published tag>`) cannot be exercised until a new tag (e.g. v0.2.0) publishes images.
- Prior audit minors: #1 dead `ARIMA_DB_AI_PASSWORD` env var — **resolved** (removed in `f8ae7cb`;
  workflow now sets only `ARIMA_DB_AI_USER: arima_ai`, `arima-core-qualification.yml:174`). #2
  AGENTS.md pre-commit misstatement — **resolved** (but see P6-1 for the runbook's stale copy).
  #3 no server-side secret scan — open (= P6-1, not re-reported).

## Verified clean (no findings)

- **Deploy gate fail-closed (focus 1):** exact `confirm=arima-staging` (`:226-229`); main-only for
  both dispatch and call (`:78-88`, `:188-193`) — a deploy request off-main fails the run rather
  than being skipped; `image-tag` must be immutable semver (`:234-237`); `KUBE_CONFIG_STAGING` +
  `STAGING_KUBE_CONTEXT` required, prod-looking context refused twice (`:246-249`, `:322-325`);
  identity least-privilege via `kubectl auth can-i` (no cluster-wide secret reads, no namespace/
  clusterrolebind creation, `:326-339`); digests resolved from the registry, regex-validated
  (`:261-282`), re-scanned with pinned Trivy at CRITICAL/fixable before apply
  (`:297-303`, `scan-container-images.sh` refuses severity override); pinned in a temporary copy
  with zero-digest rejection and namespaced-kind allowlist (`:358-418`); server-side dry-run
  (`:420-424`); concurrency serialized (`deploy-arima-staging`, no cancel).
- **Rollback (focus 6):** pre-deploy revisions recorded with ambiguous-revision refusal
  (`:426-448`); `rollout undo --to-revision` on failure/cancellation with post-rollback liveness
  smoke (`:489-554`); first-deploy failure removes the new Deployments; skipped-apply guard prevents
  spurious rollbacks. Residual risk (accepted, plan §8 scopes rollback to Deployments): ConfigMap
  changes are not rolled back — a failed deploy that also changed config leaves old Deployment +
  new ConfigMap; the post-rollback liveness check fails the job loudly rather than silently.
- **Manifest hygiene (focus 6):** no secrets in manifests (secretKeyRef only; ConfigMaps non-secret);
  worker-config bounds match plan §4 (poll 1000ms, batch 20, lease 60s > 10s HTTP timeout, attempts
  10, in-flight 8, health port 10001); probes/limits/PDB/PSA-restricted/automount-false all present
  and preflight-enforced; `/metrics` unexposed by construction (Ingress/LoadBalancer/hostNetwork/
  privileged rejected at `:169-172` and preflight). Smoke test verifies fail-closed anonymous
  `/api/v1/me` 401 (`:486-487`). Observation (not a finding): the smoke passes with the placeholder
  `staging-identity.example.invalid` OIDC URLs (`api.yaml:12-13`) — real issuer wiring is only
  proven by the plan §6.8 gates once the owner commits staging OIDC values.
- **Template workflows non-gating (focus 2):** `hadolint.yml` — `no-fail: true`, `ubuntu-latest`,
  SARIF upload only, scans `./Dockerfile` only; `rust-clippy.yml` — `continue-on-error: true`,
  `ubuntu-latest`, `cargo clippy` at repo root where no `Cargo.toml` exists (glob-confirmed) so it
  lints nothing. Both documented as "GitHub template SARIF workflows, not gates" in AGENTS.md Known
  traps — documented, not silently trusted. Observation: `rust-clippy.yml:42` `cargo install
  clippy-sarif sarif-fmt` is version-unpinned; impact limited to the non-gating workflow's own
  runner/SARIF output.
- **Qualification integrity (focus 3):** required jobs intact (`rust-compile`,
  `rust-core-qualification`, `trusted-gate`); `ubuntu-24.04` pinned; `ARIMA_REQUIRE_OUTBOX_TEST=1`
  (`:176`) and `ARIMA_REQUIRE_DB_TESTS=1` (`:522`); pytest `--forbid-skipped` with an explicit
  required-test list (`:526-540`); Alembic head resolved dynamically with single-head assertion and
  per-migration downgrade/upgrade loop (`:291-401`); OpenAPI coverage strengthened — bidirectional
  (implemented ops need routes; contract-only ops must not have routes; status enum enforced) with
  parser self-tests (`check-openapi-coverage.sh:99-135,185-196`); recovery smoke + Trivy CRITICAL
  gate wired. No weakened gate observed.
- **Migration 0036 + lineage:** role creation delegated to bootstrap with conditional grants
  (`0036_ai_least_privilege.py:52-75`), identifier quoted / literal escaped (`:17-30,44`), downgrade
  preserves least-privilege state with documented rationale (`:78-99`); lineage test pins single
  head `0036` with parent `0035` (`test_migration_lineage.py:51,61`). GUCs
  (`arima.runtime_user`/`arima.ai_user`) set via `set_config` before use
  (`verify-runtime-security.sql:398-399`); CI supplies `ARIMA_DB_AI_USER` (`:174`);
  `verify-runtime-security.sql` fails closed on absent AI role and on any non-suppliers table
  privilege (`:858-935`).
- **security-scans.yml** (cross-check for runbook :26): pinned cargo-audit v0.23.0 + Trivy v0.77.0
  with SHA256 verification, HIGH/CRITICAL `--exit-code 1` + exceptions file — runbook claim
  accurate.

## Counts
- Critical: 0
- Major: 2
- Minor: 3