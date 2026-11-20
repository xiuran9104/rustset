//! RAG 检索核心（库入口，供聊天编排与 infra-server 流程引擎复用）。
//!
//! 只依赖 DbPool + AiModelFactory——不构造 AiState（AiState::new 会 spawn
//! media/midjourney 后台轮询任务，供每请求/每步骤调用会泄漏）。

use crate::vector;
use rustset_ai_api::EmbeddingRequest;
use rustset_framework_database::{BindIn, expand_in_placeholders};
use rustset_framework_web::AppError;
use serde_json::{Value, json};
use sqlx::Row;

/// 检索核心：按知识库逐个做 embedding + 余弦相似度过滤排序，并回填检索计数。
pub async fn retrieve_with(
    pool: &rustset_framework_database::DbPool,
    factory: &crate::factory::AiModelFactory,
    knowledge_ids: &[i64],
    content: &str,
) -> Result<Vec<Value>, AppError> {
    let pool = pool;
    let factory = factory;
    let mut matches = Vec::new();
    for knowledge_id in knowledge_ids {
        let base = sqlx::query("SELECT embedding_model_id,top_k,similarity_threshold FROM ai.knowledge_bases WHERE id=$1")
            .bind(knowledge_id).fetch_optional(pool).await
            .map_err(|_| AppError::internal("读取知识库失败"))?
            .ok_or_else(|| AppError::not_found("知识库不存在"))?;
        let query = factory
            .embedding(
                base.get("embedding_model_id"),
                EmbeddingRequest {
                    inputs: vec![content.to_string()],
                },
            )
            .await?
            .embeddings
            .into_iter()
            .next()
            .ok_or_else(|| AppError::bad_request("Embedding 未返回向量"))?;
        let rows = sqlx::query("SELECT s.*,d.name document_name FROM ai.knowledge_segments s JOIN ai.knowledge_documents d ON d.id=s.document_id WHERE s.knowledge_id=$1 AND s.status=1 AND d.status=1 AND s.embedding IS NOT NULL")
            .bind(knowledge_id).fetch_all(pool).await.map_err(|_| AppError::internal("读取知识分段失败"))?;
        let threshold = base.get::<f64, _>("similarity_threshold") as f32;
        let mut scored = rows
            .into_iter()
            .filter_map(|row| {
                let score = vector::cosine(&query, &row.get::<Vec<f32>, _>("embedding"));
                (score >= threshold).then(|| json!({
                "id":row.get::<i64,_>("id"),"documentId":row.get::<i64,_>("document_id"),
                "documentName":row.get::<String,_>("document_name"),"knowledgeId":knowledge_id,
                "content":row.get::<String,_>("content"),"similarity":score
            }))
            })
            .collect::<Vec<_>>();
        scored.sort_by(|a, b| {
            b["similarity"]
                .as_f64()
                .unwrap_or(0.0)
                .total_cmp(&a["similarity"].as_f64().unwrap_or(0.0))
        });
        scored.truncate(base.get::<i32, _>("top_k").max(0) as usize);
        matches.extend(scored);
    }
    matches.sort_by(|a, b| {
        b["similarity"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["similarity"].as_f64().unwrap_or(0.0))
    });
    let ids = matches
        .iter()
        .filter_map(|v| v["id"].as_i64())
        .collect::<Vec<_>>();
    if !ids.is_empty() {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE ai.knowledge_segments SET retrieval_count=retrieval_count+1 WHERE id IN ({})",
            expand_in_placeholders(&ids, 1)
        )))
        .bind_in(&ids)
        .execute(pool)
        .await
        .ok();
    }
    Ok(matches)
}
