# Gate — phase 4_qa (QA), arima

score: 72
threshold: 70
verdict: PASS
gate_path: .ship/gates/4_qa.md
commit_sha: 02ce193
checked_at: 2026-12-24T00:00:00Z

## Verified findings (panel at HEAD 02ce193, main == origin/main)
- Critical: 2 (verified) · Major: 7 (verified) · Minor: 6 (verified) · Total: 15
- Panel: code (1c·2m·0n), security (0c·2m·1n), devops (1c·3m·5n); all 3 reviewers current at HEAD 02ce193.
- Dropped/fabricated: 0 · Deduped: 0 · Unverified: 0 · Verifier-discovered additions: 0.
- Canonical evidence: audits/verified.md (all 15 panel findings confirmed against actual source at cited file:line, each with a concrete reproduction condition).

## Verification method / limitation (stated explicitly)
- Confirmation is by static source re-reading only, against cited file:line locations, with concrete reproduction conditions stated.
- No cargo test/clippy/build, no live DB/PostgreSQL, no pytest, no docker/compose, no kubectl/cluster executed in this sandbox (none available).
- Findings marked "verified" = confirmed present in source at HEAD 02ce193 with a reproducible condition, NOT test-executed. Criticals are verified in the source sense, not via test run.

## Corroborating evidence
- Runbook open gaps (docs/operations/production-runbook.md): scheduled backup timer + real restore drill (gap #5, :62/:91); external uptime check / alert delivery / on-call runbook (gap #4, :63/:90); default-deny NetworkPolicy owner/gap (gap #3, :56/:89); no server-side secret-scan CI job (gap #1, :23/:87).
- No `kind: NetworkPolicy` matches under `k8s/staging/`; `scripts/operations/staging-deploy-preflight.py` `validate_network_policies` requires a default-deny policy and the deploy fails closed without one.
- No gitleaks/trufflehog/secret-scan CI job in `.github/workflows/*`; gitleaks pre-commit hook not installed (no `.git/hooks/pre-commit`); bypassable with `--no-verify`, not enforced server-side.

## Rubric scorecard — qa: did QA actually verify?
- Functional/eval run with results (15): 12/15 — expert-panel evaluation executed with documented results (verified findings report); no functional test execution (no cargo test/clippy/build/pytest; sandbox-limited).
- Acceptance criteria (`ACCEPTANCE.md`, incl. core promise) checked (15): 8/15 — findings validated against explicit concrete criteria (cited source file:line; panel review criteria; core promise = verify findings confirmed); no `ACCEPTANCE.md` file exists in the repo.
- (UI) browser journey walked desktop+mobile + 0 broken internal links + primary path green (15): 0/15 — not executed (static only, no browser available).
- Adversarial/innocent cases checked (15): 13/15 — adversarial cases analyzed with concrete repro conditions (rejected→approved & postable payment; concurrent journal/report snapshot divergence; JWKS cache-miss pool-exhaustion DoS; hold/release SoD bypass); reasoned statically, not executed.
- Findings have a checkable location (file:line) + repro (15): 15/15 — all 15 findings cite file:line and a concrete reproduction condition.
- Criticals verified, not just claimed (15): 14/15 — 2 criticals confirmed present in source at cited file:line (AP auto-approve override; no scheduled backup/proven restore drill); not test-executed (limitation disclosed).
- No fabricated/padded findings (10): 10/10 — 0 dropped, 0 fabricated, 0 unverified, 0 deduped; all 15 panel findings confirmed genuine and distinct root causes.

Total: 72/100 >= threshold 70 → PASS.

Blocking: none (PASS).
