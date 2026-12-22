//! Minimal read-only MCP Streamable HTTP adapter.
//!
//! The endpoint is a thin JSON-RPC adapter over the existing AI tool
//! boundary: the tenant and actor always come from the caller's verified
//! access token, tool descriptors are filtered by the caller's permissions,
//! and the only executable tool is the already-audited read-only
//! `procurement.search_suppliers` implementation in `ai_tools`.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    AppState,
    ai_tools::{self, ToolCall, ToolExecution},
    auth::{self, Principal},
};

const SERVER_PROTOCOL_VERSION: &str = "2025-11-25";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[
    SERVER_PROTOCOL_VERSION,
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

#[derive(Debug)]
enum ParsedMessage {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification,
    Response,
}

impl ParsedMessage {
    fn id(&self) -> Option<&Value> {
        match self {
            Self::Request { id, .. } => Some(id),
            Self::Notification | Self::Response => None,
        }
    }
}

#[derive(Debug)]
struct RpcFault {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl RpcFault {
    fn invalid_params(message: impl Into<String>, reason: &'static str) -> Self {
        Self {
            code: -32602,
            message: message.into(),
            data: Some(json!({ "reason": reason })),
        }
    }
}

pub async fn endpoint(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    let parsed = match parse_message(&request) {
        Ok(message) => message,
        Err(body) => return (StatusCode::BAD_REQUEST, Json(body)).into_response(),
    };

    if matches!(parsed, ParsedMessage::Response) {
        return StatusCode::ACCEPTED.into_response();
    }

    let Some(pool) = state.database.clone() else {
        return failure_response(
            &parsed,
            StatusCode::SERVICE_UNAVAILABLE,
            -32603,
            "Internal error",
            json!({ "reason": "database_not_configured" }),
        );
    };

    let authorization = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    let principal = match auth::authenticate(authorization, &pool).await {
        Ok(principal) => principal,
        Err(error) => return auth_failure_response(&parsed, &error),
    };

    let ParsedMessage::Request { id, method, params } = parsed else {
        return StatusCode::ACCEPTED.into_response();
    };

    let ai_pool = state.ai_database.clone();
    dispatch_request(
        id,
        &method,
        &params,
        &pool,
        ai_pool.as_ref(),
        &principal,
        &headers,
    )
    .await
}

async fn dispatch_request(
    id: Value,
    method: &str,
    params: &Value,
    pool: &PgPool,
    ai_pool: Option<&PgPool>,
    principal: &Principal,
    headers: &HeaderMap,
) -> Response {
    let outcome: Result<Value, RpcFault> = match method {
        "initialize" => initialize_result(params),
        "ping" => Ok(json!({})),
        "tools/list" => tools_list_result(params, &principal.permissions),
        "tools/call" => match parse_tool_call(params) {
            Ok(call) => match ai_tools::execute_read_tool(
                pool,
                ai_pool,
                principal.tenant_id,
                principal.user_id,
                headers,
                &call,
                ai_tools::ToolAuditContext::mcp_tool_call(Uuid::new_v4()),
            )
            .await
            {
                Ok(execution) => Ok(tool_call_result(&execution)),
                Err(StatusCode::BAD_REQUEST) => Err(RpcFault::invalid_params(
                    "Invalid arguments",
                    "invalid_arguments",
                )),
                Err(StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED) => Err(RpcFault {
                    code: -32001,
                    message: "Forbidden".to_owned(),
                    data: Some(json!({ "reason": "permission_denied" })),
                }),
                Err(_) => Err(RpcFault {
                    code: -32603,
                    message: "Internal error".to_owned(),
                    data: Some(json!({ "reason": "tool_execution_failed" })),
                }),
            },
            Err(fault) => Err(fault),
        },
        _ => Err(RpcFault {
            code: -32601,
            message: "Method not found".to_owned(),
            data: None,
        }),
    };

    match outcome {
        Ok(result) => (StatusCode::OK, Json(success(id, result))).into_response(),
        Err(fault) => (
            StatusCode::OK,
            Json(error(id, fault.code, &fault.message, fault.data)),
        )
            .into_response(),
    }
}

fn parse_message(value: &Value) -> Result<ParsedMessage, Value> {
    let Some(object) = value.as_object() else {
        return Err(error(Value::Null, -32600, "Invalid Request", None));
    };

    let response_id = match object.get("id") {
        Some(Value::String(_) | Value::Number(_) | Value::Null) => {
            object.get("id").cloned().unwrap_or(Value::Null)
        }
        _ => Value::Null,
    };

    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(error(response_id, -32600, "Invalid Request", None));
    }

    if let Some(id) = object.get("id")
        && !matches!(id, Value::String(_) | Value::Number(_) | Value::Null)
    {
        return Err(error(Value::Null, -32600, "Invalid Request", None));
    }

    let Some(method_value) = object.get("method") else {
        if object.contains_key("result") || object.contains_key("error") {
            return Ok(ParsedMessage::Response);
        }
        return Err(error(response_id, -32600, "Invalid Request", None));
    };

    let Some(method) = method_value.as_str().filter(|method| !method.is_empty()) else {
        return Err(error(response_id, -32600, "Invalid Request", None));
    };

    let params = match object.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(params @ Value::Object(_)) => params.clone(),
        Some(_) => return Err(error(response_id, -32600, "Invalid Request", None)),
    };

    Ok(match object.get("id") {
        Some(id) => ParsedMessage::Request {
            id: id.clone(),
            method: method.to_owned(),
            params,
        },
        None => ParsedMessage::Notification,
    })
}

fn initialize_result(params: &Value) -> Result<Value, RpcFault> {
    let requested_version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            RpcFault::invalid_params(
                "initialize requires protocolVersion",
                "missing_protocol_version",
            )
        })?;

    for field in ["capabilities", "clientInfo"] {
        if let Some(value) = params.get(field)
            && !value.is_object()
        {
            return Err(RpcFault::invalid_params(
                "initialize params must be objects",
                "invalid_initialize_params",
            ));
        }
    }

    Ok(json!({
        "protocolVersion": negotiate_protocol_version(requested_version),
        "capabilities": {
            "tools": { "listChanged": false }
        },
        "serverInfo": {
            "name": "arima-api",
            "title": "ARIMA Operations Platform API",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Read-only ARIMA MCP adapter. Tenant and actor come from the caller's access token; never supply tenant_id as a tool argument."
    }))
}

fn negotiate_protocol_version(requested: &str) -> &'static str {
    SUPPORTED_PROTOCOL_VERSIONS
        .iter()
        .find(|supported| **supported == requested)
        .copied()
        .unwrap_or(SERVER_PROTOCOL_VERSION)
}

fn tools_list_result(params: &Value, permissions: &[String]) -> Result<Value, RpcFault> {
    if let Some(cursor) = params.get("cursor")
        && !cursor.is_null()
    {
        return Err(RpcFault::invalid_params(
            "Cursor pagination is not supported by this stateless endpoint",
            "pagination_not_supported",
        ));
    }

    Ok(json!({ "tools": ai_tools::tool_descriptors(permissions) }))
}

fn parse_tool_call(params: &Value) -> Result<ToolCall, RpcFault> {
    let object = params.as_object().ok_or_else(|| {
        RpcFault::invalid_params(
            "tools/call params must be an object",
            "invalid_tool_call_params",
        )
    })?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            RpcFault::invalid_params(
                "tools/call requires a tool name",
                "invalid_tool_call_params",
            )
        })?;

    if !ai_tools::is_registered_tool(name) {
        return Err(RpcFault {
            code: -32602,
            message: format!("Unknown tool: {name}"),
            data: Some(json!({ "reason": "unknown_tool" })),
        });
    }

    let arguments = object
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(RpcFault::invalid_params(
            "Tool arguments must be an object",
            "invalid_tool_arguments",
        ));
    }

    Ok(ToolCall {
        name: name.to_owned(),
        arguments,
    })
}

fn tool_call_result(execution: &ToolExecution) -> Value {
    let text = serde_json::to_string(&execution.result).unwrap_or_else(|_| "{}".to_owned());
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": execution.result.clone(),
        "isError": !execution.executed
    })
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    });
    if let Some(data) = data {
        body["error"]["data"] = data;
    }
    body
}

fn auth_failure_response(parsed: &ParsedMessage, error: &auth::AuthError) -> Response {
    let (status, code, message, reason) = match error {
        auth::AuthError::InvalidToken => (
            StatusCode::UNAUTHORIZED,
            -32001,
            "Unauthorized",
            "invalid_token",
        ),
        auth::AuthError::Configuration => (
            StatusCode::SERVICE_UNAVAILABLE,
            -32603,
            "Internal error",
            "oidc_not_configured",
        ),
        auth::AuthError::Database => (
            StatusCode::SERVICE_UNAVAILABLE,
            -32603,
            "Internal error",
            "identity_store_unavailable",
        ),
    };
    failure_response(parsed, status, code, message, json!({ "reason": reason }))
}

fn failure_response(
    parsed: &ParsedMessage,
    status: StatusCode,
    code: i64,
    message: &str,
    data: Value,
) -> Response {
    if let Some(id) = parsed.id() {
        let body = error(id.clone(), code, message, Some(data));
        if status == StatusCode::UNAUTHORIZED {
            return (status, [(header::WWW_AUTHENTICATE, "Bearer")], Json(body)).into_response();
        }
        return (status, Json(body)).into_response();
    }

    status_response(status)
}

fn status_response(status: StatusCode) -> Response {
    if status == StatusCode::UNAUTHORIZED {
        return (status, [(header::WWW_AUTHENTICATE, "Bearer")]).into_response();
    }
    status.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_negotiates_supported_protocol_versions() {
        let result = initialize_result(&json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" }
        }))
        .expect("initialize result");
        assert_eq!(result["protocolVersion"], "2025-03-26");
        assert_eq!(result["capabilities"]["tools"]["listChanged"], false);

        let fallback = initialize_result(&json!({ "protocolVersion": "2999-01-01" }))
            .expect("initialize fallback");
        assert_eq!(fallback["protocolVersion"], SERVER_PROTOCOL_VERSION);
    }

    #[test]
    fn parse_distinguishes_requests_notifications_and_responses() {
        let request = parse_message(&json!({
            "jsonrpc": "2.0",
            "id": "req-1",
            "method": "tools/list",
            "params": {}
        }))
        .expect("request");
        assert!(matches!(request, ParsedMessage::Request { .. }));
        assert_eq!(request.id(), Some(&json!("req-1")));

        let notification = parse_message(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .expect("notification");
        assert!(matches!(notification, ParsedMessage::Notification));
        assert_eq!(notification.id(), None);

        let response = parse_message(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {}
        }))
        .expect("response");
        assert!(matches!(response, ParsedMessage::Response));
    }

    #[test]
    fn tools_list_uses_permission_filtered_descriptors() {
        let denied = tools_list_result(&json!({}), &[]).expect("tools list");
        assert_eq!(denied["tools"], json!([]));

        let allowed = tools_list_result(&json!({}), &["procurement.suppliers.read".to_owned()])
            .expect("tools list");
        assert_eq!(allowed["tools"][0]["name"], ai_tools::SEARCH_SUPPLIERS_TOOL);
    }

    #[test]
    fn tool_call_result_marks_denied_execution_as_tool_error() {
        let execution = ToolExecution {
            result: json!({ "error": "permission_denied", "tool": ai_tools::SEARCH_SUPPLIERS_TOOL }),
            tool_name: ai_tools::SEARCH_SUPPLIERS_TOOL.to_owned(),
            executed: false,
        };
        let result = tool_call_result(&execution);
        assert_eq!(result["isError"], true);
        assert_eq!(result["structuredContent"]["error"], "permission_denied");
        assert!(
            result["content"][0]["text"]
                .as_str()
                .expect("text content")
                .contains("permission_denied")
        );
    }
}
