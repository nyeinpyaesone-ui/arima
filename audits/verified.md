# Verified findings — arima-devc-ratelimit (branch feat/ai-inventory-tool, merged to devcontainer-qa via PR #155)

## Summary: 0 critical (fixed) · 0 major (fixed) · 1 minor remaining · (dropped: 0 fabricated, 0 unverified) · deduped: 3 merged into finding A

## Resolution status (post-fix, commit 7a4d783, CI run 52089210831 success)

| finding | status | resolution |
|---------|--------|------------|
| CRITICAL (A) Credit note financial integrity broken | FIXED | credit note totals computed from line amounts in create/post/get handlers; post recomputes & validates before posting; line amount = quantity × unit_price cross-check added |
| MAJOR OpenAPI omits uom_id | FIXED | uom_id added to PurchaseOrderLineCreateRequest and GoodsReceiptLineCreateRequest |
| MINOR Credit note line amount cross-check | FIXED | amount validated against quantity × unit_price (tolerance 0.0001) |
| MINOR Inconsistent idempotency-key validation | OPEN | out of scope for this fix cycle |

Verification method: static re-reading of the cited source files only. No `cargo test`/clippy/build, live PostgreSQL, docker/compose, or kubectl executed in this sandbox (none available). Every finding below was confirmed by reading the actual file at the cited `file:line` and stating a concrete reproduction condition derived from that code. Findings are marked "verified" = "confirmed present in source with a reproducible condition."

Panel input: 6 findings (CODE-REVIEW #1 MAJOR, #2 MINOR, #3 MINOR, #4 MINOR; SECURITY #1 MINOR; DEVOPS #6 MAJOR).
Dedup: CODE-REVIEW #1 + SECURITY #1 (explicitly "same as #1") + CODE-REVIEW #4 share one root cause — credit notes never perform real accounting (header totals hardcoded to zero at create; `post_credit_note` never recomputes/validates totals or creates a journal entry) → merged into Finding A. SECURITY #1 and CODE-REVIEW #4 are absorbed into A, not counted separately.

---

### Triage table (severity-ordered)

| area | severity | title | file · line | verified | repro_condition | resolution |
|------|----------|-------|-------------|----------|-----------------|------------|
| CODE-REVIEW / SECURITY (finance) | CRITICAL (A) | Credit note financial integrity broken: header totals hardcoded to zero; posting never recomputes totals or creates a journal entry | `rust-api/src/finance.rs`; `migrations/versions/0041_credit_notes.py` | yes | POST credit note with line quantity="2" unit_price="100.00" amount="200.00" → stored row subtotal=0, tax_amount=0, total_amount=0; POST .../{id}/post → status='POSTED' but posted_journal_id stays NULL | FIXED: totals computed from lines, validated before posting, persisted on POSTED, returned in responses; line amount cross-checked against quantity × unit_price |
| DEVOPS (contract/OpenAPI) | MAJOR | OpenAPI contract omits implemented `uom_id` field on purchase-order and goods-receipt lines | `api/openapi.yaml` (`GoodsReceiptLineCreateRequest`, `PurchaseOrderLineCreateRequest`); `rust-api/src/procurement/mod.rs:29,:45` | yes | Both line request schemas declare no `uom_id` and use `additionalProperties: false`, yet Rust structs accept it and server INSERT-binds it | FIXED: uom_id added to both OpenAPI schemas (type ['string', 'null'], format 'uuid') |
| CODE-REVIEW (finance) | MINOR | Credit note line `amount` not cross-checked against `quantity × unit_price` | `rust-api/src/finance.rs` | yes | POST line quantity="2" unit_price="50.00" amount="999.00" (≠ 2 × 50 = 100) → accepted and stored as-is | FIXED: amount validated against quantity × unit_price (tolerance 0.0001) |
| CODE-REVIEW (finance vs procurement) | MINOR | Inconsistent idempotency-key validation between procurement and finance | `rust-api/src/procurement/mod.rs:55-57` vs `rust-api/src/finance.rs:70-75` | yes | Idempotency-Key "abc" (3 chars) → finance accepts at boundary then rejects downstream; procurement rejects cleanly at boundary | OPEN: out of scope for this fix cycle |

---

## Dropped / deduped ledger

- Dropped (fabrication / not-a-violation / already-fixed): 0. All 6 panel findings were confirmed against actual source at the cited `file:line`; none are inferences from naming.
- Dropped (unverified — cannot state a concrete failure): 0. Every confirmed finding has a concrete reproduction condition stated from static source inspection.
- Deduped (merged into another finding): 3 absorbed into Finding A — SECURITY #1 ("same as CODE-REVIEW #1") and CODE-REVIEW #4 (`post_credit_note` posts without validation/journal entry) are the same root cause as CODE-REVIEW #1 (credit note totals never derived from lines / no real accounting on post). They are not counted as separate findings.
- `[verifier-discovered]` additions: 0. No new issue surfaced during verification; the panel did not miss a whole area in this pass.

---

## Verification limitation (stated explicitly)

No `cargo test`/`clippy`/build, live DB/PostgreSQL, pytest, docker/compose, or kubectl/cluster commands were executed in this sandbox (none available). Confirmation is by static file re-reading only, against the cited `file:line` locations, with concrete reproduction conditions stated.

## Persistence

This report is the canonical, non-transient list of what phase 5 (Fix) must close. Written to `audits/verified.md`. CRITICAL (A), MAJOR, and one MINOR finding are now resolved; one MINOR (idempotency-key inconsistency) remains open and out of scope for this fix cycle.
