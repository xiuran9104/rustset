use crate::AiState;
use aide::axum::ApiRouter;
use aide::axum::routing::post;
use axum::{Json, extract::State};
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_web::AppError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
// 同步/轮询与配套助手已下沉 ai-core（无 HTTP 依赖），handler 留守本文件。
use rustset_ai_core::media_sync::{finish_submission, new_id, now, sync_pending};

pub(crate) fn routes() -> ApiRouter<AiState> {
    ApiRouter::new()
        .api_route("/ai/image/midjourney/imagine", post(imagine))
        .api_route("/ai/image/midjourney/action", post(action))
        .api_route("/ai/image/midjourney/poll", post(poll))
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Imagine {
    prompt: String,
    model_id: i64,
    #[serde(default)]
    base64_array: Vec<String>,
    width: Value,
    height: Value,
    version: Option<String>,
    refer_image_url: Option<String>,
}
fn dimension(value: &Value) -> Result<i32, AppError> {
    value
        .as_i64()
        .map(|v| v as i32)
        .or_else(|| value.as_str().and_then(|v| v.parse().ok()))
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad_request("图片尺寸无效"))
}
async fn imagine(
    user: CurrentUser,
    State(state): State<AiState>,
    Json(input): Json<Imagine>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    if input.prompt.trim().is_empty() {
        return Err(AppError::bad_request("提示词不能为空"));
    }
    let width = dimension(&input.width)?;
    let height = dimension(&input.height)?;
    let config = state.factory.config(input.model_id).await?;
    let id = new_id();
    let options = json!({"model":config.model,"version":input.version,"referImageUrl":input.refer_image_url,"base64Array":input.base64_array});
    sqlx::query("INSERT INTO ai.images(id,user_id,model_id,platform,model,prompt,width,height,status,options,create_time) VALUES($1,$2,$3,$4,$5,$6,$7,$8,10,$9,$10)")
        .bind(id).bind(&user.user_id).bind(input.model_id).bind(&config.platform).bind(&config.model)
        .bind(&input.prompt).bind(width).bind(height).bind(&options).bind(now()).execute(&state.pool).await
        .map_err(|_| AppError::internal("创建 Midjourney 任务失败"))?;
    let result = state.factory.midjourney_imagine(input.model_id, json!({
        "prompt":input.prompt,"base64Array":input.base64_array,"width":width,"height":height,
        "version":input.version,"referImageUrl":input.refer_image_url
    })).await;
    finish_submission(&state.pool, id, result).await?;
    Ok(Json(ApiResponse::new(id)))
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Action {
    id: i64,
    custom_id: String,
}
async fn action(
    user: CurrentUser,
    State(state): State<AiState>,
    Json(input): Json<Action>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    if input.custom_id.trim().is_empty() {
        return Err(AppError::bad_request("Action 按钮标识不能为空"));
    }
    let source = sqlx::query("SELECT * FROM ai.images WHERE id=$1 AND user_id=$2")
        .bind(input.id)
        .bind(&user.user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| AppError::internal("读取 Midjourney 图片失败"))?
        .ok_or_else(|| AppError::not_found("图片不存在"))?;
    if source.get::<i32, _>("status") != 20 {
        return Err(AppError::bad_request("图片尚未生成完成"));
    }
    let task_id = source
        .get::<Option<String>, _>("task_id")
        .ok_or_else(|| AppError::bad_request("源图片缺少任务 ID"))?;
    let model_id = source.get::<i64, _>("model_id");
    let id = new_id();
    sqlx::query("INSERT INTO ai.images(id,user_id,model_id,platform,model,prompt,width,height,status,options,parent_id,action_custom_id,create_time) VALUES($1,$2,$3,$4,$5,$6,$7,$8,10,$9,$10,$11,$12)")
        .bind(id).bind(&user.user_id).bind(model_id).bind(source.get::<String,_>("platform"))
        .bind(source.get::<String,_>("model")).bind(source.get::<String,_>("prompt"))
        .bind(source.get::<i32,_>("width")).bind(source.get::<i32,_>("height"))
        .bind(source.get::<Value,_>("options")).bind(input.id).bind(&input.custom_id).bind(now())
        .execute(&state.pool).await.map_err(|_| AppError::internal("创建 Midjourney Action 任务失败"))?;
    let result = state
        .factory
        .midjourney_action(
            model_id,
            json!({"taskId":task_id,"customId":input.custom_id}),
        )
        .await;
    finish_submission(&state.pool, id, result).await?;
    Ok(Json(ApiResponse::new(id)))
}

#[derive(Deserialize, JsonSchema)]
struct Poll {
    #[serde(default)]
    ids: Vec<i64>,
}
async fn poll(
    _user: CurrentUser,
    State(state): State<AiState>,
    Json(input): Json<Poll>,
) -> Result<Json<ApiResponse<Vec<i64>>>, AppError> {
    let ids = if input.ids.is_empty() {
        None
    } else {
        Some(input.ids.as_slice())
    };
    Ok(Json(ApiResponse::new(
        sync_pending(&state.pool, &state.factory, ids).await?,
    )))
}
