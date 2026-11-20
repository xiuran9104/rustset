use rustset_ai_core::tools::execute;
use crate::{AiState, require};
use aide::axum::ApiRouter;
use aide::axum::routing::{delete, get, post, put};
use axum::{
    Json,
    extract::{Query, State},
};
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_web::AppError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

pub fn routes() -> ApiRouter<AiState> {
    ApiRouter::new()
        .api_route("/ai/tool/page", get(page))
        .api_route("/ai/tool/simple-list", get(simple_list))
        .api_route("/ai/tool/get", get(get_one))
        .api_route("/ai/tool/create", post(create))
        .api_route("/ai/tool/update", put(update))
        .api_route("/ai/tool/delete", delete(remove))
        .api_route("/ai/tool/test", post(test_run))
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct TestRun {
    name: String,
    arguments: Option<Value>,
}

/// 试运行工具（内置或 MCP 均可）：管理员在工具页直接验证执行链路。
/// 域逻辑在 rustset-ai-core::tools（HTTP 处理器与流程引擎 Agent 节点共用）。
async fn test_run(
    u: CurrentUser,
    State(s): State<AiState>,
    Json(v): Json<TestRun>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&u, "ai:tool:update")?;
    let args = v.arguments.unwrap_or_else(|| json!({}));
    match execute(&s.pool, &u, &v.name, &args).await {
        Ok(output) => Ok(Json(ApiResponse::new(json!({ "ok": true, "output": output })))),
        Err(error) => Ok(Json(ApiResponse::new(json!({ "ok": false, "error": error })))),
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct PageQuery {
    page_no: Option<i64>,
    page_size: Option<i64>,
    name: Option<String>,
    status: Option<i32>,
}
#[derive(Deserialize, JsonSchema)]
struct Id {
    id: i64,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Save {
    id: Option<i64>,
    name: String,
    description: Option<String>,
    status: Option<i32>,
    input_schema: Option<Value>,
    executor: Option<Value>,
}
fn value(r: sqlx::postgres::PgRow) -> Value {
    json!({"id":r.get::<i64,_>("id"),"name":r.get::<String,_>("name"),"description":r.get::<String,_>("description"),"status":r.get::<i32,_>("status"),"inputSchema":r.get::<Value,_>("input_schema"),"executor":r.get::<Value,_>("executor"),"createTime":r.get::<i64,_>("create_time")})
}
async fn page(
    u: CurrentUser,
    State(s): State<AiState>,
    Query(q): Query<PageQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&u, "ai:tool:query")?;
    let p = q.page_no.unwrap_or(1).max(1);
    let n = q.page_size.unwrap_or(10).clamp(1, 200);
    let rows=sqlx::query("SELECT * FROM ai.tools WHERE ($1::text IS NULL OR UPPER(name) LIKE UPPER('%'||$1||'%')) AND ($2::int IS NULL OR status=$2) ORDER BY id DESC LIMIT $3 OFFSET $4").bind(&q.name).bind(q.status).bind(n).bind((p-1)*n).fetch_all(&s.pool).await.map_err(|_|AppError::internal("读取工具失败"))?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM ai.tools WHERE ($1::text IS NULL OR UPPER(name) LIKE UPPER('%'||$1||'%')) AND ($2::int IS NULL OR status=$2)").bind(&q.name).bind(q.status).fetch_one(&s.pool).await.map_err(|_|AppError::internal("读取工具失败"))?;
    Ok(Json(ApiResponse::new(
        json!({"list":rows.into_iter().map(value).collect::<Vec<_>>(),"total":total}),
    )))
}
async fn simple_list(
    u: CurrentUser,
    State(s): State<AiState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&u, "ai:tool:query")?;
    let rows = sqlx::query("SELECT * FROM ai.tools WHERE status=1 ORDER BY name")
        .fetch_all(&s.pool)
        .await
        .map_err(|_| AppError::internal("读取工具失败"))?;
    Ok(Json(ApiResponse::new(
        rows.into_iter().map(value).collect(),
    )))
}
async fn get_one(
    u: CurrentUser,
    State(s): State<AiState>,
    Query(q): Query<Id>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&u, "ai:tool:query")?;
    let r = sqlx::query("SELECT * FROM ai.tools WHERE id=$1")
        .bind(q.id)
        .fetch_optional(&s.pool)
        .await
        .map_err(|_| AppError::internal("读取工具失败"))?
        .ok_or_else(|| AppError::not_found("工具不存在"))?;
    Ok(Json(ApiResponse::new(value(r))))
}
fn validate(v: &Save) -> Result<(), AppError> {
    if v.name.is_empty()
        || !v
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Err(AppError::bad_request("工具名只能包含字母、数字和下划线"))
    } else {
        Ok(())
    }
}
async fn create(
    u: CurrentUser,
    State(s): State<AiState>,
    Json(v): Json<Save>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    require(&u, "ai:tool:create")?;
    validate(&v)?;
    let id = chrono::Utc::now().timestamp_micros();
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query("INSERT INTO ai.tools(id,name,description,status,input_schema,executor,create_time,update_time)VALUES($1,$2,$3,$4,$5,$6,$7,$7)").bind(id).bind(v.name).bind(v.description.unwrap_or_default()).bind(v.status.unwrap_or(1)).bind(v.input_schema.unwrap_or_else(||json!({"type":"object","properties":{}}))).bind(v.executor.unwrap_or_else(||json!({"kind":"builtin"}))).bind(now).execute(&s.pool).await.map_err(|e|AppError::bad_request(format!("创建工具失败: {e}")))?;
    Ok(Json(ApiResponse::new(id)))
}
async fn update(
    u: CurrentUser,
    State(s): State<AiState>,
    Json(v): Json<Save>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    require(&u, "ai:tool:update")?;
    validate(&v)?;
    let id =
        v.id.ok_or_else(|| AppError::bad_request("id is required"))?;
    let r=sqlx::query("UPDATE ai.tools SET name=$2,description=$3,status=$4,input_schema=COALESCE($5,input_schema),executor=COALESCE($6,executor),update_time=$7 WHERE id=$1").bind(id).bind(v.name).bind(v.description.unwrap_or_default()).bind(v.status.unwrap_or(1)).bind(v.input_schema).bind(v.executor).bind(chrono::Utc::now().timestamp_millis()).execute(&s.pool).await.map_err(|_|AppError::internal("更新工具失败"))?;
    Ok(Json(ApiResponse::new(r.rows_affected() > 0)))
}
async fn remove(
    u: CurrentUser,
    State(s): State<AiState>,
    Query(q): Query<Id>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    require(&u, "ai:tool:delete")?;
    // Column-level array membership (PG-family dialect branch; the Dameng
    // adapter translates array columns to TEXT and rewrites this predicate).
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM ai.chat_conversations WHERE $1=ANY(tool_ids))",
    )
    .bind(q.id)
    .fetch_one(&s.pool)
    .await
    .map_err(|_| AppError::internal("检查工具引用失败"))?;
    if used {
        return Err(AppError::bad_request("工具正在被对话使用"));
    }
    let r = sqlx::query("DELETE FROM ai.tools WHERE id=$1")
        .bind(q.id)
        .execute(&s.pool)
        .await
        .map_err(|_| AppError::internal("删除工具失败"))?;
    Ok(Json(ApiResponse::new(r.rows_affected() > 0)))
}
