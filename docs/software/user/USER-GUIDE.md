# ARIMA user guide — v0.1.0 preview

This guide is for people evaluating or using the current ARIMA browser preview. It describes the preview that exists in this repository; it is not a promise that every ERP module is ready for general or production use.

## Before you begin

- Use only an account, tenant and environment explicitly provisioned for your evaluation.
- The current browser preview does not provide a production-grade sign-in/session flow. An authorized OIDC access token is supplied by the user and held in page memory for the active page session.
- Never put an access token in a document, issue, screenshot, chat, source file or shared browser session. Do not use a production token for evaluation.
- Do not enter real customer, employee, payment-card or other sensitive production data into a preview or test environment.
- A successful page load or green readiness indicator confirms API/database availability only. It does not confirm that you are authenticated or that a business workflow is production-qualified.

If you do not have an approved test account, tenant and token-issuance procedure, stop and ask the ARIMA environment owner. Do not try to create or bypass access yourself.

## Open the preview

For a local development environment, follow the [repository quickstart](../../../README.md#developer-quickstart) or [browser preview run guide](../../../web/README.md#run). The preview is served by the Rust API at \x60/app/\x60.

For a shared environment, use only the URL and access procedure supplied by its operator. This repository does not currently document a public end-user production URL or self-service account registration.

## Sign in to the preview

The current preview accepts a user-supplied OIDC access token through its in-page session flow. The token remains in page memory and is not persisted to local storage, session storage or cookies.

- Obtain a short-lived token only through the approved identity-provider process for your test tenant.
- Enter it only in the intended preview session control.
- Do not paste it into browser developer tools, URLs, query parameters, support tickets or logs.
- Reloading or closing the page may end the in-memory session; obtain a new token through the approved process if needed.
- If access is denied, check that the account is active, belongs to the intended tenant and has the required server-side permission. Do not attempt to change tenant identity or permissions in the browser.

A production-grade login, refresh, logout and secure session lifecycle remains a release requirement.

## What the current preview supports

The preview is a partial workflow client, not a complete ERP user interface.

| Area | Current preview behavior | Important boundary |
|---|---|---|
| Procurement | Supplier creation; single-line purchase-order creation and approval; single-line goods receipt posting; purchase returns against posted receipt lines | Use approved test records. Do not assume broader purchasing, matching or receiving scenarios are qualified. |
| Sales and fulfillment | Customer registration; single-line sales-order creation and confirmation; draft shipment creation and posting; draft sales returns and return posting | This is not a complete picking, packing, delivery or order-to-cash experience. |
| Finance | Tenant-scoped reads for invoices, receipts, payments, accounts and periods; draft invoices and settlement documents; invoice posting; receipt/payment posting with one invoice allocation per submission; supplier advance request, approval, payment and invoice application where enabled by the deployed build | Financial posting is consequential. Use test data and an approved test tenant only. Full accounting and reconciliation qualification remains outstanding. |
| Overview | Read-only live tenant metrics, recent transactions, financial summaries and inventory alerts composed from authenticated read endpoints; failed endpoints show explicit unavailable states | Values are displayed only after connecting with an authorized token; sidebar workspace/account labels remain preview placeholders. |

The preview guide in [web/README.md](../../../web/README.md) records the current screen-level behavior and integration boundaries. The [implementation roadmap](../operations/ERP-IMPLEMENTATION-ROADMAP.md) is authoritative for implementation progress and remaining qualification.

## Safe workflow habits

1. Confirm the environment and tenant before creating or posting any document.
2. Use test identifiers and data supplied for that environment.
3. Review the document, amounts, currency, source references and destination before submitting.
4. Do not retry a consequential action repeatedly after a timeout. First check whether the original request completed; ask the environment owner for help if the result is unclear.
5. Do not treat a draft as posted, a posted document as reconciled, or a displayed value as an audited report.
6. Report unexpected state changes promptly with the environment, approximate time, screen and non-sensitive document reference. Never include tokens or credentials.

The API enforces authorization and business constraints server-side. The browser is not an authority for tenant identity, permissions, accounting mappings, payment settlement or stock balances.

## Common issues

- **Preview does not open:** check that the local API/Compose stack is running and use the exact URL from the quickstart.
- **Readiness is unavailable:** the API or its PostgreSQL dependency may not be ready. Contact the operator rather than repeatedly submitting requests.
- **Unauthorized or forbidden:** the token may be expired/invalid, the user may be inactive, the tenant membership may be missing/suspended, or the required permission may not be assigned. Request access through the environment owner.
- **A document action fails:** read the displayed error and check the source document state, open accounting period, quantities, balances and required fields. Do not bypass server-side validation.
- **A request times out:** do not assume it failed. Check the document list/status before retrying to avoid duplicate or confusing submissions.
- **Dashboard numbers look unexpected:** overview values require an authorized in-memory session and are composed from tenant-scoped read endpoints; permission-limited endpoints show unavailable states rather than demo figures.

## Getting help and reporting a problem

For access, tenant provisioning, environment availability or uncertain transaction outcomes, contact the operator responsible for that environment through the approved support channel.

For a reproducible product defect, open a GitHub issue with:
- the affected screen and workflow;
- expected versus observed behavior;
- environment and build/commit identifier, if known;
- non-sensitive steps to reproduce;
- a sanitized error message and document reference, if applicable.

Remove tokens, passwords, personal data, payment details, production records and confidential business information before sharing evidence.

## What is not yet available

Do not assume the preview provides:
- self-service production authentication or full session management;
- complete dashboard/reporting data or export workflows;
- every procurement, inventory, POS, sales, fulfillment or treasury workflow;
- full payment-provider webhook, refund and reversal handling;
- complete accounting close and subledger-to-general-ledger reconciliation;
- production readiness, service-level commitments or general end-user rollout approval.

The roadmap and release gates determine when these capabilities are accepted. This guide must be updated when user-visible behavior changes, and its claims must remain aligned with the actual preview and tests.
