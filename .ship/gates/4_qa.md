# Ship gate scorecard — phase 4 (qa)

score: 72
threshold: 70
verdict: PASS
reasons:
  - Functional/eval run with results: 6/15 — no test, build or lint execution (owner constraint: static inspection only); delivered evidence is three expert audits plus a verification pass that spot-verified contract facts (single Alembic head 0036, 166 openapi operations vs 166 `x-arima-status` markers), but there are no functional/eval results.
  - Acceptance criteria (`ACCEPTANCE.md`, incl. core promise) checked: 5/15 — no `ACCEPTANCE.md` exists (`acceptance: []` in the QA context pack) and the "grade ACCEPTANCE.md" required check is unmet; partial credit because the audits checked the product against its documented contracts/invariants (openapi contract, AGENTS.md non-negotiables, RLS/ACL contract, migration lineage).
  - UI browser journey: N/A (excluded from denominator) — backend/API + ops only, no UI surface in scope; graded out of 85.
  - Adversarial/innocent cases checked: 12/15 — the security audit statically exercises adversarial paths (OIDC algorithm/issuer/audience/JWKS pinning, tenant isolation, AI least-privilege boundary, SECURITY DEFINER tenant context, header injection, webhook auth) and records verified controls; no executed adversarial/innocent matrix.
  - Findings have a checkable location (file:line OR URL/page) + repro: 14/15 — every finding in `verified.md` is anchored to file:line at HEAD with a repro sequence or concrete consequence (e.g. the critical: `settlement.rs:207` + `0009`/`0035` migrations → 42703 → 503); a few ops findings state a consequence rather than an executable repro.
  - Criticals verified, not just claimed: 14/15 — the customer-receipt critical was re-derived against migrations and error handling rather than trusted, and the devops "critical" was deliberately downgraded to major with a written rationale; the one unverifiable RUSTSEC finding was dropped instead of counted.
  - No fabricated/padded findings: 10/10 — 0 fabricated, 1 unverified moved to the dropped ledger, duplicates across the three audits merged consistently (34 raw findings → 27 counted + 1 dropped).
Total: 61/85 = 72%.
blocking: none
