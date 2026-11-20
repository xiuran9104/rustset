use rustset_ai_api::ModelConfig;
use rustset_framework_database::DbPool;
use rustset_framework_web::AppError;
use sqlx::Row;

pub fn normalize_type(value: &str) -> Option<&'static str> {
    match value {
        "1" | "chat" => Some("chat"),
        "2" | "image" => Some("image"),
        "3" | "speech" => Some("speech"),
        "4" | "video" => Some("video"),
        "5" | "embedding" => Some("embedding"),
        "6" | "rerank" => Some("rerank"),
        "transcription" => Some("transcription"),
        "music" => Some("music"),
        _ => None,
    }
}

/// 启用中的模型列表（HTTP 处理器与 mcp-server 工具共用）。
/// 注意：返回值含 api_key 明文，仅供服务端使用；对外输出前必须过滤。
pub async fn enabled_models(
    pool: &DbPool,
    type_filter_raw: Option<&str>,
) -> Result<Vec<ModelConfig>, AppError> {
    let type_filter = type_filter_raw.and_then(normalize_type);
    let rows = sqlx::query("SELECT id,name,key,platform,type,model,api_key,url,status,config FROM ai.model_configs WHERE status=0 AND ($1::text IS NULL OR type=$1) ORDER BY name,id")
        .bind(type_filter)
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to list AI models"))?;
    Ok(rows.into_iter().map(row_model).collect())
}

pub fn row_model(row: sqlx::postgres::PgRow) -> ModelConfig {
    ModelConfig {
        id: row.get("id"),
        name: row.get("name"),
        key: row.get("key"),
        platform: row.get("platform"),
        type_: row.get("type"),
        model: row.get("model"),
        api_key: row.get("api_key"),
        url: row.get("url"),
        status: row.get("status"),
        config: row.get("config"),
    }
}
