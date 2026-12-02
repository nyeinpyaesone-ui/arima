use axum::{
    extract::{Path, State},
    http::{HeaderMap,StatusCode},
    response::{IntoResponse,Response},
    routing::{get, put},
    Json,Router,
};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sqlx::{PgPool,Row};
use uuid::Uuid;

use crate::{domain::{self,IdempotencyResult},AppState};

#[derive(Debug,Deserialize,Serialize)]
struct BankAccountInput{
    code:String,
    name:String,
    bank_name:String,
    account_reference:String,
    currency:Option<String>,
}
#[derive(Debug,Deserialize)]
struct LedgerMappingInput {
    ledger_account_id: Uuid,
}
#[derive(Debug,Deserialize,Serialize)]
struct StatementLineInput{
    external_reference:String,
    transaction_date:String,
    description:Option<String>,
    amount:String,
    currency:String,
}
#[derive(Debug,Deserialize,Serialize)]
struct StatementImportInput{
    bank_account_id:Uuid,
    lines:Vec<StatementLineInput>,
}

fn error(status:StatusCode,detail:&'static str)->Response{(status,Json(json!({"detail":detail}))).into_response()}
fn key(h:&HeaderMap)->Result<&str,StatusCode>{h.get("idempotency-key").and_then(|v|v.to_str().ok()).filter(|v|(8..=200).contains(&v.trim().len())).ok_or(StatusCode::BAD_REQUEST)}
fn money(v:&str,allow_negative:bool)->bool{
    if v.is_empty()||v.starts_with('+')||(!allow_negative&&v.starts_with('-')){return false;}
    let raw=v.strip_prefix('-').unwrap_or(v);let mut p=raw.split('.');let whole=p.next().unwrap_or_default();let frac=p.next();
    !whole.is_empty()&&whole.len()<=16&&whole.bytes().all(|b|b.is_ascii_digit())&&p.next().is_none()
        &&frac.is_none_or(|x|!x.is_empty()&&x.len()<=4&&x.bytes().all(|b|b.is_ascii_digit()))
        &&raw.bytes().any(|b|b.is_ascii_digit()&&b!=b'0')
}
async fn begin(pool:&PgPool,tenant:Uuid)->Result<sqlx::Transaction<'_,sqlx::Postgres>,StatusCode>{
    let mut tx=pool.begin().await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    domain::set_tenant(&mut tx,tenant).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;Ok(tx)
}
pub(crate) fn routes()->Router<AppState>{
    Router::new()
        .route("/treasury/bank-accounts",get(list_accounts).post(create_account))
        .route("/treasury/bank-accounts/{bank_account_id}/ledger-account", put(map_ledger_account))
        .route("/treasury/bank-statements/lines",get(list_statement_lines).post(import_statement_lines))
}

async fn map_ledger_account(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(bank_account_id): Path<Uuid>,
    Json(input): Json<LedgerMappingInput>,
) -> Response {
    let Some(pool) = s.database else { return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable") };
    let p = match domain::authorize(&h, &pool, "treasury.bank_accounts.map_ledger").await {
        Ok(v) => v, Err(c) => return error(c, "authorization failed"),
    };
    let idem = match key(&h) { Ok(v) => v, Err(c) => return error(c, "valid Idempotency-Key required") };
    let mut tx = match begin(&pool, p.tenant_id).await { Ok(v) => v, Err(c) => return error(c, "database unavailable") };
    let p = match domain::authorize_in_transaction(&h, &mut tx, "treasury.bank_accounts.map_ledger").await {
        Ok(v) => v, Err(c) => return error(c, "authorization failed"),
    };
    let request = json!({"bank_account_id":bank_account_id,"ledger_account_id":input.ledger_account_id});
    let claim = match domain::claim_idempotency(&mut tx, p.tenant_id, idem, &request).await {
        Ok(v) => v, Err(c) => return error(c, "idempotency conflict"),
    };
    if let IdempotencyResult::Replay(status, body) = claim {
        return (StatusCode::from_u16(status).unwrap_or(StatusCode::OK), Json(body)).into_response();
    }
    let IdempotencyResult::New(iid) = claim else { unreachable!() };
    let account = sqlx::query("SELECT account_type,is_active FROM accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE")
        .bind(p.tenant_id).bind(input.ledger_account_id).fetch_optional(&mut *tx).await;
    if !matches!(account, Ok(Some(ref row)) if row.get::<String,_>("account_type")=="ASSET" && row.get::<bool,_>("is_active")) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "mapped ledger account must be an active tenant-local ASSET account");
    }
    let updated = sqlx::query("UPDATE bank_accounts SET ledger_account_id=$3 WHERE tenant_id=$1 AND id=$2 AND is_active=true")
        .bind(p.tenant_id).bind(bank_account_id).bind(input.ledger_account_id).execute(&mut *tx).await;
    if !matches!(updated, Ok(ref result) if result.rows_affected()==1) {
        return error(StatusCode::NOT_FOUND, "active bank account not found");
    }
    let body = json!({"bank_account_id":bank_account_id,"ledger_account_id":input.ledger_account_id});
    if domain::audit(&mut tx,p.tenant_id,p.user_id,"bank_account.ledger_mapped","bank_account",bank_account_id,body.clone()).await.is_err()
        || domain::complete_idempotency(&mut tx,iid,200,body.clone()).await.is_err() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "audit/idempotency write failed");
    }
    if tx.commit().await.is_err() { return error(StatusCode::SERVICE_UNAVAILABLE, "database unavailable"); }
    Json(body).into_response()
}

async fn list_accounts(State(s):State<AppState>,h:HeaderMap)->Response{
    let Some(pool)=s.database else{return error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")};
    let p=match domain::authorize(&h,&pool,"treasury.bank_accounts.read").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let mut tx=match begin(&pool,p.tenant_id).await{Ok(v)=>v,Err(c)=>return error(c,"database unavailable")};
    let p=match domain::authorize_in_transaction(&h,&mut tx,"treasury.bank_accounts.read").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let rows=sqlx::query("SELECT id,code,name,bank_name,account_reference,currency,is_active FROM bank_accounts WHERE tenant_id=$1 ORDER BY code LIMIT 500").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"code":r.get::<String,_>("code"),"name":r.get::<String,_>("name"),"bank_name":r.get::<String,_>("bank_name"),"account_reference":r.get::<String,_>("account_reference"),"currency":r.get::<String,_>("currency"),"is_active":r.get::<bool,_>("is_active")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn create_account(State(s):State<AppState>,h:HeaderMap,Json(input):Json<BankAccountInput>)->Response{
    let Some(pool)=s.database else{return error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")};
    let p=match domain::authorize(&h,&pool,"treasury.bank_accounts.create").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let idem=match key(&h){Ok(v)=>v,Err(c)=>return error(c,"valid Idempotency-Key required")};
    let currency=input.currency.as_deref().unwrap_or("MMK").to_uppercase();
    if input.code.trim().is_empty()||input.name.trim().is_empty()||input.bank_name.trim().is_empty()||input.account_reference.trim().is_empty()||currency.len()!=3||!currency.bytes().all(|b|b.is_ascii_uppercase()){
        return error(StatusCode::BAD_REQUEST,"bank account fields and a three-letter currency are required");
    }
    let request=match serde_json::to_value(&input){Ok(v)=>v,Err(_)=>return error(StatusCode::BAD_REQUEST,"invalid request")};
    let mut tx=match begin(&pool,p.tenant_id).await{Ok(v)=>v,Err(c)=>return error(c,"database unavailable")};
    let p=match domain::authorize_in_transaction(&h,&mut tx,"treasury.bank_accounts.create").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let claim=match domain::claim_idempotency(&mut tx,p.tenant_id,idem,&request).await{Ok(v)=>v,Err(c)=>return error(c,"idempotency conflict")};
    if let IdempotencyResult::Replay(status,body)=claim{return (StatusCode::from_u16(status).unwrap_or(StatusCode::OK),Json(body)).into_response();}
    let IdempotencyResult::New(iid)=claim else{unreachable!()};
    let id=Uuid::new_v4();
    if sqlx::query("INSERT INTO bank_accounts(id,tenant_id,code,name,bank_name,account_reference,currency) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(id).bind(p.tenant_id).bind(input.code.trim()).bind(input.name.trim()).bind(input.bank_name.trim()).bind(input.account_reference.trim()).bind(&currency).execute(&mut *tx).await.is_err(){return error(StatusCode::CONFLICT,"bank account code or data violates tenant constraints");}
    let body=json!({"id":id,"code":input.code.trim(),"name":input.name.trim(),"currency":currency});
    if domain::audit(&mut tx,p.tenant_id,p.user_id,"bank_account.created","bank_account",id,body.clone()).await.is_err()||domain::complete_idempotency(&mut tx,iid,201,body.clone()).await.is_err(){return error(StatusCode::SERVICE_UNAVAILABLE,"audit/idempotency write failed");}
    if tx.commit().await.is_err(){return error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable");}
    (StatusCode::CREATED,Json(body)).into_response()
}
async fn list_statement_lines(State(s):State<AppState>,h:HeaderMap)->Response{
    let Some(pool)=s.database else{return error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")};
    let p=match domain::authorize(&h,&pool,"treasury.bank_statements.read").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let mut tx=match begin(&pool,p.tenant_id).await{Ok(v)=>v,Err(c)=>return error(c,"database unavailable")};
    let p=match domain::authorize_in_transaction(&h,&mut tx,"treasury.bank_statements.read").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let rows=sqlx::query("SELECT id,bank_account_id,external_reference,transaction_date::text,description,amount::text,currency,reconciled FROM bank_statement_lines WHERE tenant_id=$1 ORDER BY transaction_date DESC LIMIT 1000").bind(p.tenant_id).fetch_all(&mut *tx).await;
    match rows{Ok(rows)=>Json(Value::Array(rows.iter().map(|r|json!({"id":r.get::<Uuid,_>("id"),"bank_account_id":r.get::<Uuid,_>("bank_account_id"),"external_reference":r.get::<String,_>("external_reference"),"transaction_date":r.get::<String,_>("transaction_date"),"description":r.get::<String,_>("description"),"amount":r.get::<String,_>("amount"),"currency":r.get::<String,_>("currency"),"reconciled":r.get::<bool,_>("reconciled")})).collect())).into_response(),Err(_)=>error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")}
}
async fn import_statement_lines(State(s):State<AppState>,h:HeaderMap,Json(input):Json<StatementImportInput>)->Response{
    let Some(pool)=s.database else{return error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable")};
    let p=match domain::authorize(&h,&pool,"treasury.bank_statements.create").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let idem=match key(&h){Ok(v)=>v,Err(c)=>return error(c,"valid Idempotency-Key required")};
    if input.lines.is_empty()||input.lines.len()>1000||input.lines.iter().any(|l|l.external_reference.trim().is_empty()||l.external_reference.len()>120||!money(&l.amount,true)||l.currency.len()!=3||!l.currency.bytes().all(|b|b.is_ascii_uppercase())){
        return error(StatusCode::BAD_REQUEST,"statement import requires 1..=1000 valid unique-reference non-zero amount lines");
    }
    let request=match serde_json::to_value(&input){Ok(v)=>v,Err(_)=>return error(StatusCode::BAD_REQUEST,"invalid request")};
    let mut tx=match begin(&pool,p.tenant_id).await{Ok(v)=>v,Err(c)=>return error(c,"database unavailable")};
    let p=match domain::authorize_in_transaction(&h,&mut tx,"treasury.bank_statements.create").await{Ok(v)=>v,Err(c)=>return error(c,"authorization failed")};
    let active=sqlx::query_scalar::<_,bool>("SELECT is_active FROM bank_accounts WHERE tenant_id=$1 AND id=$2 FOR UPDATE").bind(p.tenant_id).bind(input.bank_account_id).fetch_optional(&mut *tx).await;
    if !matches!(active,Ok(Some(true))){return error(StatusCode::CONFLICT,"active bank account not found in this tenant");}
    let claim=match domain::claim_idempotency(&mut tx,p.tenant_id,idem,&request).await{Ok(v)=>v,Err(c)=>return error(c,"idempotency conflict")};
    if let IdempotencyResult::Replay(status,body)=claim{return (StatusCode::from_u16(status).unwrap_or(StatusCode::OK),Json(body)).into_response();}
    let IdempotencyResult::New(iid)=claim else{unreachable!()};
    let mut ids=Vec::with_capacity(input.lines.len());
    for line in &input.lines{
        let id=Uuid::new_v4();
        if sqlx::query("INSERT INTO bank_statement_lines(id,tenant_id,bank_account_id,external_reference,transaction_date,description,amount,currency) VALUES($1,$2,$3,$4,$5::date,$6,$7::numeric,$8)")
            .bind(id).bind(p.tenant_id).bind(input.bank_account_id).bind(line.external_reference.trim()).bind(&line.transaction_date).bind(line.description.as_deref().unwrap_or("")).bind(&line.amount).bind(&line.currency).execute(&mut *tx).await.is_err(){
            return error(StatusCode::CONFLICT,"statement line duplicate reference or invalid date, amount or currency");
        }
        ids.push(id);
    }
    let body=json!({"bank_account_id":input.bank_account_id,"imported_count":ids.len(),"line_ids":ids});
    if domain::audit(&mut tx,p.tenant_id,p.user_id,"bank_statement.imported","bank_account",input.bank_account_id,body.clone()).await.is_err()||domain::complete_idempotency(&mut tx,iid,201,body.clone()).await.is_err(){return error(StatusCode::SERVICE_UNAVAILABLE,"audit/idempotency write failed");}
    if tx.commit().await.is_err(){return error(StatusCode::SERVICE_UNAVAILABLE,"database unavailable");}
    (StatusCode::CREATED,Json(body)).into_response()
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bank_amount_parser_accepts_signed_nonzero_decimal_values() {
        assert!(money("-125.50", true));
        assert!(money("125.50", true));
        assert!(!money("0.00", true));
        assert!(!money("-0", true));
        assert!(!money("1.00000", true));
        assert!(!money("-1", false));
    }
}
