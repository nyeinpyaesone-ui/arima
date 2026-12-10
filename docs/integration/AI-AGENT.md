# ARIMA AI planning agent

## Runtime configuration

The Rust API reads these environment variables at runtime:

- `ARIMA_LLM_PROVIDER`: `ollama` or `openai-compatible` (default: `openai-compatible`).
- `ARIMA_LLM_BASE_URL`: provider base URL, for example `http://ollama:11434/v1` for an internal Ollama service or an HTTPS OpenAI-compatible endpoint.
- `ARIMA_LLM_MODEL`: explicit model identifier; no model is silently selected.
- `ARIMA_LLM_API_KEY`: optional bearer credential for providers that require it. Keep it in the approved runtime secret store.
- `ARIMA_LLM_TIMEOUT_SECS`: request timeout in seconds (default 30; clamped to 1–60).

Plain HTTP is accepted only for loopback or the explicitly named local Ollama hosts. Redirects are disabled. Provider errors and response bodies are not copied into logs or error responses. The provider must implement the OpenAI chat-completions request/response shape.

## API and permissions

- `POST /api/v1/ai/agent/runs` — requires `ai.agent.use` and an `Idempotency-Key`.
- `GET /api/v1/ai/agent/runs` and `GET /api/v1/ai/agent/runs/{run_id}` — require `ai.agent.read`.
- Runs are tenant-scoped with PostgreSQL RLS and audited. Idempotency stores only a request hash; raw prompts are not persisted.
- Assign these permissions through the existing tenant RBAC administration path. No role is silently granted AI access by this migration.

## Safety boundary

The initial agent is a planner, not an autonomous executor. It can return only allowlisted proposal operation names: `draft_purchase_order`, `draft_sales_order`, `request_supplier_advance`, and `draft_stock_transfer`. Every proposal is stored as `PENDING_REVIEW` and `NOT_EXECUTED`. The payload is untrusted planning data and is not accepted by any business mutation endpoint. The agent has no database tool, arbitrary HTTP tool, shell, payment, posting, stock-adjustment or approval capability.

The first milestone does not read ERP records or invoke tools. Read-only context adapters and approved-proposal-to-draft workflows remain separate qualification tasks. A model response that fails the strict JSON/allowlist contract is recorded as a failed run.

