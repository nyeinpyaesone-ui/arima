score: 56
threshold: 70
verdict: FAIL
reasons:
  - Functional/eval run with results: 5/15 — Qualification scripts exist (test-idempotency-retention.sh, test-outbox-dead-letter-replay.sh, test-ai-read-role-boundary.sh) and CI runs tests, but no explicit functional test run results are presented in the QA artifacts. The code audit states "tests: pass" without evidence (no test output, no run logs, no eval metrics).
  - Acceptance criteria (ACCEPTANCE.md, incl. core promise) checked: 3/15 — ACCEPTANCE.md is listed in required_checks in the context pack, but no evidence it was graded against. The verified findings do not reference ACCEPTANCE.md criteria or validate the core promise.
  - (UI) browser journey walked desktop+mobile + 0 broken internal links + primary path green: 0/15 — The project serves a vanilla web UI at `/app/` (web/ directory), but no browser journey validation, link checking, or mobile/desktop testing is documented in any audit. This criterion is completely absent.
  - Adversarial/innocent cases checked: 8/15 — Some negative testing exists: AI read role boundary negative tests (cross-tenant, non-permitted columns, writes, SET ROLE escalation) via test-ai-read-role-boundary.sh and verify-runtime-security.sql. However, adversarial coverage is not comprehensive across finance, inventory, procurement, fulfillment, treasury, or MCP endpoints.
  - Findings have a checkable location (file:line OR URL/page) + repro: 15/15 — Excellent. Every finding in verified.md, security.md, code.md, and devops.md includes concrete file:line references and reproducible steps (commands, curl, psql, workflow triggers).
  - Criticals verified, not just claimed: 15/15 — Both critical findings have verified repro steps: (1) Branch protection disabled — "Push directly to main branch → bypasses all required checks" confirmed by AGENTS.md; (2) No default-deny NetworkPolicy — "python3 scripts/operations/staging-deploy-preflight.py rendered.yaml fails" with exact error message.
  - No fabricated/padded findings: 10/10 — Explicitly confirmed: "Fabricated (0): All findings located in cited files and reproducible." "Unverified (0): All findings have concrete repro steps." Deduped entries tracked (2 deduped).
blocking (if FAIL):
  - Present actual functional/eval test run results (test output, logs, metrics) — not just claims
  - Grade and document ACCEPTANCE.md criteria (core promise + all ACs) with pass/fail per criterion
  - Execute and document browser journey: desktop + mobile primary path, 0 broken internal links, primary path green
  - Expand adversarial cases to cover finance/inventory/procurement/fulfillment/treasury/MCP with negative permission, cross-tenant, duplicate/idempotency, concurrency, failure-recovery cases