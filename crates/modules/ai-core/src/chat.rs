//! 聊天编排核心：加载请求上下文 → 生成（含工具循环）→ 落库。
//!
//! 从 ai-server 拆出的域逻辑，签名不依赖 AiState（只吃 DbPool + AiModelFactory），
//! 供 ai-server HTTP 处理器与 mcp-server 工具共用。

use rustset_ai_api::{ChatMessage, ChatRequest, ChatResponse};
use rustset_framework_database::DbPool;
use rustset_framework_security::CurrentUser;
use rustset_framework_web::AppError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

#[derive(Deserialize, Clone, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SendRequest {
    pub conversation_id: i64,
    pub content: String,
    pub use_context: Option<bool>,
    pub use_search: Option<bool>,
    #[serde(default)]
    pub attachment_urls: Vec<String>,
}

impl SendRequest {
    /// MCP 等外部调用入口：不指定对话（conversationId=0 表示自动创建）。
    pub fn auto(content: String, use_context: Option<bool>) -> Self {
        Self {
            conversation_id: 0,
            content,
            use_context,
            use_search: None,
            attachment_urls: Vec::new(),
        }
    }

    /// MCP 等外部调用入口：指定已有对话。
    pub fn with_conversation(
        conversation_id: i64,
        content: String,
        use_context: Option<bool>,
    ) -> Self {
        Self {
            conversation_id,
            content,
            use_context,
            use_search: None,
            attachment_urls: Vec::new(),
        }
    }
}

fn id() -> i64 {
    chrono::Utc::now().timestamp_micros()
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub async fn load_request(
    pool: &DbPool,
    factory: &crate::factory::AiModelFactory,
    user: &CurrentUser,
    v: &SendRequest,
) -> Result<(i64, i64, ChatRequest, Value, Vec<i64>), AppError> {
    if v.content.trim().is_empty() {
        return Err(AppError::bad_request("聊天内容不能为空"));
    }
    let c=sqlx::query("SELECT model_id,temperature,max_tokens,max_contexts,system_message,tool_ids,knowledge_ids FROM ai.chat_conversations WHERE id=$1 AND user_id=$2").bind(v.conversation_id).bind(&user.user_id).fetch_optional(pool).await.map_err(|_|AppError::internal("读取对话失败"))?.ok_or_else(||AppError::not_found("对话不存在"))?;
    let send_id = id();
    let receive_id = send_id + 1;
    let time = now();
    let model_id: i64 = c.get("model_id");
    sqlx::query("INSERT INTO ai.chat_messages(id,conversation_id,user_id,type,model_id,content,attachment_urls,create_time) VALUES($1,$2,$3,'user',$4,$5,$6,$7),($8,$2,$3,'assistant',$4,'','{}',$7)").bind(send_id).bind(v.conversation_id).bind(&user.user_id).bind(model_id).bind(&v.content).bind(&v.attachment_urls).bind(time).bind(receive_id).execute(pool).await.map_err(|_|AppError::internal("保存消息失败"))?;
    let mut list = Vec::new();
    if let Some(system) = c
        .get::<Option<String>, _>("system_message")
        .filter(|x| !x.is_empty())
    {
        list.push(ChatMessage {
            role: "system".into(),
            content: system,
        })
    }
    if v.use_context.unwrap_or(true) {
        let max = c.get::<i32, _>("max_contexts").max(0) as i64;
        let rows=sqlx::query("SELECT type,content FROM ai.chat_messages WHERE conversation_id=$1 AND id<$2 AND type IN ('user','assistant') ORDER BY id DESC LIMIT $3").bind(v.conversation_id).bind(send_id).bind(max).fetch_all(pool).await.map_err(|_|AppError::internal("读取上下文失败"))?;
        for row in rows.into_iter().rev() {
            list.push(ChatMessage {
                role: row.get("type"),
                content: row.get("content"),
            })
        }
    }
    let knowledge_ids = c.get::<Vec<i64>, _>("knowledge_ids");
    if v.use_search.unwrap_or(true) && !knowledge_ids.is_empty() {
        let segments = crate::knowledge::retrieve_with(pool, factory, &knowledge_ids, &v.content).await?;
        if !segments.is_empty() {
            let segment_ids = segments
                .iter()
                .filter_map(|item| item["id"].as_i64())
                .collect::<Vec<_>>();
            let context = segments
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    format!(
                        "[知识片段 {}｜{}]\n{}",
                        index + 1,
                        item["documentName"].as_str().unwrap_or("未知文档"),
                        item["content"].as_str().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            list.push(ChatMessage { role: "system".into(), content: format!("以下是与用户问题相关的知识库资料。请优先依据资料回答；资料不足时明确说明，不要编造。\n\n{context}") });
            sqlx::query("UPDATE ai.chat_messages SET segment_ids=$2 WHERE id=$1")
                .bind(receive_id)
                .bind(segment_ids)
                .execute(pool)
                .await
                .map_err(|_| AppError::internal("保存知识引用失败"))?;
        }
    }
    list.push(ChatMessage {
        role: "user".into(),
        content: v.content.clone(),
    });
    let send = json!({"id":send_id,"conversationId":v.conversation_id,"type":"user","userId":user.user_id,"modelId":model_id,"content":v.content,"attachmentUrls":v.attachment_urls,"createTime":time});
    Ok((
        model_id,
        receive_id,
        ChatRequest {
            model: String::new(),
            messages: list,
            temperature: Some(c.get("temperature")),
            max_tokens: Some(c.get::<i32, _>("max_tokens") as u32),
        },
        send,
        c.get("tool_ids"),
    ))
}
pub async fn generate(
    pool: &DbPool,
    factory: &crate::factory::AiModelFactory,
    user: &CurrentUser,
    model_id: i64,
    request: ChatRequest,
    tool_ids: &[i64],
) -> Result<(ChatResponse, Value), AppError> {
    let tools = crate::tools::load_definitions(pool, tool_ids).await?;
    if tools.is_empty() {
        return factory
            .chat(model_id, request)
            .await
            .map(|r| (r, json!([])));
    }
    let allowed = tools
        .iter()
        .filter_map(|t| t.pointer("/function/name").and_then(Value::as_str))
        .map(str::to_string)
        .collect::<Vec<_>>();
    let mut messages = request
        .messages
        .iter()
        .map(|m| json!({"role":m.role,"content":m.content}))
        .collect::<Vec<_>>();
    let mut records = Vec::new();
    for _ in 0..5 {
        let raw = factory
            .chat_tools(
                model_id,
                messages.clone(),
                tools.clone(),
                request.temperature,
                request.max_tokens,
            )
            .await?;
        let message = raw
            .pointer("/choices/0/message")
            .cloned()
            .ok_or_else(|| AppError::bad_request("模型工具响应缺少 message"))?;
        let calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if calls.is_empty() {
            let content = message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if content.is_empty() {
                return Err(AppError::bad_request("模型工具响应缺少文本"));
            }
            return Ok((
                ChatResponse {
                    content,
                    reasoning: message
                        .get("reasoning_content")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    usage: raw.get("usage").cloned().unwrap_or_else(|| json!({})),
                },
                json!(records),
            ));
        }
        messages.push(message);
        for call in calls {
            let call_id = call
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::bad_request("tool_call 缺少 id"))?;
            let name = call
                .pointer("/function/name")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::bad_request("tool_call 缺少名称"))?;
            if !allowed.iter().any(|x| x == name) {
                return Err(AppError::forbidden("模型请求了未绑定的工具"));
            }
            let arguments = call
                .pointer("/function/arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}");
            let args: Value = serde_json::from_str(arguments)
                .map_err(|_| AppError::bad_request("工具参数不是合法 JSON"))?;
            let output = crate::tools::execute(pool, user, name, &args)
                .await
                .map_err(AppError::bad_request)?;
            records.push(json!({"id":call_id,"name":name,"arguments":args,"output":output}));
            messages.push(json!({"role":"tool","tool_call_id":call_id,"content":output}));
        }
    }
    Err(AppError::bad_request("工具调用超过最大循环次数"))
}
/// 为外部调用（MCP）创建一个默认对话：首个启用的 chat 模型 + 默认参数。
async fn create_default_conversation(
    pool: &DbPool,
    user: &CurrentUser,
    title: &str,
) -> Result<i64, AppError> {
    let model_id: i64 = sqlx::query_scalar(
        "SELECT id FROM ai.model_configs WHERE type='chat' AND status=0 ORDER BY id LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|_| AppError::internal("读取聊天模型失败"))?
    .ok_or_else(|| AppError::bad_request("请先配置启用的聊天模型"))?;
    let conversation_id = id();
    sqlx::query("INSERT INTO ai.chat_conversations(id,user_id,title,pinned,role_id,model_id,temperature,max_tokens,max_contexts,system_message,tool_ids,knowledge_ids,create_time,update_time) VALUES($1,$2,$3,false,NULL,$4,0.7,4096,20,NULL,'{}','{}',$5,$5)")
        .bind(conversation_id)
        .bind(&user.user_id)
        .bind(title)
        .bind(model_id)
        .bind(now())
        .execute(pool)
        .await
        .map_err(|_| AppError::internal("创建对话失败"))?;
    Ok(conversation_id)
}

/// 非流式发送：落库消息 → 生成 → 落库回复，返回 send/receive JSON。
/// HTTP 处理器与 mcp-server 工具共用；conversationId<=0 时自动创建新对话。
pub async fn dispatch_send(
    pool: &DbPool,
    factory: &crate::factory::AiModelFactory,
    user: &CurrentUser,
    request: &SendRequest,
) -> Result<Value, AppError> {
    let conversation_id = if request.conversation_id > 0 {
        request.conversation_id
    } else {
        let title: String = request
            .content
            .chars()
            .take(20)
            .collect::<Vec<_>>()
            .into_iter()
            .collect();
        create_default_conversation(pool, user, &format!("MCP: {title}")).await?
    };
    let v = SendRequest {
        conversation_id,
        ..request.clone()
    };
    let (model_id, receive_id, chat_request, send, tool_ids) =
        load_request(pool, factory, user, &v).await?;
    let (result, tool_calls) =
        generate(pool, factory, user, model_id, chat_request, &tool_ids).await?;
    sqlx::query(
        "UPDATE ai.chat_messages SET content=$2,reasoning_content=$3,tool_calls=$4 WHERE id=$1",
    )
    .bind(receive_id)
    .bind(&result.content)
    .bind(&result.reasoning)
    .bind(tool_calls)
    .execute(pool)
    .await
    .map_err(|_| AppError::internal("保存回复失败"))?;
    Ok(json!({"send":send,"receive":{"id":receive_id,"conversationId":conversation_id,"type":"assistant","modelId":model_id,"content":result.content,"reasoningContent":result.reasoning}}))
}
