use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::domain;

pub const SEARCH_SUPPLIERS_TOOL: &str = "procurement.search_suppliers";
pub const SUPPLIERS_READ_PERMISSION: &str = "procurement.suppliers.read";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SupplierSearchArgs {
    query: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCall {
    pub name: String,
    pub arguments: Value,
}

pub struct ToolExecution {
    pub result: Value,
    pub tool_name: String,
    pub executed: bool,
}

pub struct ToolAuditContext {
    pub entity_type: &'static str,
    pub entity_id: Uuid,
    pub executed_action: &'static str,
    pub denied_action: &'static str,
}

pub struct ToolExecutionContext<'a> {
    pub expected_ai_role: &'a str,
    pub tenant_id: Uuid,
    pub actor_id: Uuid,
    pub principal: &'a crate::auth::Principal,
    pub audit: ToolAuditContext,
}

impl ToolAuditContext {
    pub fn ai_agent_run(run_id: Uuid) -> Self {
        Self {
            entity_type: "ai_agent_run",
            entity_id: run_id,
            executed_action: "ai.agent.tool.executed",
            denied_action: "ai.agent.tool.denied",
        }
    }

    /// For the MCP tool-call surface, which audits against its own entity
    /// rather than an `ai_agent_run`. Unused until that surface lands.
    #[allow(dead_code)]
    pub fn mcp_tool_call(call_id: Uuid) -> Self {
        Self {
            entity_type: "mcp_tool_call",
            entity_id: call_id,
            executed_action: "mcp.tool.executed",
            denied_action: "mcp.tool.denied",
        }
    }
}

pub fn is_registered_tool(name: &str) -> bool {
    name == SEARCH_SUPPLIERS_TOOL
}

#[allow(dead_code)]
pub fn can_use_tool(name: &str, permissions: &[String]) -> bool {
    match name {
        SEARCH_SUPPLIERS_TOOL => permissions
            .iter()
            .any(|permission| permission == SUPPLIERS_READ_PERMISSION || permission == "admin:*"),
        _ => false,
    }
}

#[allow(dead_code)]
pub fn tool_descriptors(permissions: &[String]) -> Vec<Value> {
    let mut tools = Vec::new();
    if can_use_tool(SEARCH_SUPPLIERS_TOOL, permissions) {
        tools.push(json!({
            "name": SEARCH_SUPPLIERS_TOOL,
            "title": "Search suppliers",
            "description": "Search the caller's tenant-scoped suppliers by code or name. Requires procurement.suppliers.read and returns at most 20 rows. Read-only; never creates or changes ERP records.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "required": ["query"],
                "properties": {
                    "query": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 120,
                        "description": "Supplier code or name substring to search for."
                    }
                }
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }));
    }
    tools
}

pub fn validate_tool_call(call: &ToolCall) -> bool {
    if !is_registered_tool(&call.name) {
        return false;
    }
    let Ok(args) = serde_json::from_value::<SupplierSearchArgs>(call.arguments.clone()) else {
        return false;
    };
    !args.query.trim().is_empty() && args.query.len() <= 120
}

fn require_ai_pool(ai_pool: Option<&PgPool>) -> Result<&PgPool, StatusCode> {
    ai_pool.ok_or(StatusCode::SERVICE_UNAVAILABLE)
}

pub async fn execute_read_tool(
    pool: &PgPool,
    ai_pool: Option<&PgPool>,
    context: ToolExecutionContext<'_>,
    call: &ToolCall,
) -> Result<ToolExecution, StatusCode> {
    let ToolExecutionContext {
        expected_ai_role,
        tenant_id: tenant,
        actor_id: actor,
        principal,
        audit,
    } = context;
    if !validate_tool_call(call) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let args: SupplierSearchArgs =
        serde_json::from_value(call.arguments.clone()).map_err(|_| StatusCode::BAD_REQUEST)?;
    let query = args.query.trim();
    let query_hash = crate::domain::sha256_hex(query.as_bytes());
    let pattern = format!("%{query}%");

    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match domain::authorize_principal(principal, SUPPLIERS_READ_PERMISSION) {
        Ok(checked) if checked.tenant_id == tenant && checked.user_id == actor => {}
        Ok(_) => return Err(StatusCode::FORBIDDEN),
        Err(StatusCode::FORBIDDEN) => {
            domain::audit(
                &mut tx,
                tenant,
                actor,
                audit.denied_action,
                audit.entity_type,
                audit.entity_id,
                json!({"tool":&call.name,"reason":"permission_denied","query_hash":query_hash}),
            )
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            tx.commit()
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            return Ok(ToolExecution {
                result: json!({"error":"permission_denied","tool":&call.name}),
                tool_name: call.name.clone(),
                executed: false,
            });
        }
        Err(status) => return Err(status),
    }

    // Tool execution is disabled unless the dedicated least-privilege AI
    // database pool is configured. Never run this SELECT through the main
    // application pool.
    let ai_pool = require_ai_pool(ai_pool)?;
    let mut ai_tx = ai_pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut ai_tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    // A configured URL is not proof of isolation: refuse to run if it points
    // at the main runtime role or a role with elevated PostgreSQL attributes.
    let role = sqlx::query(
        "SELECT
             current_user::text = $1 AS role_matches,
             NOT rolsuper AND NOT rolbypassrls AND rolcanlogin
                 AND NOT rolcreatedb AND NOT rolcreaterole AND NOT rolinherit AS role_is_restricted,
             has_schema_privilege(current_user, 'public', 'USAGE')
                 AND NOT has_schema_privilege(current_user, 'public', 'CREATE') AS schema_is_restricted,
             has_column_privilege(current_user, 'public.suppliers', 'id', 'SELECT')
                 AND has_column_privilege(current_user, 'public.suppliers', 'code', 'SELECT')
                 AND has_column_privilege(current_user, 'public.suppliers', 'name', 'SELECT')
                 AND has_column_privilege(current_user, 'public.suppliers', 'is_active', 'SELECT')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'SELECT')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'INSERT')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'UPDATE')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'DELETE')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'TRUNCATE')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'REFERENCES')
                 AND NOT has_table_privilege(current_user, 'public.suppliers', 'TRIGGER')
                 AND NOT has_any_column_privilege(current_user, 'public.suppliers', 'INSERT')
                 AND NOT has_any_column_privilege(current_user, 'public.suppliers', 'UPDATE')
                 AND NOT has_any_column_privilege(current_user, 'public.suppliers', 'REFERENCES')
                 AND NOT EXISTS (
                     SELECT 1 FROM pg_attribute a
                     WHERE a.attrelid = 'public.suppliers'::regclass
                       AND a.attnum > 0 AND NOT a.attisdropped
                       AND a.attname NOT IN ('id','code','name','is_active')
                       AND has_column_privilege(current_user, 'public.suppliers', a.attname, 'SELECT')
                 )
                 AND NOT EXISTS (
                     SELECT 1
                     FROM pg_class c
                     JOIN pg_namespace n ON n.oid = c.relnamespace
                     WHERE n.nspname = 'public'
                       AND c.relkind IN ('r','p','v','m','f')
                       AND c.relname <> 'suppliers'
                       AND (
                           has_table_privilege(current_user, c.oid, 'SELECT')
                           OR has_table_privilege(current_user, c.oid, 'INSERT')
                           OR has_table_privilege(current_user, c.oid, 'UPDATE')
                           OR has_table_privilege(current_user, c.oid, 'DELETE')
                           OR has_table_privilege(current_user, c.oid, 'TRUNCATE')
                           OR has_table_privilege(current_user, c.oid, 'REFERENCES')
                           OR has_table_privilege(current_user, c.oid, 'TRIGGER')
                           OR has_any_column_privilege(current_user, c.oid, 'SELECT')
                           OR has_any_column_privilege(current_user, c.oid, 'INSERT')
                           OR has_any_column_privilege(current_user, c.oid, 'UPDATE')
                           OR has_any_column_privilege(current_user, c.oid, 'REFERENCES')
                       )
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM pg_class c
                     JOIN pg_namespace n ON n.oid = c.relnamespace
                     WHERE n.nspname = 'public' AND c.relkind = 'S'
                       AND (
                           has_sequence_privilege(current_user, c.oid, 'USAGE')
                           OR has_sequence_privilege(current_user, c.oid, 'SELECT')
                           OR has_sequence_privilege(current_user, c.oid, 'UPDATE')
                       )
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM pg_proc p
                     JOIN pg_namespace n ON n.oid = p.pronamespace
                     WHERE n.nspname = 'public'
                       AND has_function_privilege(current_user, p.oid, 'EXECUTE')
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM pg_auth_members m
                     WHERE m.member = (SELECT oid FROM pg_roles WHERE rolname = current_user)
                 ) AS supplier_grants_are_narrow
         FROM pg_roles
         WHERE rolname = current_user",
    )
    .bind(expected_ai_role)
    .fetch_one(&mut *ai_tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !role.get::<bool, _>("role_matches")
        || !role.get::<bool, _>("role_is_restricted")
        || !role.get::<bool, _>("schema_is_restricted")
        || !role.get::<bool, _>("supplier_grants_are_narrow")
    {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }

    let rows = sqlx::query(
        "SELECT id,code,name,is_active
         FROM suppliers
         WHERE tenant_id=$1 AND (code ILIKE $2 OR name ILIKE $2)
         ORDER BY code
         LIMIT 20",
    )
    .bind(tenant)
    .bind(pattern)
    .fetch_all(&mut *ai_tx)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    ai_tx
        .commit()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    let suppliers = rows
        .iter()
        .map(|row| {
            json!({
                "id":row.get::<Uuid,_>("id"),
                "code":row.get::<String,_>("code"),
                "name":row.get::<String,_>("name"),
                "is_active":row.get::<bool,_>("is_active")
            })
        })
        .collect::<Vec<_>>();
    let result_count = suppliers.len();
    let audit_result = domain::audit(
        &mut tx,
        tenant,
        actor,
        audit.executed_action,
        audit.entity_type,
        audit.entity_id,
        json!({"tool":call.name,"result_count":result_count,"query_hash":query_hash}),
    )
    .await;
    if let Err(error) = audit_result {
        tracing::error!(
            error = %error,
            tenant = %tenant,
            actor = %actor,
            tool = %call.name,
            entity_type = audit.entity_type,
            entity_id = %audit.entity_id,
            action = audit.executed_action,
            result_count,
            query_hash = %query_hash,
            "AI tool audit write failed after dedicated ai_pool read"
        );
        let _ = tx.rollback().await;
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    tx.commit()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(ToolExecution {
        result: json!({"suppliers":suppliers,"count":result_count}),
        tool_name: call.name.clone(),
        executed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_dedicated_ai_pool_fails_closed() {
        assert_eq!(
            require_ai_pool(None).err(),
            Some(StatusCode::SERVICE_UNAVAILABLE)
        );
    }

    #[tokio::test]
    async fn main_runtime_role_cannot_be_used_as_the_ai_pool() {
        let url = std::env::var("RUST_DATABASE_URL")
            .expect("isolated runtime database URL is required");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("isolated runtime database must accept connections");
        let tenant_id = Uuid::new_v4();
        let actor_id = Uuid::new_v4();
        let principal = crate::auth::Principal {
            user_id: actor_id,
            tenant_id,
            permissions: vec![SUPPLIERS_READ_PERMISSION.to_owned()],
        };
        let call = ToolCall {
            name: SEARCH_SUPPLIERS_TOOL.to_owned(),
            arguments: json!({"query":"Acme"}),
        };

        let result = execute_read_tool(
            &pool,
            Some(&pool),
            ToolExecutionContext {
                expected_ai_role: "arima_ai",
                tenant_id,
                actor_id,
                principal: &principal,
                audit: ToolAuditContext::ai_agent_run(Uuid::new_v4()),
            },
            &call,
        )
        .await;

        assert_eq!(result.err(), Some(StatusCode::SERVICE_UNAVAILABLE));
    }

    #[test]
    fn registry_accepts_only_tenant_scoped_supplier_search() {
        let valid = ToolCall {
            name: "procurement.search_suppliers".to_owned(),
            arguments: json!({"query":"Acme"}),
        };
        assert!(validate_tool_call(&valid));

        let unknown = ToolCall {
            name: "finance.post_journal".to_owned(),
            arguments: json!({"journal_id":Uuid::new_v4()}),
        };
        assert!(!validate_tool_call(&unknown));
    }

    #[test]
    fn registry_rejects_extra_or_unbounded_arguments() {
        let extra = ToolCall {
            name: "procurement.search_suppliers".to_owned(),
            arguments: json!({"query":"Acme","tenant_id":Uuid::new_v4()}),
        };
        assert!(!validate_tool_call(&extra));
        let long = ToolCall {
            name: "procurement.search_suppliers".to_owned(),
            arguments: json!({"query":"x".repeat(121)}),
        };
        assert!(!validate_tool_call(&long));
    }

    #[test]
    fn mcp_tool_descriptors_filter_by_caller_permission_and_stay_read_only() {
        let allowed = vec!["procurement.suppliers.read".to_owned()];
        let tools = tool_descriptors(&allowed);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], SEARCH_SUPPLIERS_TOOL);
        assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
        assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);

        assert!(tool_descriptors(&["ai.agent.use".to_owned()]).is_empty());
        assert_eq!(
            tool_descriptors(&["admin:*".to_owned()])[0]["name"],
            SEARCH_SUPPLIERS_TOOL
        );
    }

    #[test]
    fn audit_contexts_pin_their_own_entity_and_action_names() {
        let run_id = Uuid::new_v4();
        let run = ToolAuditContext::ai_agent_run(run_id);
        assert_eq!(run.entity_type, "ai_agent_run");
        assert_eq!(run.entity_id, run_id);
        assert_eq!(run.executed_action, "ai.agent.tool.executed");
        assert_eq!(run.denied_action, "ai.agent.tool.denied");

        let call_id = Uuid::new_v4();
        let call = ToolAuditContext::mcp_tool_call(call_id);
        assert_eq!(call.entity_type, "mcp_tool_call");
        assert_eq!(call.entity_id, call_id);
        assert_eq!(call.executed_action, "mcp.tool.executed");
        assert_eq!(call.denied_action, "mcp.tool.denied");
    }
}
