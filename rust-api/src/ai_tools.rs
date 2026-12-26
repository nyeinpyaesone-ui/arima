use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::domain;

pub const SEARCH_SUPPLIERS_TOOL: &str = "procurement.search_suppliers";
pub const SUPPLIERS_READ_PERMISSION: &str = "procurement.suppliers.read";
pub const SEARCH_INVENTORY_ITEMS_TOOL: &str = "inventory.search_items";
pub const INVENTORY_ITEMS_READ_PERMISSION: &str = "inventory.items.read";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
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
    matches!(name, SEARCH_SUPPLIERS_TOOL | SEARCH_INVENTORY_ITEMS_TOOL)
}

fn permission_allows(permissions: &[String], permission: &str) -> bool {
    permissions
        .iter()
        .any(|granted| granted == permission || granted == "admin:*")
}

#[allow(dead_code)]
pub fn can_use_tool(name: &str, permissions: &[String]) -> bool {
    match name {
        SEARCH_SUPPLIERS_TOOL => permission_allows(permissions, SUPPLIERS_READ_PERMISSION),
        SEARCH_INVENTORY_ITEMS_TOOL => {
            permission_allows(permissions, INVENTORY_ITEMS_READ_PERMISSION)
        }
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
    if can_use_tool(SEARCH_INVENTORY_ITEMS_TOOL, permissions) {
        tools.push(json!({
            "name": SEARCH_INVENTORY_ITEMS_TOOL,
            "title": "Search inventory items",
            "description": "Search the caller's tenant-scoped inventory items by SKU or name. Requires inventory.items.read and returns at most 20 rows. Read-only; never creates or changes ERP records.",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "required": ["query"],
                "properties": {
                    "query": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 120,
                        "description": "Inventory item SKU or name substring to search for."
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
    let Ok(args) = serde_json::from_value::<SearchArgs>(call.arguments.clone()) else {
        return false;
    };
    !args.query.trim().is_empty() && args.query.len() <= 120
}

fn read_tool_query(tool: &str) -> Result<&'static str, StatusCode> {
    match tool {
        SEARCH_SUPPLIERS_TOOL => Ok("SELECT id,code,name,is_active FROM suppliers WHERE tenant_id=$1 AND (code ILIKE $2 OR name ILIKE $2) ORDER BY code LIMIT 20"),
        SEARCH_INVENTORY_ITEMS_TOOL => Ok("SELECT id,sku,name,base_uom,is_active FROM inventory_items WHERE tenant_id=$1 AND (sku ILIKE $2 OR name ILIKE $2) ORDER BY sku LIMIT 20"),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

fn read_tool_result(tool: &str, rows: &[Row]) -> Value {
    match tool {
        SEARCH_SUPPLIERS_TOOL => {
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
            json!({"suppliers":suppliers,"count":suppliers.len()})
        }
        SEARCH_INVENTORY_ITEMS_TOOL => {
            let items = rows
                .iter()
                .map(|row| {
                    json!({
                        "id":row.get::<Uuid,_>("id"),
                        "sku":row.get::<String,_>("sku"),
                        "name":row.get::<String,_>("name"),
                        "base_uom":row.get::<String,_>("base_uom"),
                        "is_active":row.get::<bool,_>("is_active")
                    })
                })
                .collect::<Vec<_>>();
            json!({"items":items,"count":items.len()})
        }
        _ => json!({"error":"unsupported_tool"}),
    }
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
    let args: SearchArgs =
        serde_json::from_value(call.arguments.clone()).map_err(|_| StatusCode::BAD_REQUEST)?;
    let query = args.query.trim();
    let query_hash = crate::domain::sha256_hex(query.as_bytes());
    let pattern = format!("%{query}%");
    let permission = match call.name.as_str() {
        SEARCH_SUPPLIERS_TOOL => SUPPLIERS_READ_PERMISSION,
        SEARCH_INVENTORY_ITEMS_TOOL => INVENTORY_ITEMS_READ_PERMISSION,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match domain::authorize_principal(principal, permission) {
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
                 AND has_column_privilege(current_user, 'public.suppliers', 'tenant_id', 'SELECT')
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
                       AND a.attname NOT IN ('id','tenant_id','code','name','is_active')
                       AND has_column_privilege(current_user, 'public.suppliers', a.attname, 'SELECT')
                 )
                 -- inventory.search_items reads these six inventory item columns.
                 AND has_column_privilege(current_user, 'public.inventory_items', 'id', 'SELECT')
                 AND has_column_privilege(current_user, 'public.inventory_items', 'tenant_id', 'SELECT')
                 AND has_column_privilege(current_user, 'public.inventory_items', 'sku', 'SELECT')
                 AND has_column_privilege(current_user, 'public.inventory_items', 'name', 'SELECT')
                 AND has_column_privilege(current_user, 'public.inventory_items', 'base_uom', 'SELECT')
                 AND has_column_privilege(current_user, 'public.inventory_items', 'is_active', 'SELECT')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'SELECT')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'INSERT')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'UPDATE')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'DELETE')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'TRUNCATE')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'REFERENCES')
                 AND NOT has_table_privilege(current_user, 'public.inventory_items', 'TRIGGER')
                 AND NOT has_any_column_privilege(current_user, 'public.inventory_items', 'INSERT')
                 AND NOT has_any_column_privilege(current_user, 'public.inventory_items', 'UPDATE')
                 AND NOT has_any_column_privilege(current_user, 'public.inventory_items', 'REFERENCES')
                 AND NOT EXISTS (
                     SELECT 1 FROM pg_attribute a
                     WHERE a.attrelid = 'public.inventory_items'::regclass
                       AND a.attnum > 0 AND NOT a.attisdropped
                       AND a.attname NOT IN ('id','tenant_id','sku','name','base_uom','is_active')
                       AND has_column_privilege(current_user, 'public.inventory_items', a.attname, 'SELECT')
                 )
                 AND NOT EXISTS (
                     SELECT 1
                     FROM pg_class c
                     JOIN pg_namespace n ON n.oid = c.relnamespace
                     WHERE n.nspname = 'public'
                       AND c.relkind IN ('r','p','v','m','f')
                       AND c.relname NOT IN ('suppliers','inventory_items')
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
                 ) AS tool_grants_are_narrow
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
        || !role.get::<bool, _>("tool_grants_are_narrow")
    {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }

    let tool_query = read_tool_query(&call.name)?;
    let rows = sqlx::query(tool_query)
        .bind(tenant)
        .bind(pattern)
        .fetch_all(&mut *ai_tx)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    ai_tx
        .commit()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    let result_count = rows.len();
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
        result: read_tool_result(&call.name, &rows),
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
        let url =
            std::env::var("RUST_DATABASE_URL").expect("isolated runtime database URL is required");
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

    #[tokio::test]
    async fn ai_pool_executes_both_read_only_tools_under_tenant_scope() {
        let ai_url = match std::env::var("ARIMA_DB_AI_URL") {
            Ok(url) if !url.trim().is_empty() => url,
            _ => {
                eprintln!(
                    "ARIMA_DB_AI_URL not set; skipping AI pool tool execution test"
                );
                return;
            }
        };
        let runtime_url =
            std::env::var("RUST_DATABASE_URL").expect("RUST_DATABASE_URL is required to seed AI tool test data");

        let runtime_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&runtime_url)
            .await
            .expect("runtime database must accept connections");
        let ai_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .connect(&ai_url)
            .await
            .expect("AI database must accept connections");

        let tenant_id = Uuid::new_v4();
        let actor_id = Uuid::new_v4();
        let supplier_id = Uuid::new_v4();
        let item_id = Uuid::new_v4();

        // Seed as the runtime role with tenant context (forced RLS applies).
        let mut seed_tx = runtime_pool
            .begin()
            .await
            .expect("begin seed transaction");
        domain::set_tenant(&mut seed_tx, tenant_id)
            .await
            .expect("set seed tenant context");
        sqlx::query(
            "INSERT INTO tenants (id, name, slug) VALUES ($1, $2, $3)",
        )
        .bind(tenant_id)
        .bind("AI Test Tenant")
        .bind(format!("ai-test-{tenant_id}"))
        .execute(&mut *seed_tx)
        .await
        .expect("insert tenant");
        sqlx::query(
            "INSERT INTO users (id, tenant_id, email, password_hash, display_name) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(actor_id)
        .bind(tenant_id)
        .bind(format!("{actor_id}@example.test"))
        .bind("test-only-hash")
        .bind("AI Test User")
        .execute(&mut *seed_tx)
        .await
        .expect("insert user");
        sqlx::query(
            "INSERT INTO suppliers (id, tenant_id, code, name, is_active) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(supplier_id)
        .bind(tenant_id)
        .bind("SUP-AI")
        .bind("AI Supplier")
        .bind(true)
        .execute(&mut *seed_tx)
        .await
        .expect("insert supplier");
        sqlx::query(
            "INSERT INTO inventory_items (id, tenant_id, sku, name, base_uom, is_active) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(item_id)
        .bind(tenant_id)
        .bind("SKU-AI")
        .bind("AI Item")
        .bind("EA")
        .bind(true)
        .execute(&mut *seed_tx)
        .await
        .expect("insert inventory item");
        seed_tx
            .commit()
            .await
            .expect("commit seed transaction");

        let principal = crate::auth::Principal {
            user_id: actor_id,
            tenant_id,
            permissions: vec![
                SUPPLIERS_READ_PERMISSION.to_owned(),
                INVENTORY_ITEMS_READ_PERMISSION.to_owned(),
            ],
        };

        let supplier_call = ToolCall {
            name: SEARCH_SUPPLIERS_TOOL.to_owned(),
            arguments: json!({"query": "AI"}),
        };
        let supplier_result = execute_read_tool(
            &runtime_pool,
            Some(&ai_pool),
            ToolExecutionContext {
                expected_ai_role: "arima_ai",
                tenant_id,
                actor_id,
                principal: &principal,
                audit: ToolAuditContext::ai_agent_run(Uuid::new_v4()),
            },
            &supplier_call,
        )
        .await
        .expect("supplier tool executes through the AI pool");
        assert!(supplier_result.executed);
        assert_eq!(supplier_result.tool_name, SEARCH_SUPPLIERS_TOOL);
        let suppliers = supplier_result
            .result
            .get("suppliers")
            .expect("suppliers key in result");
        assert_eq!(suppliers.as_array().expect("suppliers array").len(), 1);
        assert_eq!(suppliers[0]["code"], "SUP-AI");

        let inventory_call = ToolCall {
            name: SEARCH_INVENTORY_ITEMS_TOOL.to_owned(),
            arguments: json!({"query": "AI"}),
        };
        let inventory_result = execute_read_tool(
            &runtime_pool,
            Some(&ai_pool),
            ToolExecutionContext {
                expected_ai_role: "arima_ai",
                tenant_id,
                actor_id,
                principal: &principal,
                audit: ToolAuditContext::ai_agent_run(Uuid::new_v4()),
            },
            &inventory_call,
        )
        .await
        .expect("inventory tool executes through the AI pool");
        assert!(inventory_result.executed);
        assert_eq!(inventory_result.tool_name, SEARCH_INVENTORY_ITEMS_TOOL);
        let items = inventory_result
            .result
            .get("items")
            .expect("items key in result");
        assert_eq!(items.as_array().expect("items array").len(), 1);
        assert_eq!(items[0]["sku"], "SKU-AI");
    }

    #[test]
    fn registry_accepts_only_the_two_registered_search_tools() {
        for name in [SEARCH_SUPPLIERS_TOOL, SEARCH_INVENTORY_ITEMS_TOOL] {
            let valid = ToolCall {
                name: name.to_owned(),
                arguments: json!({"query":"Acme"}),
            };
            assert!(validate_tool_call(&valid));
            assert!(is_registered_tool(name));
        }

        let unknown = ToolCall {
            name: "finance.post_journal".to_owned(),
            arguments: json!({"journal_id":Uuid::new_v4()}),
        };
        assert!(!validate_tool_call(&unknown));
        assert!(!is_registered_tool("finance.post_journal"));
    }

    #[test]
    fn registry_rejects_extra_or_unbounded_arguments() {
        let extra = ToolCall {
            name: SEARCH_SUPPLIERS_TOOL.to_owned(),
            arguments: json!({"query":"Acme","tenant_id":Uuid::new_v4()}),
        };
        assert!(!validate_tool_call(&extra));
        let long = ToolCall {
            name: SEARCH_SUPPLIERS_TOOL.to_owned(),
            arguments: json!({"query":"x".repeat(121)}),
        };
        assert!(!validate_tool_call(&long));
        let extra_inventory = ToolCall {
            name: SEARCH_INVENTORY_ITEMS_TOOL.to_owned(),
            arguments: json!({"query":"Acme","tenant_id":Uuid::new_v4()}),
        };
        assert!(!validate_tool_call(&extra_inventory));
    }

    #[test]
    fn mcp_tool_descriptors_filter_by_caller_permission_and_stay_read_only() {
        // Only the supplier permission is granted: only the supplier tool is offered.
        let supplier_only = vec!["procurement.suppliers.read".to_owned()];
        let tools = tool_descriptors(&supplier_only);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], SEARCH_SUPPLIERS_TOOL);
        assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
        assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);

        // Only the inventory permission is granted: only the inventory tool is offered.
        let inventory_only = vec!["inventory.items.read".to_owned()];
        let tools = tool_descriptors(&inventory_only);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], SEARCH_INVENTORY_ITEMS_TOOL);

        // No permission grants: no tools.
        assert!(tool_descriptors(&["ai.agent.use".to_owned()]).is_empty());

        // admin:* grants both tools.
        let admin_tools = tool_descriptors(&["admin:*".to_owned()]);
        assert_eq!(admin_tools.len(), 2);
        assert_eq!(admin_tools[0]["name"], SEARCH_SUPPLIERS_TOOL);
        assert_eq!(admin_tools[1]["name"], SEARCH_INVENTORY_ITEMS_TOOL);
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
