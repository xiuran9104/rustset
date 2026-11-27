//! 流程定义 CRUD：definition jsonb 校验（engine::validate_definition）、
//! 保存 version+1；删除前检查无 running 实例。

use aide::axum::ApiRouter;
use aide::axum::routing::{get, post, put};
use axum::{
    Json,
    extract::{Query, State},
};
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_tenant::TenantContext;
use rustset_framework_web::AppError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

use crate::{InfraState, Page, QueryParams};

pub fn routes() -> ApiRouter<InfraState> {
    ApiRouter::new()
        .api_route("/infra/flow-node-types", get(flow_node_types))
        .api_route("/infra/flow-definition/import-bpmn", post(import_bpmn))
        .api_route("/infra/flow-definition/page", get(page))
        .api_route("/infra/flow-definition/get", get(get_one))
        .api_route("/infra/flow-definition/get-by-name", get(get_by_name))
        .api_route("/infra/flow-definition/create", post(create))
        .api_route("/infra/flow-definition/update", put(update))
        .api_route("/infra/flow-definition/delete", get(delete))
}

#[derive(Deserialize, JsonSchema)]
struct Id {
    id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct Name {
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SaveRequest {
    id: Option<i64>,
    name: String,
    description: Option<String>,
    /// 0=启用 1=停用
    status: Option<i16>,
    /// {"steps":[{key,name,type,config,condition}]}
    definition: Value,
}

fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.get::<i64, _>("id"),
        "name": row.get::<String, _>("name"),
        "description": row.get::<String, _>("description"),
        "status": row.get::<i16, _>("status"),
        "definition": row.get::<Value, _>("definition"),
        "version": row.get::<i32, _>("version"),
        "stepCount": row.get::<Value, _>("definition")
            .get("steps").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
        "creator": row.get::<String, _>("creator"),
        "updater": row.get::<String, _>("updater"),
        "createTime": row.get::<chrono::NaiveDateTime, _>("create_time").to_string(),
        "updateTime": row.get::<chrono::NaiveDateTime, _>("update_time").to_string(),
    })
}

async fn page(
    user: CurrentUser,
    State(state): State<InfraState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let pn = params.page_no.unwrap_or(1).max(1);
    let ps = params.page_size.unwrap_or(10).clamp(1, 200);
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition WHERE tenant_id=$1 AND deleted=0",
    )
    .bind(tenant.id())
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to count flow definitions"))?;
    let rows = sqlx::query(
        "SELECT id, name, description, status, definition, version, creator, updater, create_time, update_time
         FROM infra_flow_definition
         WHERE tenant_id=$1 AND deleted=0
         ORDER BY id DESC LIMIT $2 OFFSET $3",
    )
    .bind(tenant.id())
    .bind(ps)
    .bind((pn - 1) * ps)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list flow definitions"))?;
    let list: Vec<Value> = rows.iter().map(row_value).collect();
    Ok(Json(ApiResponse::new(Page { list, total })))
}

async fn get_one(
    user: CurrentUser,
    State(state): State<InfraState>,
    Query(params): Query<Id>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let row = sqlx::query(
        "SELECT id, name, description, status, definition, version, creator, updater, create_time, update_time
         FROM infra_flow_definition WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(params.id)
    .bind(tenant.id())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read flow definition"))?
    .ok_or_else(|| AppError::not_found("flow definition not found"))?;
    Ok(Json(ApiResponse::new(row_value(&row))))
}

/// 按名称精确查找启用中的定义，返回 id。同名取最新版本（id 最大）。
/// 前端发起流程实例前用它解析 definitionId，替代"拉一页再 find"的 workaround。
async fn get_by_name(
    user: CurrentUser,
    State(state): State<InfraState>,
    Query(params): Query<Name>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let name = params.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("name is required"));
    }
    // PG-family 参数化 LIKE 语义之外的精确匹配，保持方言可移植（= 绑定）。
    let id: i64 = sqlx::query_scalar(
        "SELECT id FROM infra_flow_definition
         WHERE tenant_id=$1 AND deleted=0 AND status=0 AND name=$2
         ORDER BY id DESC LIMIT 1",
    )
    .bind(tenant.id())
    .bind(name)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read flow definition"))?
    .ok_or_else(|| AppError::not_found("flow definition not found"))?;
    Ok(Json(ApiResponse::new(id)))
}

async fn create(
    user: CurrentUser,
    State(state): State<InfraState>,
    Json(request): Json<SaveRequest>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > 128 {
        return Err(AppError::bad_request("名称必填且不超过 128 字符"));
    }
    super::engine::validate_definition(&request.definition)
        .map_err(AppError::bad_request)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO infra_flow_definition (name, description, status, definition, version, creator, updater, tenant_id)
         VALUES ($1, $2, $3, $4, 1, $5, $5, $6) RETURNING id",
    )
    .bind(name)
    .bind(request.description.unwrap_or_default())
    .bind(request.status.unwrap_or(0))
    .bind(&request.definition)
    .bind(&user.username)
    .bind(tenant.id())
    .fetch_one(&state.pool)
    .await
    .map_err(|e| AppError::bad_request(format!("创建流程定义失败: {e}")))?;
    Ok(Json(ApiResponse::new(id)))
}

async fn update(
    user: CurrentUser,
    State(state): State<InfraState>,
    Json(request): Json<SaveRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let id = request.id.ok_or_else(|| AppError::bad_request("id is required"))?;
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > 128 {
        return Err(AppError::bad_request("名称必填且不超过 128 字符"));
    }
    super::engine::validate_definition(&request.definition)
        .map_err(AppError::bad_request)?;
    let result = sqlx::query(
        "UPDATE infra_flow_definition
         SET name=$2, description=$3, status=$4, definition=$5,
             version=version+1, updater=$6, update_time=now()
         WHERE id=$1 AND tenant_id=$7 AND deleted=0",
    )
    .bind(id)
    .bind(name)
    .bind(request.description.unwrap_or_default())
    .bind(request.status.unwrap_or(0))
    .bind(&request.definition)
    .bind(&user.username)
    .bind(tenant.id())
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to update flow definition"))?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("flow definition not found"));
    }
    Ok(Json(ApiResponse::new(())))
}

async fn delete(
    user: CurrentUser,
    State(state): State<InfraState>,
    Query(params): Query<Id>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let running: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_instance
         WHERE definition_id=$1 AND tenant_id=$2 AND status='running' AND deleted=0",
    )
    .bind(params.id)
    .bind(tenant.id())
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to check running instances"))?;
    if running > 0 {
        return Err(AppError::bad_request("该定义存在运行中的实例，不能删除"));
    }
    let result = sqlx::query(
        "UPDATE infra_flow_definition SET deleted=1, updater=$3, update_time=now()
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(params.id)
    .bind(tenant.id())
    .bind(&user.username)
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to delete flow definition"))?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("flow definition not found"));
    }
    Ok(Json(ApiResponse::new(())))
}

// ==================== V3: BPMN 导入 ====================

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ImportBpmnRequest {
    /// BPMN 2.0 XML 字符串
    xml: String,
    /// 导入后的定义名称（默认取 BPMN process name）
    name: Option<String>,
}

/// BPMN 元素中间表示
#[derive(Debug, Clone)]
struct BpmnElement {
    id: String,
    name: String,
    kind: String,
}

#[derive(Debug, Clone)]
struct BpmnFlow {
    source: String,
    target: String,
    /// sequenceFlow 子元素 conditionExpression 的文本（未转义后），
    /// None = 无条件边。
    condition: Option<String>,
}

/// 解析 BPMN 2.0 XML → 流程元素 + 连接。
fn parse_bpmn(xml: &str) -> Result<(String, Vec<BpmnElement>, Vec<BpmnFlow>), String> {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut process_name = String::new();
    let mut elements: Vec<BpmnElement> = Vec::new();
    let mut flows: Vec<BpmnFlow> = Vec::new();
    let mut cur_source = String::new();
    let mut cur_target = String::new();
    // conditionExpression 捕获：Start 置标志，Text 存文本（去转义），
    // End 写入待定条件（sequenceFlow 结束时随 BpmnFlow 一起落袋）。
    let mut in_condition = false;
    let mut condition_text = String::new();
    let mut pending_condition: Option<String> = None;
    let mut skipped: Vec<&str> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                // 开标签统一分发：Start 与 Empty 共用；Empty（自闭合标签）
                // 不会产生 End 事件——sequenceFlow 必须当场落袋，否则真实
                // 工具导出的无条件边 `<sequenceFlow .../>` 会被静默丢弃；
                // 有子元素的 Start 流程等待 End 顺带收走 conditionExpression。
                handle_open(
                    &e, false, &mut process_name, &mut elements, &mut flows,
                    &mut cur_source, &mut cur_target, &mut pending_condition,
                    &mut in_condition, &mut condition_text, &mut skipped,
                )?;
            }
            Ok(Event::Empty(e)) => {
                handle_open(
                    &e, true, &mut process_name, &mut elements, &mut flows,
                    &mut cur_source, &mut cur_target, &mut pending_condition,
                    &mut in_condition, &mut condition_text, &mut skipped,
                )?;
            }
            Ok(Event::Text(e)) => {
                if in_condition {
                    // quick-xml 不自动去转义：`${a &gt; b}` 需还原为 `${a > b}`。
                    if let Ok(text) = e.unescape() {
                        condition_text.push_str(text.trim());
                    }
                }
            }
            Ok(Event::End(e)) => {
                match e.name().as_ref() {
                    b"conditionExpression" => {
                        in_condition = false;
                        let text = condition_text.trim().to_string();
                        if !text.is_empty() {
                            pending_condition = Some(text);
                        }
                    }
                    b"sequenceFlow" => {
                        if !cur_source.is_empty() && !cur_target.is_empty() {
                            flows.push(BpmnFlow {
                                source: cur_source.clone(),
                                target: cur_target.clone(),
                                condition: pending_condition.take(),
                            });
                        }
                        cur_source.clear();
                        cur_target.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("BPMN XML 解析失败：{e}")),
            _ => {}
        }
        buf.clear();
    }
    if !skipped.is_empty() {
        tracing::warn!(?skipped, "BPMN import skipped unsupported elements");
    }
    Ok((process_name, elements, flows))
}

/// 开标签统一分发（parse_bpmn 的 Start 与 Empty 共用）。
/// `empty=true` 表示自闭合标签——它不会产生 End 事件，sequenceFlow 必须
/// 当场落袋（无条件），否则真实工具导出的 `<sequenceFlow .../>` 边会被
/// 静默丢弃；有子元素的 Start sequenceFlow 等 End 顺带收走条件。
#[allow(clippy::too_many_arguments)]
fn handle_open(
    e: &quick_xml::events::BytesStart,
    empty: bool,
    process_name: &mut String,
    elements: &mut Vec<BpmnElement>,
    flows: &mut Vec<BpmnFlow>,
    cur_source: &mut String,
    cur_target: &mut String,
    pending_condition: &mut Option<String>,
    in_condition: &mut bool,
    condition_text: &mut String,
    skipped: &mut Vec<&'static str>,
) -> Result<(), String> {
    let attr = |key: &[u8]| -> String {
        e.attributes()
            .filter_map(|a| a.ok())
            .find(|a| a.key.as_ref() == key)
            .map(|a| String::from_utf8_lossy(&a.value).to_string())
            .unwrap_or_default()
    };
    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
    match tag.as_str() {
        "process" => {
            *process_name = attr(b"name");
        }
        "userTask" | "serviceTask" | "exclusiveGateway" | "endEvent" => {
            let id = attr(b"id");
            let name = attr(b"name");
            let display_name = if name.is_empty() { id.clone() } else { name };
            elements.push(BpmnElement {
                id,
                name: display_name,
                kind: tag,
            });
        }
        "sequenceFlow" => {
            let source = attr(b"sourceRef");
            let target = attr(b"targetRef");
            if empty {
                if !source.is_empty() && !target.is_empty() {
                    flows.push(BpmnFlow {
                        source,
                        target,
                        condition: None,
                    });
                }
            } else {
                *cur_source = source;
                *cur_target = target;
                *pending_condition = None;
            }
        }
        "conditionExpression" => {
            *in_condition = true;
            condition_text.clear();
        }
        "subProcess" | "parallelGateway" | "inclusiveGateway" | "callActivity" => {
            skipped.push(Box::leak(tag.into_boxed_str()));
        }
        _ => {}
    }
    Ok(())
}

/// BPMN 元素 → 流程定义步骤 + next 出口。
fn bpmn_to_steps(elements: &[BpmnElement], flows: &[BpmnFlow]) -> Result<Vec<Value>, String> {
    use std::collections::HashMap;
    let mut key_map: HashMap<&str, String> = HashMap::new();
    let mut steps: Vec<Value> = Vec::new();

    for (i, element) in elements.iter().enumerate() {
        let key = format!("s{}", i + 1);
        key_map.insert(element.id.as_str(), key.clone());
        let step = match element.kind.as_str() {
            "userTask" => json!({
                "key": key, "name": element.name, "type": "approval",
                "config": {"assignee": {"role": "super_admin"}}
            }),
            "serviceTask" => json!({
                "key": key, "name": element.name, "type": "auto",
                "config": {"action": "set_context", "params": {}}
            }),
            "exclusiveGateway" => json!({
                "key": key, "name": element.name, "type": "notification",
                "config": {"assignee": {"role": "super_admin"}}
            }),
            "endEvent" => json!({
                "key": key, "name": element.name, "type": "notification",
                "config": {"assignee": {"role": "super_admin"}}
            }),
            _ => continue,
        };
        steps.push(step);
    }

    // sequenceFlow → next 出口（带 conditionExpression 的边映射为引擎
    // evaluate_condition 的 when 结构；无法解析时回退无条件边，不阻塞导入）
    let mut next_map: HashMap<String, Vec<Value>> = HashMap::new();
    for flow in flows {
        if let (Some(sk), Some(tk)) = (key_map.get(flow.source.as_str()), key_map.get(flow.target.as_str())) {
            let edge = match flow.condition.as_deref().and_then(bpmn_condition_to_when) {
                Some(when) => json!({"to": tk, "when": when}),
                None => json!({"to": tk}),
            };
            next_map.entry(sk.clone()).or_default().push(edge);
        }
    }
    for step in steps.iter_mut() {
        if let Some(key) = step.get("key").and_then(Value::as_str) {
            if let Some(next) = next_map.get(key).filter(|n| !n.is_empty()) {
                if let Some(obj) = step.as_object_mut() {
                    obj.insert("next".to_string(), json!(next));
                }
            }
        }
    }
    Ok(steps)
}

/// BPMN 条件表达式 → 引擎 when 条件 `{"field","op","value"}`
/// （engine::evaluate_condition 的格式）。
/// 解析 `${field op value}` 形态：op 支持 ==/!=/>/>=/</<= →
/// eq/ne/gt/gte/lt/lte；value 尝试数字否则字符串（剥引号）。
/// 无法解析返回 None——调用方回退无条件边，不阻塞导入。
fn bpmn_condition_to_when(expr: &str) -> Option<Value> {
    let inner = expr.trim();
    // ${...} 包裹可省；字段/值两端空白容忍。
    let inner = inner
        .strip_prefix("${")
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(inner)
        .trim();
    if inner.is_empty() {
        return None;
    }
    // 双字符运算符先于单字符匹配，避免 >= 被切成 > + =。
    const OPS: [(&str, &str); 6] = [
        ("==", "eq"),
        ("!=", "ne"),
        (">=", "gte"),
        ("<=", "lte"),
        (">", "gt"),
        ("<", "lt"),
    ];
    // 取最早出现的运算符（同位置先匹配到的双字符运算符优先）。
    let mut found: Option<(usize, &str, &str)> = None;
    for (token, op) in OPS {
        if let Some(pos) = inner.find(token) {
            if found.is_none_or(|(p, _, _)| pos < p) {
                found = Some((pos, token, op));
            }
        }
    }
    let (pos, token, op) = found?;
    let field = inner[..pos].trim();
    let raw_value = inner[pos + token.len()..].trim();
    // `${a === b}` 之类：值以 = 开头说明运算符非标准，回退无条件边。
    if field.is_empty() || raw_value.is_empty() || raw_value.starts_with('=') {
        return None;
    }
    let value = if let Ok(n) = raw_value.parse::<i64>() {
        json!(n)
    } else if let Some(f) = raw_value.parse::<f64>().ok().filter(|f| f.is_finite()) {
        json!(f)
    } else {
        let unquoted = raw_value
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .or_else(|| {
                raw_value
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
            })
            .unwrap_or(raw_value);
        json!(unquoted)
    };
    Some(json!({"field": field, "op": op, "value": value}))
}

async fn import_bpmn(
    user: CurrentUser,
    State(state): State<InfraState>,
    Json(request): Json<ImportBpmnRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let (process_name, elements, flows) =
        parse_bpmn(&request.xml).map_err(AppError::bad_request)?;
    let name = request.name.unwrap_or(
        if process_name.is_empty() { "BPMN 导入流程" } else { &process_name }.to_string(),
    );
    let steps = bpmn_to_steps(&elements, &flows).map_err(AppError::bad_request)?;
    if steps.is_empty() {
        return Err(AppError::bad_request("BPMN 中没有可映射的任务节点（userTask/serviceTask/endEvent）"));
    }
    let definition = json!({"steps": steps});
    super::engine::validate_definition(&definition).map_err(AppError::bad_request)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO infra_flow_definition (name, description, status, definition, version, creator, updater, tenant_id)
         VALUES ($1, $2, 0, $3, 1, $4, $4, $5) RETURNING id",
    )
    .bind(&name)
    .bind(format!("BPMN 导入（{} 个步骤）", steps.len()))
    .bind(&definition)
    .bind(&user.username)
    .bind(tenant.id())
    .fetch_one(&state.pool)
    .await
    .map_err(|e| AppError::bad_request(format!("BPMN 导入失败: {e}")))?;
    Ok(Json(ApiResponse::new(json!({ "id": id, "name": name, "stepCount": steps.len() }))))
}

// ==================== 节点注册表（前端属性面板自动渲染） ====================

/// 返回所有可用节点类型及其参数 schema，前端按 widget 自动渲染表单。
/// 新增节点类型只需在此处注册 schema，前端无需改动。
async fn flow_node_types(
    _user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    Ok(Json(ApiResponse::new(vec![
        json!({
            "type": "llm", "name": "AI 处理", "icon": "sparkles", "color": "#6a5acd",
            "fields": [
                { "key": "modelId", "label": "模型", "widget": "model_select", "required": true },
                { "key": "systemPrompt", "label": "系统提示词", "widget": "textarea", "default": "" },
                { "key": "userPrompt", "label": "用户提示词", "widget": "textarea_with_vars", "required": true,
                  "placeholder": "分析 {{payload.fieldName}} 的风险" },
                { "key": "temperature", "label": "温度", "widget": "slider", "min": 0, "max": 2, "step": 0.1, "default": 0.7 },
                { "key": "maxTokens", "label": "最大 Token", "widget": "number", "default": 4096 },
                { "key": "outputFormat", "label": "输出格式", "widget": "select", "options": ["text", "json"], "default": "text" },
                { "key": "outputKey", "label": "输出变量名", "widget": "text", "default": "llm_output" }
            ]
        }),
        json!({
            "type": "knowledge", "name": "知识检索", "icon": "book", "color": "#20b2aa",
            "fields": [
                { "key": "knowledgeIds", "label": "知识库", "widget": "knowledge_multiselect", "required": true },
                { "key": "query", "label": "检索内容", "widget": "textarea_with_vars", "required": true,
                  "placeholder": "{{payload.resourceType}} {{payload.ecsName}}" },
                { "key": "topK", "label": "Top K", "widget": "number", "default": 5 },
                { "key": "outputKey", "label": "输出变量名", "widget": "text", "default": "kb_context" }
            ]
        }),
        json!({
            "type": "agent", "name": "AI Agent", "icon": "bot", "color": "#ff1493",
            "fields": [
                { "key": "modelId", "label": "模型", "widget": "model_select", "required": true },
                { "key": "systemPrompt", "label": "系统提示词", "widget": "textarea", "default": "你是运维助手" },
                { "key": "userPrompt", "label": "用户提示词", "widget": "textarea_with_vars", "required": true },
                { "key": "toolIds", "label": "可用工具", "widget": "tool_multiselect" },
                { "key": "maxIterations", "label": "最大迭代", "widget": "number", "default": 5 },
                { "key": "outputKey", "label": "输出变量名", "widget": "text", "default": "agent_result" }
            ]
        }),
        json!({
            "type": "approval", "name": "人工审批", "icon": "user-check", "color": "#fa8c16",
            "fields": [
                { "key": "assignee.role", "label": "审批角色", "widget": "text", "default": "super_admin" },
                { "key": "assignee.multi", "label": "审批模式", "widget": "select", "options": ["any", "all"], "default": "any" },
                { "key": "timeoutHours", "label": "超时(小时)", "widget": "number" },
                { "key": "onTimeout", "label": "超时策略", "widget": "select", "options": ["escalate_notify", "auto_reject"] }
            ]
        }),
        json!({
            "type": "manual", "name": "人工执行", "icon": "hand", "color": "#52c41a",
            "fields": [
                { "key": "assignee.role", "label": "执行角色", "widget": "text", "default": "super_admin" }
            ]
        }),
        json!({
            "type": "auto", "name": "自动动作", "icon": "zap", "color": "#1677ff",
            "fields": [
                { "key": "action", "label": "动作", "widget": "select", "required": true,
                  "options": ["http_request", "start_flow", "firewall_push", "trigger_scan", "create_ticket", "set_context", "check_risk_port", "allocate_terminal_ip", "register_terminal", "update_terminal", "ticket_approve", "ticket_provision", "ticket_deliver"] },
                { "key": "params", "label": "参数 JSON", "widget": "json_editor" }
            ]
        }),
        json!({
            "type": "http", "name": "HTTP 请求", "icon": "🌐", "color": "#13c2c2",
            "fields": [
                { "key": "method", "label": "方法", "widget": "select", "required": true,
                  "options": ["GET", "POST", "PUT", "DELETE"], "default": "GET" },
                { "key": "url", "label": "请求地址", "widget": "textarea_with_vars", "required": true,
                  "placeholder": "https://example.com/api?kw={{payload.ecsName}}" },
                { "key": "headers", "label": "请求头 JSON", "widget": "json_editor" },
                { "key": "body", "label": "请求体", "widget": "textarea_with_vars" },
                { "key": "timeoutSeconds", "label": "超时(秒)", "widget": "number", "default": 30 },
                { "key": "successStatus", "label": "预期成功状态码", "widget": "text",
                  "placeholder": "如 200 或 200,204，缺省 2xx" }
            ]
        }),
        json!({
            "type": "notification", "name": "通知", "icon": "bell", "color": "#8c8c8c",
            "fields": [
                { "key": "assignee.role", "label": "通知角色", "widget": "text", "default": "super_admin" }
            ]
        }),
        json!({
            "type": "ticket_wait", "name": "等待工单", "icon": "clock", "color": "#722ed1",
            "fields": [
                { "key": "ticketId", "label": "工单 ID", "widget": "number" },
                { "key": "ticketIdFrom", "label": "从上下文取 ID", "widget": "text", "placeholder": "ticket_id" }
            ]
        }),
    ])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bpmn_condition_maps_all_operators() {
        let parse = |expr: &str| bpmn_condition_to_when(expr).unwrap();
        assert_eq!(
            parse("${amount > 1000}"),
            json!({"field":"amount","op":"gt","value":1000})
        );
        assert_eq!(
            parse("${amount >= 1000.5}"),
            json!({"field":"amount","op":"gte","value":1000.5})
        );
        assert_eq!(
            parse("${count < 5}"),
            json!({"field":"count","op":"lt","value":5})
        );
        assert_eq!(
            parse("${count <= 0}"),
            json!({"field":"count","op":"lte","value":0})
        );
        assert_eq!(
            parse("${status == 'approved'}"),
            json!({"field":"status","op":"eq","value":"approved"})
        );
        assert_eq!(
            parse("${status != \"rejected\"}"),
            json!({"field":"status","op":"ne","value":"rejected"})
        );
        // 非 ${} 包裹的裸表达式同样解析（宽容输入）
        assert_eq!(
            parse("riskLevel == high"),
            json!({"field":"riskLevel","op":"eq","value":"high"})
        );
        // 值里的数字/字符串分型
        assert_eq!(
            parse("${port == 8080}"),
            json!({"field":"port","op":"eq","value":8080})
        );
    }

    #[test]
    fn bpmn_condition_invalid_falls_back_to_none() {
        // 无运算符
        assert_eq!(bpmn_condition_to_when("${just_a_field}"), None);
        // 单个 = 不在支持列表
        assert_eq!(bpmn_condition_to_when("${a = b}"), None);
        // === 非标准运算符
        assert_eq!(bpmn_condition_to_when("${a === b}"), None);
        // 空表达式
        assert_eq!(bpmn_condition_to_when(""), None);
        assert_eq!(bpmn_condition_to_when("${}"), None);
        // 缺字段 / 缺值
        assert_eq!(bpmn_condition_to_when("${ == 5}"), None);
        assert_eq!(bpmn_condition_to_when("${a > }"), None);
    }

    #[test]
    fn bpmn_import_maps_condition_expression_to_when() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL"
             xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <process id="risk" name="风险审批">
    <startEvent id="start"/>
    <userTask id="triage" name="初审"/>
    <exclusiveGateway id="gate" name="金额判断"/>
    <userTask id="big" name="大额审批"/>
    <userTask id="small" name="小额直达"/>
    <endEvent id="end"/>
    <sequenceFlow id="f1" sourceRef="start" targetRef="triage"/>
    <sequenceFlow id="f2" sourceRef="triage" targetRef="gate"/>
    <sequenceFlow id="f3" sourceRef="gate" targetRef="big">
      <conditionExpression xsi:type="tFormalExpression">${amount &gt; 1000}</conditionExpression>
    </sequenceFlow>
    <sequenceFlow id="f4" sourceRef="gate" targetRef="small">
      <conditionExpression xsi:type="tFormalExpression">${amount &lt;= 1000}</conditionExpression>
    </sequenceFlow>
    <sequenceFlow id="f5" sourceRef="big" targetRef="end"/>
    <sequenceFlow id="f6" sourceRef="small" targetRef="end"/>
  </process>
</definitions>"#;
        let (_, elements, flows) = parse_bpmn(xml).unwrap();
        let steps = bpmn_to_steps(&elements, &flows).unwrap();
        // gate → big 边带 when（gt 1000）；gate → small 边带 when（lte 1000）。
        let gate = steps
            .iter()
            .find(|s| s["key"] == "s2")
            .expect("gateway step s2");
        let next = gate["next"].as_array().unwrap();
        assert_eq!(next.len(), 2);
        assert_eq!(
            next[0],
            json!({"to":"s3","when":{"field":"amount","op":"gt","value":1000}})
        );
        assert_eq!(
            next[1],
            json!({"to":"s4","when":{"field":"amount","op":"lte","value":1000}})
        );
        // 无条件边保持 {"to": ...} 原样。
        let triage = steps
            .iter()
            .find(|s| s["key"] == "s1")
            .expect("task step s1");
        assert_eq!(triage["next"], json!([{"to":"s2"}]));
        // 导入产物整体通过定义校验（含 next 引用与环检测）。
        let definition = json!({"steps": steps});
        assert!(super::super::engine::validate_definition(&definition).is_ok());
    }
}
