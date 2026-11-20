use aide::axum::ApiRouter;
use aide::axum::routing::{delete, get, post, put};
use axum::{
    Json,
    body::Body,
    extract::{Query, State},
    http::{Response, header},
};
use futures_util::stream;
use rustset_ai_core::chat::{SendRequest, dispatch_send, generate, load_request};
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_web::AppError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use tokio::sync::mpsc;

use crate::{AiState, require};

pub fn routes() -> ApiRouter<AiState> {
    ApiRouter::new()
        .api_route("/ai/chat/conversation/create-my", post(create_conversation))
        .api_route("/ai/chat/conversation/update-my", put(update_conversation))
        .api_route("/ai/chat/conversation/my-list", get(my_conversations))
        .api_route("/ai/chat/conversation/get-my", get(get_conversation))
        .api_route(
            "/ai/chat/conversation/delete-my",
            delete(delete_conversation),
        )
        .api_route(
            "/ai/chat/conversation/delete-by-unpinned",
            delete(delete_unpinned),
        )
        .api_route("/ai/chat/conversation/page", get(conversation_page))
        .api_route(
            "/ai/chat/conversation/delete-by-admin",
            delete(delete_conversation_admin),
        )
        .api_route("/ai/chat/message/list-by-conversation-id", get(messages))
        .api_route("/ai/chat/message/send", post(send))
        .api_route("/ai/chat/message/send-stream", post(send_stream))
        .api_route("/ai/chat/message/delete", delete(delete_message))
        .api_route(
            "/ai/chat/message/delete-by-conversation-id",
            delete(delete_messages),
        )
        .api_route("/ai/chat/message/page", get(message_page))
        .api_route(
            "/ai/chat/message/delete-by-admin",
            delete(delete_message_admin),
        )
}

fn id() -> i64 {
    chrono::Utc::now().timestamp_micros()
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SaveConversation {
    id: Option<i64>,
    title: Option<String>,
    pinned: Option<bool>,
    role_id: Option<i64>,
    model_id: Option<i64>,
    temperature: Option<f64>,
    max_tokens: Option<i32>,
    max_contexts: Option<i32>,
    system_message: Option<String>,
    #[serde(default)]
    tool_ids: Vec<i64>,
    #[serde(default)]
    knowledge_ids: Vec<i64>,
}
#[derive(Deserialize, JsonSchema)]
struct Id {
    id: i64,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ConversationId {
    conversation_id: i64,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct PageQuery {
    page_no: Option<i64>,
    page_size: Option<i64>,
    user_id: Option<String>,
    title: Option<String>,
    conversation_id: Option<i64>,
}

async fn create_conversation(
    user: CurrentUser,
    State(state): State<AiState>,
    Json(v): Json<SaveConversation>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    let id = id();
    let time = now();
    let role = if let Some(role_id) = v.role_id {
        sqlx::query("SELECT model_id,name,system_message,knowledge_ids,tool_ids FROM ai.chat_roles WHERE id=$1 AND status=1 AND (public_status=true OR user_id=$2)")
            .bind(role_id).bind(&user.user_id).fetch_optional(&state.pool).await
            .map_err(|_|AppError::internal("读取聊天角色失败"))?
    } else {
        None
    };
    if v.role_id.is_some() && role.is_none() {
        return Err(AppError::not_found("聊天角色不存在或不可用"));
    }
    let model_id = match v
        .model_id
        .or_else(|| role.as_ref().map(|r| r.get("model_id")))
    {
        Some(id) => id,
        None => sqlx::query_scalar(
            "SELECT id FROM ai.model_configs WHERE type='chat' AND status=0 ORDER BY id LIMIT 1",
        )
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| AppError::internal("读取聊天模型失败"))?
        .ok_or_else(|| AppError::bad_request("请先配置启用的聊天模型"))?,
    };
    let title = v
        .title
        .filter(|x| !x.trim().is_empty())
        .or_else(|| role.as_ref().map(|r| r.get("name")))
        .unwrap_or_else(|| "新对话".into());
    let system_message = v.system_message.or_else(|| {
        role.as_ref()
            .map(|r| r.get::<String, _>("system_message"))
            .filter(|x| !x.is_empty())
    });
    let tool_ids = if v.tool_ids.is_empty() {
        role.as_ref().map(|r| r.get("tool_ids")).unwrap_or_default()
    } else {
        v.tool_ids
    };
    let knowledge_ids = if v.knowledge_ids.is_empty() {
        role.as_ref()
            .map(|r| r.get("knowledge_ids"))
            .unwrap_or_default()
    } else {
        v.knowledge_ids
    };
    sqlx::query("INSERT INTO ai.chat_conversations(id,user_id,title,pinned,role_id,model_id,temperature,max_tokens,max_contexts,system_message,tool_ids,knowledge_ids,create_time,update_time) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$13)").bind(id).bind(&user.user_id).bind(title).bind(v.pinned.unwrap_or(false)).bind(v.role_id).bind(model_id).bind(v.temperature.unwrap_or(0.7)).bind(v.max_tokens.unwrap_or(4096)).bind(v.max_contexts.unwrap_or(20)).bind(system_message).bind(tool_ids).bind(knowledge_ids).bind(time).execute(&state.pool).await.map_err(|e|AppError::bad_request(format!("创建对话失败: {e}")))?;
    Ok(Json(ApiResponse::new(id)))
}
async fn update_conversation(
    user: CurrentUser,
    State(state): State<AiState>,
    Json(v): Json<SaveConversation>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    let id =
        v.id.ok_or_else(|| AppError::bad_request("id is required"))?;
    let result=sqlx::query("UPDATE ai.chat_conversations SET title=COALESCE($3,title),pinned=COALESCE($4,pinned),role_id=COALESCE($5,role_id),model_id=COALESCE($6,model_id),temperature=COALESCE($7,temperature),max_tokens=COALESCE($8,max_tokens),max_contexts=COALESCE($9,max_contexts),system_message=COALESCE($10,system_message),tool_ids=CASE WHEN cardinality($11::bigint[])>0 THEN $11 ELSE tool_ids END,knowledge_ids=CASE WHEN cardinality($12::bigint[])>0 THEN $12 ELSE knowledge_ids END,update_time=$13 WHERE id=$1 AND user_id=$2").bind(id).bind(&user.user_id).bind(v.title).bind(v.pinned).bind(v.role_id).bind(v.model_id).bind(v.temperature).bind(v.max_tokens).bind(v.max_contexts).bind(v.system_message).bind(v.tool_ids).bind(v.knowledge_ids).bind(now()).execute(&state.pool).await.map_err(|_|AppError::internal("更新对话失败"))?;
    Ok(Json(ApiResponse::new(result.rows_affected() > 0)))
}

fn conversation(row: sqlx::postgres::PgRow) -> Value {
    json!({"id":row.get::<i64,_>("id"),"userId":row.get::<String,_>("user_id"),"title":row.get::<String,_>("title"),"pinned":row.get::<bool,_>("pinned"),"roleId":row.get::<Option<i64>,_>("role_id"),"modelId":row.get::<i64,_>("model_id"),"model":row.get::<String,_>("model"),"modelName":row.get::<String,_>("model_name"),"temperature":row.get::<f64,_>("temperature"),"maxTokens":row.get::<i32,_>("max_tokens"),"maxContexts":row.get::<i32,_>("max_contexts"),"systemMessage":row.get::<Option<String>,_>("system_message"),"toolIds":row.get::<Vec<i64>,_>("tool_ids"),"knowledgeIds":row.get::<Vec<i64>,_>("knowledge_ids"),"createTime":row.get::<i64,_>("create_time")})
}
const CONVERSATION_SELECT: &str = "SELECT c.id,c.user_id,c.title,c.pinned,c.role_id,c.model_id,m.model,m.name model_name,c.temperature,c.max_tokens,c.max_contexts,c.system_message,c.tool_ids,c.knowledge_ids,c.create_time FROM ai.chat_conversations c JOIN ai.model_configs m ON m.id=c.model_id";
async fn my_conversations(
    user: CurrentUser,
    State(state): State<AiState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{CONVERSATION_SELECT} WHERE c.user_id=$1 ORDER BY c.pinned DESC,c.update_time DESC"
    )))
    .bind(&user.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("读取对话失败"))?;
    Ok(Json(ApiResponse::new(
        rows.into_iter().map(conversation).collect(),
    )))
}
async fn get_conversation(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(v): Query<Id>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{CONVERSATION_SELECT} WHERE c.id=$1 AND c.user_id=$2"
    )))
    .bind(v.id)
    .bind(&user.user_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("读取对话失败"))?
    .ok_or_else(|| AppError::not_found("对话不存在"))?;
    Ok(Json(ApiResponse::new(conversation(row))))
}
async fn delete_conversation(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(v): Query<Id>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    let r = sqlx::query("DELETE FROM ai.chat_conversations WHERE id=$1 AND user_id=$2")
        .bind(v.id)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("删除对话失败"))?;
    Ok(Json(ApiResponse::new(r.rows_affected() > 0)))
}
async fn delete_unpinned(
    user: CurrentUser,
    State(state): State<AiState>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    sqlx::query("DELETE FROM ai.chat_conversations WHERE user_id=$1 AND pinned=false")
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("删除对话失败"))?;
    Ok(Json(ApiResponse::new(true)))
}

fn message(row: &sqlx::postgres::PgRow) -> Value {
    json!({"id":row.get::<i64,_>("id"),"conversationId":row.get::<i64,_>("conversation_id"),"type":row.get::<String,_>("type"),"userId":row.get::<String,_>("user_id"),"modelId":row.get::<Option<i64>,_>("model_id"),"content":row.get::<String,_>("content"),"reasoningContent":row.get::<Option<String>,_>("reasoning_content"),"tokens":row.get::<i32,_>("tokens"),"segmentIds":row.get::<Vec<i64>,_>("segment_ids"),"attachmentUrls":row.get::<Vec<String>,_>("attachment_urls"),"createTime":row.get::<i64,_>("create_time")})
}
async fn messages(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(v): Query<ConversationId>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let rows=sqlx::query("SELECT m.* FROM ai.chat_messages m JOIN ai.chat_conversations c ON c.id=m.conversation_id WHERE m.conversation_id=$1 AND c.user_id=$2 ORDER BY m.id").bind(v.conversation_id).bind(&user.user_id).fetch_all(&state.pool).await.map_err(|_|AppError::internal("读取消息失败"))?;
    Ok(Json(ApiResponse::new(rows.iter().map(message).collect())))
}

async fn send(
    user: CurrentUser,
    State(state): State<AiState>,
    Json(v): Json<SendRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    Ok(Json(ApiResponse::new(
        dispatch_send(&state.pool, &state.factory(), &user, &v).await?,
    )))
}

async fn send_stream(
    user: CurrentUser,
    State(state): State<AiState>,
    Json(v): Json<SendRequest>,
) -> Result<Response<Body>, AppError> {
    let (model_id, receive_id, request, send, tool_ids) =
        load_request(&state.pool, &state.factory(), &user, &v).await?;
    let conversation_id = v.conversation_id;
    let (tx, rx) = mpsc::channel::<Result<String, std::convert::Infallible>>(32);
    let pool = state.pool.clone();
    let factory = state.factory();
    tokio::spawn(async move {
        let send_for_chunks = send.clone();
        let tx_chunks = tx.clone();
        let result = if tool_ids.is_empty() {
            factory.chat_stream(model_id,request,move|delta|{let tx=tx_chunks.clone();let send=send_for_chunks.clone();async move{let payload=json!({"code":0,"data":{"send":send,"receive":{"id":receive_id,"conversationId":conversation_id,"type":"assistant","modelId":model_id,"content":delta,"reasoningContent":null}},"msg":""});tx.send(Ok(format!("data: {}\n\n",payload))).await.map_err(|_|"客户端已断开".to_string())}}).await.map(|r|(r,json!([])))
        } else {
            generate(&pool, &factory, &user, model_id, request, &tool_ids).await
        };
        match result {
            Ok((response, tool_calls)) => {
                if !tool_ids.is_empty() {
                    let payload = json!({"code":0,"data":{"send":send,"receive":{"id":receive_id,"conversationId":conversation_id,"type":"assistant","modelId":model_id,"content":response.content,"reasoningContent":response.reasoning}},"msg":""});
                    let _ = tx.send(Ok(format!("data: {}\n\n", payload))).await;
                }
                let _ = sqlx::query(
                    "UPDATE ai.chat_messages SET content=$2,reasoning_content=$3,tool_calls=$4 WHERE id=$1",
                )
                .bind(receive_id)
                .bind(&response.content)
                .bind(&response.reasoning)
                .bind(tool_calls)
                .execute(&pool)
                .await;
            }
            Err(error) => {
                let error = format!("{error:?}");
                let _ = sqlx::query("UPDATE ai.chat_messages SET content=$2 WHERE id=$1")
                    .bind(receive_id)
                    .bind(format!("生成失败: {error}"))
                    .execute(&pool)
                    .await;
                let payload = json!({"code":500,"data":null,"msg":error});
                let _ = tx.send(Ok(format!("data: {}\n\n", payload))).await;
            }
        }
    });
    let body = Body::from_stream(stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    }));
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(body)
        .map_err(|_| AppError::internal("创建流失败"))
}
async fn delete_message(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(v): Query<Id>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    let r=sqlx::query("DELETE FROM ai.chat_messages m USING ai.chat_conversations c WHERE m.id=$1 AND m.conversation_id=c.id AND c.user_id=$2").bind(v.id).bind(&user.user_id).execute(&state.pool).await.map_err(|_|AppError::internal("删除消息失败"))?;
    Ok(Json(ApiResponse::new(r.rows_affected() > 0)))
}
async fn delete_messages(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(v): Query<ConversationId>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    sqlx::query("DELETE FROM ai.chat_messages m USING ai.chat_conversations c WHERE m.conversation_id=$1 AND m.conversation_id=c.id AND c.user_id=$2").bind(v.conversation_id).bind(&user.user_id).execute(&state.pool).await.map_err(|_|AppError::internal("清空消息失败"))?;
    Ok(Json(ApiResponse::new(true)))
}

async fn conversation_page(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(q): Query<PageQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&user, "ai:chat:query")?;
    let p = q.page_no.unwrap_or(1).max(1);
    let n = q.page_size.unwrap_or(10).clamp(1, 200);
    let rows=sqlx::query("SELECT c.id,c.user_id,c.title,c.pinned,c.role_id,c.model_id,m.model,m.name model_name,c.temperature,c.max_tokens,c.max_contexts,c.system_message,c.tool_ids,c.knowledge_ids,c.create_time,(SELECT count(*) FROM ai.chat_messages x WHERE x.conversation_id=c.id) message_count FROM ai.chat_conversations c JOIN ai.model_configs m ON m.id=c.model_id WHERE ($1::text IS NULL OR c.user_id=$1) AND ($2::text IS NULL OR UPPER(c.title) LIKE UPPER('%'||$2||'%')) ORDER BY c.id DESC LIMIT $3 OFFSET $4").bind(&q.user_id).bind(&q.title).bind(n).bind((p-1)*n).fetch_all(&state.pool).await.map_err(|_|AppError::internal("读取对话失败"))?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM ai.chat_conversations WHERE ($1::text IS NULL OR user_id=$1) AND ($2::text IS NULL OR UPPER(title) LIKE UPPER('%'||$2||'%'))").bind(&q.user_id).bind(&q.title).fetch_one(&state.pool).await.map_err(|_|AppError::internal("读取对话失败"))?;
    let list = rows
        .into_iter()
        .map(|r| {
            let count = r.get::<i64, _>("message_count");
            let mut v = conversation(r);
            v["messageCount"] = json!(count);
            v
        })
        .collect::<Vec<_>>();
    Ok(Json(ApiResponse::new(json!({"list":list,"total":total}))))
}
async fn delete_conversation_admin(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(q): Query<Id>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    require(&user, "ai:chat:delete")?;
    let r = sqlx::query("DELETE FROM ai.chat_conversations WHERE id=$1")
        .bind(q.id)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("删除对话失败"))?;
    Ok(Json(ApiResponse::new(r.rows_affected() > 0)))
}
async fn message_page(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(q): Query<PageQuery>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&user, "ai:chat:query")?;
    let p = q.page_no.unwrap_or(1).max(1);
    let n = q.page_size.unwrap_or(10).clamp(1, 200);
    let rows=sqlx::query("SELECT m.* FROM ai.chat_messages m WHERE ($1::bigint IS NULL OR m.conversation_id=$1) AND ($2::text IS NULL OR m.user_id=$2) ORDER BY m.id DESC LIMIT $3 OFFSET $4").bind(q.conversation_id).bind(&q.user_id).bind(n).bind((p-1)*n).fetch_all(&state.pool).await.map_err(|_|AppError::internal("读取消息失败"))?;
    let total:i64=sqlx::query_scalar("SELECT count(*) FROM ai.chat_messages WHERE ($1::bigint IS NULL OR conversation_id=$1) AND ($2::text IS NULL OR user_id=$2)").bind(q.conversation_id).bind(&q.user_id).fetch_one(&state.pool).await.map_err(|_|AppError::internal("读取消息失败"))?;
    Ok(Json(ApiResponse::new(
        json!({"list":rows.iter().map(message).collect::<Vec<_>>(),"total":total}),
    )))
}
async fn delete_message_admin(
    user: CurrentUser,
    State(state): State<AiState>,
    Query(q): Query<Id>,
) -> Result<Json<ApiResponse<bool>>, AppError> {
    require(&user, "ai:chat:delete")?;
    let r = sqlx::query("DELETE FROM ai.chat_messages WHERE id=$1")
        .bind(q.id)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("删除消息失败"))?;
    Ok(Json(ApiResponse::new(r.rows_affected() > 0)))
}
