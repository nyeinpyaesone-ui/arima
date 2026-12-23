# Handoff — Phase 6 Prod-prep (DRAFT artifacts — state real commit/deploy status below)

These files are drafts in arima's existing patterns. Review, adapt, commit,
run CI, deploy on your cadence. **Questions/uncertainties → flag back, don't guess.**

## Files in this handoff
| File | What it is | Destination in repo |
|---|---|---|
| `production_runbook.md` | Full ops checklist for production | `production_runbook.md` |
| `deliverables/_HANDOFF.md` | Phase 5 → 6 transition details | `deliverables/_HANDOFF.md` |

## Steps (aim for one CI run, one deploy)
1. Owner provides 11 infrastructure inputs for Phase 7 (see AGENTS.md)
2. Run full CI suite on `feat/supabase-db-tls-wiring` branch
3. If CI passes, trigger Phase 7 Provision (manual dispatch)
4. After staging deploy: verify `/health`, `/robots.txt`, `/sitemap.xml`, canonical redirects, one real flow

## Hard rules baked in (keep them)
- Rust 1.100.1, edition 2024, Axum/Tokio/SQLx
- PostgreSQL 17, NUMERIC for money, forced RLS, transaction-local tenant context
- Outbox at-least-once; receivers dedupe on Idempotency-Key / X-Arima-Event-Id
- AI boundary: one read-only tool (`procurement.search_suppliers`) via `arima_ai_read` role
- Modular monolith only (ADR-011): no new service, broker, frontend build, or 2nd migration system
- SHA-256 hex digests zero-padded 64-char lowercase

## ⛔ Needs OWNER sign-off before publish (flag if unset)
1. Claims allowed to appear publicly (specific metrics %?)
2. Pricing transparency
3. Analytics choice + domain verification
4. Compliance phrasing wherever consent/PII is mentioned

## Not in this batch (separate track)
- HR/payroll module
- E-commerce storefront
- Multi-region active-active
- Low-code UI builder
- Production k8s