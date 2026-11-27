//! 媒体任务同步（自 ai-server 拆出）：音乐生成与 Midjourney 绘图的待同步
//! 任务轮询。数据库是事实源——`spawn_music_sync`/`spawn_sync` 每 10s 全量
//! 扫描 status=10 的在途任务；`sync_pending_music`/`sync_pending` 同时作为
//! ai-server HTTP poll handler 的同步入口（精确同步指定 id）。
//!
//! 只依赖 pool/factory/AppError/BindIn/sqlx/tokio/chrono/serde_json，
//! 无 axum/AiState——handler 全部留在 ai-server。

use rustset_ai_api::MediaResponse;
use rustset_framework_database::{BindIn, DbPool, expand_in_placeholders};
use rustset_framework_web::AppError;
use serde_json::{Value, json};
use sqlx::Row;

use crate::AiModelFactory;

// ==================== 音乐生成同步 ====================

/// 常驻轮询音乐生成任务（10s 间隔）；无 tokio runtime 时静默跳过。
pub fn spawn_music_sync(pool: DbPool, factory: AiModelFactory) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
        loop {
            interval.tick().await;
            let _ = sync_pending_music(&pool, &factory, None).await;
        }
    });
}

pub fn text_at<'a>(v: &'a Value, paths: &[&str]) -> Option<&'a str> {
    paths
        .iter()
        .find_map(|p| v.pointer(p).and_then(Value::as_str))
}

async fn sync_one_music(
    pool: &DbPool,
    factory: &AiModelFactory,
    id: i64,
    model_id: i64,
    task_id: &str,
    poll_count: i32,
) -> Result<(), AppError> {
    let response = factory.poll_music(model_id, task_id).await;
    let time = now();
    match response {
        Ok(result) => {
            let raw = &result.raw;
            let state = text_at(raw, &["/status", "/state", "/data/status", "/data/state"])
                .unwrap_or("pending")
                .to_ascii_lowercase();
            let audio = if result.url.is_empty() {
                text_at(
                    raw,
                    &[
                        "/audio_url",
                        "/audioUrl",
                        "/data/audio_url",
                        "/data/audioUrl",
                    ],
                )
                .unwrap_or("")
                .to_string()
            } else {
                result.url
            };
            let video = text_at(
                raw,
                &[
                    "/video_url",
                    "/videoUrl",
                    "/data/video_url",
                    "/data/videoUrl",
                ],
            )
            .unwrap_or("");
            let image = text_at(
                raw,
                &[
                    "/image_url",
                    "/imageUrl",
                    "/data/image_url",
                    "/data/imageUrl",
                ],
            )
            .unwrap_or("");
            let duration = raw
                .get("duration")
                .or_else(|| raw.pointer("/data/duration"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let failed = matches!(
                state.as_str(),
                "failed" | "error" | "cancelled" | "canceled"
            );
            let success = !audio.is_empty()
                || matches!(
                    state.as_str(),
                    "success" | "completed" | "complete" | "finished"
                );
            let status = if failed {
                30
            } else if success {
                20
            } else {
                10
            };
            let error = if failed {
                text_at(
                    raw,
                    &["/error", "/error_message", "/message", "/data/error"],
                )
                .unwrap_or("音乐生成失败")
            } else {
                ""
            };
            sqlx::query("UPDATE ai.music SET status=$2,audio_url=COALESCE(NULLIF($3,''),audio_url),video_url=COALESCE(NULLIF($4,''),video_url),image_url=COALESCE(NULLIF($5,''),image_url),duration=CASE WHEN $6>0 THEN $6 ELSE duration END,error_message=NULLIF($7,''),poll_count=poll_count+1,last_poll_time=$8,finish_time=CASE WHEN $2 IN(20,30) THEN $8 ELSE finish_time END WHERE id=$1").bind(id).bind(status).bind(audio).bind(video).bind(image).bind(duration).bind(error).bind(time).execute(pool).await.map_err(|_|AppError::internal("同步音乐任务失败"))?;
        }
        Err(error) => {
            let attempts = poll_count + 1;
            let terminal = attempts >= 720;
            sqlx::query("UPDATE ai.music SET poll_count=$2,last_poll_time=$3,status=CASE WHEN $4 THEN 30 ELSE status END,error_message=$5,finish_time=CASE WHEN $4 THEN $3 ELSE finish_time END WHERE id=$1").bind(id).bind(attempts).bind(time).bind(terminal).bind(format!("{error:?}")).execute(pool).await.map_err(|_|AppError::internal("同步音乐任务失败"))?;
        }
    }
    Ok(())
}

/// 同步待完成音乐任务（ids 为空切片时无匹配；None 时全量扫描）。
pub async fn sync_pending_music(
    pool: &DbPool,
    factory: &AiModelFactory,
    ids: Option<&[i64]>,
) -> Result<Vec<i64>, AppError> {
    // Portable replacement for `($1::bigint[] IS NULL OR id=ANY($1))`; an
    // empty slice keeps `id = ANY('{}')` semantics (matches nothing).
    let (id_filter, bind_ids) = match ids {
        None => (String::new(), None),
        Some([]) => (" AND id IN (NULL)".to_owned(), None),
        Some(list) => (
            format!(" AND id IN ({})", expand_in_placeholders(list, 1)),
            Some(list),
        ),
    };
    let mut query = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id,model_id,task_id,poll_count FROM ai.music WHERE status=10 AND task_id IS NOT NULL{id_filter} ORDER BY coalesce(last_poll_time,0) LIMIT 50"
    )));
    if let Some(list) = bind_ids {
        query = query.bind_in(list);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("读取待同步音乐失败"))?;
    let mut synced = Vec::new();
    for row in rows {
        let id = row.get("id");
        sync_one_music(
            pool,
            factory,
            id,
            row.get("model_id"),
            row.get("task_id"),
            row.get("poll_count"),
        )
        .await?;
        synced.push(id)
    }
    Ok(synced)
}

// ==================== Midjourney 同步 ====================

/// 常驻轮询 Midjourney 任务（10s 间隔）；无 tokio runtime 时静默跳过。
pub fn spawn_sync(pool: DbPool, factory: AiModelFactory) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
        loop {
            interval.tick().await;
            let _ = sync_pending(&pool, &factory, None).await;
        }
    });
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn new_id() -> i64 {
    chrono::Utc::now().timestamp_micros()
}
fn task_status(value: &Value, has_url: bool) -> i32 {
    let state = text_at(value, &["/status", "/state", "/data/status", "/data/state"])
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        state.as_str(),
        "failure" | "failed" | "error" | "cancelled" | "canceled"
    ) {
        30
    } else if has_url
        || matches!(
            state.as_str(),
            "success" | "completed" | "complete" | "finished" | "done"
        )
    {
        20
    } else {
        10
    }
}
fn buttons(value: &Value) -> Value {
    value
        .get("buttons")
        .or_else(|| value.pointer("/data/buttons"))
        .cloned()
        .unwrap_or_else(|| json!([]))
}

/// 提交/动作落库共用：成功写 pic_url/task_id/buttons（无 url 保持 10 在途，
/// 等轮询补全），失败置 30 并保留错误后透传。
pub async fn finish_submission(
    pool: &DbPool,
    id: i64,
    result: Result<MediaResponse, AppError>,
) -> Result<(), AppError> {
    match result {
        Ok(result) => {
            let status = if result.url.is_empty() { 10 } else { 20 };
            sqlx::query("UPDATE ai.images SET status=$2,pic_url=NULLIF($3,''),task_id=$4,buttons=$5,finish_time=CASE WHEN $2=20 THEN $6 END WHERE id=$1")
                .bind(id).bind(status).bind(result.url).bind(result.task_id).bind(buttons(&result.raw)).bind(now()).execute(pool).await
                .map_err(|_| AppError::internal("保存 Midjourney 任务失败"))?;
            Ok(())
        }
        Err(error) => {
            sqlx::query(
                "UPDATE ai.images SET status=30,error_message=$2,finish_time=$3 WHERE id=$1",
            )
            .bind(id)
            .bind(format!("{error:?}"))
            .bind(now())
            .execute(pool)
            .await
            .ok();
            Err(error)
        }
    }
}

/// 同步待完成 Midjourney 任务（ids 为空切片时无匹配；None 时全量扫描）。
pub async fn sync_pending(
    pool: &DbPool,
    factory: &AiModelFactory,
    ids: Option<&[i64]>,
) -> Result<Vec<i64>, AppError> {
    // Portable replacement for `($1::bigint[] IS NULL OR id=ANY($1))`; an
    // empty slice keeps `id = ANY('{}')` semantics (matches nothing) via the
    // never-matching `IN (NULL)`.
    let (id_filter, bind_ids) = match ids {
        None => (String::new(), None),
        Some([]) => (" AND id IN (NULL)".to_owned(), None),
        Some(list) => (
            format!(" AND id IN ({})", expand_in_placeholders(list, 1)),
            Some(list),
        ),
    };
    let mut query = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id,model_id,task_id,poll_count FROM ai.images WHERE status=10 AND task_id IS NOT NULL AND platform='Midjourney'{id_filter} ORDER BY COALESCE(last_poll_time,0) LIMIT 50"
    )));
    if let Some(list) = bind_ids {
        query = query.bind_in(list);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("读取 Midjourney 待同步任务失败"))?;
    let mut synced = Vec::new();
    for row in rows {
        let id: i64 = row.get("id");
        let result = factory
            .poll_midjourney(row.get("model_id"), row.get("task_id"))
            .await;
        let time = now();
        match result {
            Ok(result) => {
                let status = task_status(&result.raw, !result.url.is_empty());
                let error = if status == 30 {
                    text_at(
                        &result.raw,
                        &["/error", "/failReason", "/message", "/data/error"],
                    )
                    .unwrap_or("Midjourney 生成失败")
                } else {
                    ""
                };
                sqlx::query("UPDATE ai.images SET status=$2,pic_url=COALESCE(NULLIF($3,''),pic_url),buttons=$4,error_message=NULLIF($5,''),poll_count=poll_count+1,last_poll_time=$6,finish_time=CASE WHEN $2 IN(20,30) THEN $6 ELSE finish_time END WHERE id=$1")
                    .bind(id).bind(status).bind(result.url).bind(buttons(&result.raw)).bind(error).bind(time).execute(pool).await
                    .map_err(|_| AppError::internal("同步 Midjourney 任务失败"))?;
            }
            Err(error) => {
                let attempts = row.get::<i32, _>("poll_count") + 1;
                let terminal = attempts >= 720;
                sqlx::query("UPDATE ai.images SET poll_count=$2,last_poll_time=$3,status=CASE WHEN $4 THEN 30 ELSE status END,error_message=$5,finish_time=CASE WHEN $4 THEN $3 ELSE finish_time END WHERE id=$1")
                    .bind(id).bind(attempts).bind(time).bind(terminal).bind(format!("{error:?}")).execute(pool).await
                    .map_err(|_| AppError::internal("同步 Midjourney 任务失败"))?;
            }
        }
        synced.push(id);
    }
    Ok(synced)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_terminal_states() {
        assert_eq!(task_status(&json!({"status":"SUCCESS"}), false), 20);
        assert_eq!(task_status(&json!({"state":"FAILURE"}), false), 30);
        assert_eq!(task_status(&json!({"status":"IN_PROGRESS"}), false), 10);
        assert_eq!(task_status(&json!({}), true), 20);
    }
    #[test]
    fn reads_nested_buttons() {
        assert_eq!(
            buttons(&json!({"data":{"buttons":[{"customId":"U1"}]}}))[0]["customId"],
            "U1"
        );
    }
}
