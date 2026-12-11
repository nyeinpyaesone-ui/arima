use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::domain;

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

pub fn validate_tool_call(call: &ToolCall) -> bool {
    if call.name != "procurement.search_suppliers" {
        return false;
    }
    let Ok(args) = serde_json::from_value::<SupplierSearchArgs>(call.arguments.clone()) else {
        return false;
    };
    !args.query.trim().is_empty() && args.query.trim().len() <= 120
}

pub async fn execute_read_tool(
    pool: &PgPool,
    tenant: Uuid,
    actor: Uuid,
    headers: &HeaderMap,
    run_id: Uuid,
    call: &ToolCall,
) -> Result<ToolExecution, StatusCode> {
    if !validate_tool_call(call) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let args: SupplierSearchArgs =
        serde_json::from_value(call.arguments.clone()).map_err(|_| StatusCode::BAD_REQUEST)?;
    let query = args.query.trim();
    let query_hash = format!("{:x}", Sha256::digest(query.as_bytes()));
    let pattern = format!("%{query}%");

    let mut tx = pool
        .begin()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx, tenant)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match domain::authorize_in_transaction(headers, &mut tx, "procurement.suppliers.read").await {
        Ok(principal) if principal.tenant_id == tenant && principal.user_id == actor => {}
        Ok(_) => return Err(StatusCode::FORBIDDEN),
        Err(StatusCode::FORBIDDEN) => {
            domain::audit(
                &mut tx,
                tenant,
                actor,
                "ai.agent.tool.denied",
                "ai_agent_run",
                run_id,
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

    let rows = sqlx::query(
        "SELECT id,code,name,is_active
         FROM suppliers
         WHERE tenant_id=$1 AND (code ILIKE $2 OR name ILIKE $2)
         ORDER BY code
         LIMIT 20",
    )
    .bind(tenant)
    .bind(pattern)
    .fetch_all(&mut *tx)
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
    domain::audit(
        &mut tx,
        tenant,
        actor,
        "ai.agent.tool.executed",
        "ai_agent_run",
        run_id,
        json!({"tool":call.name,"result_count":result_count,"query_hash":query_hash}),
    )
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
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
}
