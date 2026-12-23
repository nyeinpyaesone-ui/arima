# Ship gate scorecard — phase 4 (qa)

**2026-12-23 re-run.** Overwrites the 2026-12-22 gate (80/100 PASS). Artifacts judged:
`audits/code.md`, `audits/security.md`, `audits/devops.md`, and the authoritative
`audits/verified.md` (verifier output, HEAD `0cc77c8` on `fix/devops-audit-remediation`).
Judge spot-checked cited locations at HEAD independently (main.rs:300-311,
staging-deploy-preflight.py:175-189, 0036:52-75/78-99, pre-deployment-runbook.md:20-21,
AGENTS.md:33, kubernetes-staging-manifest-validation.yml:345-357, test_finance.py:377,
compose.yaml AI-credential mappings, git reflog fix chain, origin/main ref).

score: 82
threshold: 70
verdict: PASS
reasons:
  - Functional/eval run with results: 10/15 — real green CI run 51255200258 (devcontainer-qa @ `6e3629e`: Rust+PostgreSQL qualification 7m0s, compile/release build 1m1s) cited with run id/durations, plus local `cargo fmt --check`/`clippy -D warnings` exit 0 recorded. BUT no CI run exists at the verified head `0cc77c8`: all five fix commits — including the two MAJOR-remediation commits and their new preflight regression tests (tests/test_staging_deploy_preflight.py:239-301) — have zero observed execution; the 5 FIXED verdicts rest on read-only source re-verification. Gap honestly recorded (open verification item 2) with pre-gate dispatch recommended, but not executed.
  - Acceptance criteria checked (`ACCEPTANCE.md`, incl. core promise): 8/15 — `ACCEPTANCE.md` does not exist in the repo (legacy migration; pack `acceptance: []` empty though `required_checks` lists "grade ACCEPTANCE.md"); no audit explicitly grades against named criteria. Substance strongly verified against de-facto hard rules: security panel's control sweep (tenant isolation/RLS fail-closed, authN/AuthZ + SoD, idempotency, immutability, NUMERIC money, secrets), CODE-MIN-2 cites CODING-STANDARDS.md's downgrade-rationale rule and finds it unmet, devops verified deploy-gate/rollback/lineage. Partial credit for substance, none for the missing record.
  - UI browser journey: N/A (excluded from denominator, consistent with the 2026-12-22 gate) — changeset touches no `web/` files; no live URL (staging not deployed; code.md: "No live URL … judged from source"); repo rule forbids local Docker execution. Web-preview surface has test coverage (main.rs:496-498 no-token-storage test) that ran green in CI. Note: the re-run's inapplicability justification is terse — future panels should record the N/A decision explicitly as the prior gate did.
  - Adversarial/innocent cases checked: 13/15 — deep adversarial reasoning: prompt-injection boundary traces, model-injected `tenant_id` refusal (tested ai_tools.rs:265-276), dollar-quote grammar trace with a concrete malicious role name, fail-closed auth smokes, two-tenant cross-tenant seeding; the verifier attacked the just-landed DEV-MAJ-2 fix and discovered VDF-1 (empty-rule/empty-selector allow-all passes the CIDR-only check — confirmed real at staging-deploy-preflight.py:175-189). Innocent side: 28-module extraction behavior-preservation via normalized diff; honest note that test_finance.py:482-511 passes even if the trigger never fires. Deduction: adversarial matrix is analytic not executed (one executed REVOKE-EXECUTE experiment "started and lost", inconclusive), and trigger-firing coverage stays partial (canary not in `--require`; no runtime-role guard tests for ai_agent_runs/journal_lines) — a financial-immutability control left partially covered, though routed to the roadmap.
  - Findings have checkable location + repro: 14/15 — every finding carries file:line; judge independently spot-checked ~8 references at HEAD: main.rs:300-311 exact, preflight :175-189 exact (logic gap real), 0036 :52-75/:78-99 byte-identical confirmed, runbook :20-21, AGENTS.md:33, workflow :345-357, test_finance.py:377 canary all exact; one trivial drift (compose.yaml AI credentials cited :76-77/:157-158, actually :75-76/:155-156 — substance correct). Repros concrete and traceable (CODE-MAJ-1 POST path → else-branch; VDF-1 policy shape → exit 0; DEV-MAJ-1 paths A/B) but analytic not executed — the honest ceiling given the CI-only rule and no deployment.
  - Criticals verified, not just claimed: 15/15 — zero criticals claimed and zero found, and the absence is verified rather than assumed: verifier re-verified every raw finding at HEAD line-by-line; resolved the security-vs-code contradiction on CODE-MIN-2 with diff-anchored reasoning; calibrated CODE-MAJ-1 severity explicitly (MAJOR not critical — fallback tenant-scoped + RLS); devops reasoned blast radius in the other direction; and the verifier discovered VDF-1 while verifying a fix — proof the process escalates when warranted. Both panel MAJORs verified (one CONFIRMED at HEAD, one FIXED with residual discovered).
  - No fabricated/padded findings: 10/10 — 11 raw → 6 unique with explicit dedupe mapping (CODE-MIN-1==SEC-MIN-2 merged with reasoning; DEV-MAJ-1 vs CODE-MAJ-1 considered and deliberately not merged; DEV-MIN-3 overlap checked); dropped ledger empty (0 fabricated, 0 downgraded); the contradictory 0036-downgrade verdicts documented and resolved, not hidden; anti-padding discipline: verifier corrected an overstated claim inside a raw finding (environment-variables.md:34 honestly documents the fallback — core defect unaffected) and kept 2 open verification items as gaps, not findings; VDF-1's addition is fully evidenced and judge-confirmed real.
Total: 70/85 = 82% (UI browser journey N/A, excluded from denominator).

## Strongest evidence

- **Verifier-discovered VDF-1**: the verifier attacked the just-landed MAJOR fix and found a
  residual bypass (empty-rule allow-all egress passes the CIDR-only content check), with a
  concrete repro and file:line — confirmed real in source by the judge. The single strongest
  signal that verification was adversarial, not confirmatory.
- **Fix re-verification**: all 5 FIXED verdicts carry commit + file:line evidence; judge
  confirmed the runbook head (0036), the live-policy validation step (workflow :345-357),
  compose credential forwarding, the AGENTS.md reword, the full fix chain in the git reflog
  (`0cbbbbb`→`6eea775`→`cd05c06`→`9fe4093`→`0cc77c8`), and that `origin/main` is still
  `6e3629e` (fixes unpushed, exactly as stated).
- **Dedupe/conflict/correction discipline** with an empty dropped ledger; unverifiable items
  kept out of the findings list rather than padded in.
- **Triage routing confirmed on disk**: 2 majors routed to Fix (phase 5), 4 minors +
  verification gaps recorded in `docs/operations/ERP-IMPLEMENTATION-ROADMAP.md` §"QA follow-ups
  — phase-4 panel re-run (2026-12-23)" (lines 113-129), with P6 deltas carried accurately.

## Biggest gaps

1. **No functional/CI execution at the verified head `0cc77c8`** — the artifact's own top
   pre-gate recommendation, not executed. The remediation commits and their new regression
   tests have zero observed runs. This is the dominant deduction; first thing the Fix phase
   should close (dispatch `arima-core-qualification.yml` + the staging-manifest validate job
   at HEAD; both runner-side, no cluster needed for validate).
2. **`ACCEPTANCE.md` still absent and no explicit acceptance-criteria grading record** — the
   pack's required check "grade ACCEPTANCE.md" is unaddressed; substance is verified against
   de-facto rules but never mapped or named.
3. **Trigger-firing adversarial coverage partial for a core financial-immutability promise** —
   canary test not in the `--require` list; `ai_agent_runs`/`journal_lines` guards have no
   runtime-role enforcement test. Recorded and routed, but unresolved at gate time.
4. (Minor) UI N/A decision not explicitly recorded in the re-run artifact; two compose.yaml
   citations drift 1-2 lines from actual (substance correct).

blocking: none
