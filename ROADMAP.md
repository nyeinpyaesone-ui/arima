# arima Roadmap

## Done — v0.1
- ✅ Modular monolith: Rust API (Axum/Tokio/SQLx) + Python/FastAPI parity
- ✅ PostgreSQL 17 with Alembic migrations, forced RLS, NUMERIC for money
- ✅ Outbox pattern with bounded dead-letter replay (migration 0038)
- ✅ Idempotency key retention + pruning (migration 0037)
- ✅ AI tool boundary: least-privilege `arima_ai_read` role, column-limited SELECT on suppliers (migrations 0036, 0039)
- ✅ Finance aging reports with REPEATABLE READ + pagination
- ✅ Phase 6 prod-prep: runbook, CI, backup plan (handoff complete)

## Calibration / test matrix
- Matrix: 0/0 cases pass — no eval datasets yet
- Eval datasets: N/A
- Adversarial anchors: N/A

## Next (prioritized)
- [ ] **P0: #53** infra(ci): restore Actions job admission & enforce main release gates (admin only)
- [ ] **P1: #111** feat(observability): populate trace_id + structured logs
- [ ] **P2: #54** test: qualify inventory/procurement/fulfillment lifecycles (disposable PG, NOBYPASSRLS)
- [ ] **P2: #55** test: qualify treasury/settlement invariants (policy decision on unmatched bank items)
- [ ] **P3** Complete Phase 7 Provision: obtain 11 owner infrastructure inputs
- [ ] **P3** Phase 8 Deploy: staging smoke test, artifact promotion
- [ ] **P4** Phase 9 Monitor: uptime, alerting, error review, backup verification

## Deferred (with reason)
- HR/payroll module — partner with specialized providers
- E-commerce storefront — integrate via API
- Multi-region active-active — single-region PG with read replicas
- Low-code UI builder — vanilla HTML/CSS/JS embedded in Rust binary
- Production k8s — ADR-011: staging only

## Known limitations (documented, accepted)
- AI tools read-only (supplier search only) — mutating tools would require new ADR
- No built-in billing — external OIDC only
- Staging-only k8s path — no prod k8s in repo per ADR-011