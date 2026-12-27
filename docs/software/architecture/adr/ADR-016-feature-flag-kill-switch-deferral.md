# ADR-016: Feature flag / kill switch system deferred beyond v0.1.0

- Status: Accepted (deferral beyond v0.1.0)
- Date: 2026-12-27
- Related: ADR-008, ADR-011, ADR-014; `docs/software/operations/ERP-IMPLEMENTATION-ROADMAP.md` (Deferred beyond v0.1.0); `docs/software/operations/delivery-pipeline.md`

## Context

ARIMA v0.1.0 has no feature flag system, no kill switch, no auto-deploy, and no production rollout behind flags:

- Production runs the Python/FastAPI compatibility runtime on Railway; Rust cutover is not approved.
- Staging is not provisioned (ship pipeline phase 7, blocked on owner inputs: KUBE_CONFIG_STAGING, staging PostgreSQL, NetworkPolicy exceptions).
- CI publishes Docker Hub dev tags (`:<short-sha>`, `:latest`) on `main` pushes; release tags publish to GHCR only via `release.yml`. No deploy runs on merge.
- No flag service (LaunchDarkly, Unleash, or custom), no flag metrics, no alerting, no auto-remediation exists in the codebase.
- The roadmap's "Deferred beyond v0.1.0" section defers broad infrastructure and rollout capabilities until after v0.1.0 release gates, revisited only through a scoped requirement + ADR.

## Decision

1. Do not implement a feature flag / kill switch system for v0.1.0. Code deploys without runtime flag gating; rollback remains git revert + redeploy.
2. No flag service client, flag evaluation middleware, or kill switch endpoint is added to `rust-api/` or `app/`.
3. Any future feature flag capability must be proposed in a new ADR with an owner, rollout schedule, kill switch trigger, fail-closed behavior on flag service failure, and qualification plan. It must not bypass tenant scope, authorization, audit, or idempotency constraints.

## Consequences

- No new deployment unit, credential, or runtime dependency is introduced by this deferral.
- Rollback path is git revert + redeploy, tested via staging qualification once phase 7 is unblocked.
- When staging provisioning proceeds (phase 7), rollout validation is manual (`workflow_dispatch`, `deploy=true`, `confirm=arima-staging`) with digest-pinned images; no automated progressive rollout.
- Revisit deferred capabilities only through a scoped requirement and architecture decision after v0.1.0 release gates, per the roadmap.
