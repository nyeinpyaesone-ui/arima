# ARIMA AI planning agent

## Runtime configuration

The Rust API reads these environment variables at runtime:

- `ARIMA_LLM_PROVIDER`: `ollama` or `openai-compatible` (default: `openai-compatible`).
- `ARIMA_LLM_BASE_URL`: provider base URL, for example `http://host.docker.internal:11434/v1` for Ollama running on the developer host, or an HTTPS OpenAI-compatible endpoint.
- `ARIMA_LLM_MODEL`: explicit model identifier; no model is silently selected.
- `ARIMA_LLM_API_KEY`: optional bearer credential for providers that require it. Keep it in the approved runtime secret store.
- `ARIMA_LLM_TIMEOUT_SECS`: request timeout in seconds (default 30; clamped to 1–60).

Plain HTTP is accepted only for loopback or the explicitly named local Ollama hosts. Redirects are disabled. Provider errors and response bodies are not copied into logs or error responses. The provider must implement the OpenAI chat-completions request/response shape. The Dev Container exposes the host gateway name to both API containers; it does not install, start, or download an Ollama model. Install Ollama on the developer host, start `ollama serve`, and pull the configured model before using the agent. The local default is `gemma2:2b`; change the model through the ignored local env file. Remote providers must use HTTPS and their API key must remain server-side.

## API and permissions

- `POST /api/v1/ai/agent/runs` — requires `ai.agent.use` and an `Idempotency-Key`.
- `GET /api/v1/ai/agent/runs` and `GET /api/v1/ai/agent/runs/{run_id}` — require `ai.agent.read`.
- Runs are tenant-scoped with PostgreSQL RLS and audited. Idempotency stores only a request hash; raw prompts are not persisted.
- The first read-only tool is `procurement.search_suppliers`. It requires the caller's existing `procurement.suppliers.read` permission and returns only supplier ID, code, name and active status (maximum 20 matches). Tool invocations are audited; denied calls return a permission-denied result to the planner.
- Assign these permissions through the existing tenant RBAC administration path. No role is silently granted AI access by this migration.

## Provenance and database-role boundary

- Every AI run response and every stored AI proposal carries server-assigned immutable provenance `"provenance":"ai_generated"` (also persisted in `ai_agent_runs.provenance` with a database check constraint after migration `0028_ai_provenance`). Model output containing provenance/status/execution keys is rejected by strict schema validation; only the server attaches those fields. Legacy runs stored before migration `0028_ai_provenance` receive the run-level provenance on read/replay, and proposal-level provenance is added when legacy data is returned.
- The `ai_agent_runs` history is append/finalize-only: its guard trigger forbids deletion and identity changes, and provenance cannot be changed to another value.
- Dated deferral for v0.1.0: the AI agent currently uses the API runtime database pool for its own run/idempotency/audit writes and one permission-checked read-only supplier search. It does not execute business mutations. A separate read-only AI database role/pool or narrow `SECURITY DEFINER` ledger routines is deferred because the runtime role legitimately needs `journal_entries`/inventory write access for finance posting, and a blanket revoke would break ERP writes. The safety boundary remains enforced by the allowlist, strict model schema, no write tools, and server-side permissions. Introducing a separate AI role requires its own migration/qualification and must not be implemented by revoking runtime finance table privileges.

## Safety boundary

The initial agent is a bounded planner with one tenant-scoped read-only supplier-search tool; it is not an autonomous executor. It can return only allowlisted proposal operation names: `draft_purchase_order`, `draft_sales_order`, `request_supplier_advance`, and `draft_stock_transfer`. Every proposal is stored as `PENDING_REVIEW` and `NOT_EXECUTED`. The payload is untrusted planning data and is not accepted by any business mutation endpoint. The agent has no database tool, arbitrary HTTP tool, shell, payment, posting, stock-adjustment or approval capability.

The first milestone reads only supplier code/name through the permission-checked supplier-search tool. Other ERP context adapters and approved-proposal-to-draft workflows remain separate qualification tasks. A process termination after a run is marked PROCESSING is recovered on the next authenticated create, list, or detail request for that tenant. Runs older than five minutes are atomically marked FAILED with error_code=interrupted; the linked idempotency response is completed with HTTP 503, and a recovery audit event is written in the same transaction. Row locking with SKIP LOCKED prevents concurrent recovery workers from processing the same run. The five-minute threshold exceeds the configured provider timeout budget (at most two calls of 60 seconds each). This recovery path and its PostgreSQL test are implemented; qualification requires exact-head Rust Core CI execution (do not treat historical runs as current evidence). A model response that fails the strict JSON/allowlist contract is recorded as a failed run.

