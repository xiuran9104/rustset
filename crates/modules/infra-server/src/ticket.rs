mod expiry;
pub(crate) mod provisioning;
pub mod repository;
pub(crate) use provisioning::load_platform_target;

use rustset_framework_database::{DbPool};
use rustset_framework_database::DbTransaction;
use crate::{
    InfraState, QueryParams, TableSpec, id_param, tenant_soft_delete, tenant_table_create,
    tenant_table_list, tenant_table_page, tenant_table_update,
};
use aide::axum::ApiRouter;
use aide::axum::routing::{delete, get, post, put};
use axum::{
    Json,
    extract::{Query, State},
};
use chrono::Utc;
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_tenant::TenantContext;
use rustset_framework_web::AppError;
use rustset_infra_api::{
    ApproveResourceTicketRequest, CreateApprovalRuleRequest, CreateResourceTicketRequest,
    DeliverResourceTicketRequest, ProvisionResourceTicketRequest, UpdateApprovalRuleRequest,
    UpdateResourceTicketRequest,
};
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashMap;
use tracing::warn;

const TICKET: TableSpec = TableSpec {
    table: "infra_resource_ticket",
    seq: "infra_resource_ticket_seq",
};

const APPROVAL_RULE: TableSpec = TableSpec {
    table: "infra_approval_rule",
    seq: "infra_approval_rule_seq",
};

pub(crate) fn start_expiry_scanner(pool: DbPool) {
    expiry::start(pool);
}

/// 供资源写入路径调用：绑定了已归档业务应用时复活（含名下网络策略）。
pub(crate) async fn resurrect_bound_application(
    pool: &DbPool,
    tenant_id: i64,
    application_id: i64,
) {
    provisioning::resurrect_application_if_archived(pool, tenant_id, application_id).await;
}

pub fn routes() -> ApiRouter<InfraState> {
    ApiRouter::new()
        .api_route("/infra/resource-ticket/page", get(page))
        .api_route("/infra/resource-ticket/get", get(get_one))
        .api_route("/infra/resource-ticket/create", post(create))
        .api_route("/infra/resource-ticket/update", put(update))
        .api_route("/infra/resource-ticket/delete", delete(delete_one))
        .api_route("/infra/resource-ticket/delete-list", delete(delete_list))
        .api_route("/infra/resource-ticket/{id}/approve", post(approve))
        .api_route("/infra/resource-ticket/{id}/provision", post(provision))
        .api_route("/infra/resource-ticket/{id}/deliver", post(deliver))
        .api_route(
            "/infra/resource-ticket/{id}/attachments",
            get(attachments),
        )
        .api_route("/infra/approval-rule/page", get(rule_page))
        .api_route("/infra/approval-rule/list", get(rule_list))
        .api_route("/infra/approval-rule/create", post(rule_create))
        .api_route("/infra/approval-rule/update", put(rule_update))
        .api_route("/infra/approval-rule/delete", delete(rule_delete))
}

async fn page(
    State(s): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    repository::page(&s.pool, &TenantContext::from_user(&user)?, p).await
}
async fn get_one(
    State(s): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    Ok(Json(ApiResponse::new(
        repository::get(&s.pool, &TenantContext::from_user(&user)?, id_param(&p)?).await?,
    )))
}

async fn create(
    State(s): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<CreateResourceTicketRequest>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let contract_file_ids = request
        .contract_file_ids
        .clone()
        .filter(|ids| !ids.is_empty());
    let mut payload = serde_json::to_value(request)
        .map_err(|_| AppError::bad_request("invalid resource ticket"))?;
    if let Some(obj) = payload.as_object_mut() {
        obj.retain(|_, value| !value.is_null());
        if let Some(Value::Bool(enabled)) = obj.get("hasSecurityProduct").cloned() {
            obj.insert(
                "hasSecurityProduct".to_string(),
                Value::Number((enabled as i32).into()),
            );
        }
        obj.entry("ticketStatus".to_string())
            .or_insert(Value::String("pending_approval".to_string()));
        if obj.get("resourceType").and_then(Value::as_str) == Some("network") {
            // 网络策略申请：端口命中高危规则时置为 high 风险，供网络管理员审批参考
            let port_text = ["fwDestPort", "fwSourcePort"]
                .iter()
                .filter_map(|key| obj.get(*key).and_then(Value::as_str))
                .find(|value| !value.is_empty())
                .unwrap_or_default()
                .to_string();
            if let Some(port) = port_text.split(['-', ',']).next().and_then(|p| p.trim().parse::<i32>().ok()) {
                let matched: Option<String> = sqlx::query_scalar(
                    "SELECT name FROM infra_high_risk_port_rule
                     WHERE enabled AND deleted=0 AND port_start<=$1 AND port_end>=$1
                     ORDER BY id LIMIT 1",
                )
                .bind(port)
                .fetch_optional(&s.pool)
                .await
                .ok()
                .flatten();
                if let Some(rule_name) = matched {
                    obj.insert("riskLevel".to_string(), Value::String("high".to_string()));
                    tracing::info!(rule_name, port,
                        "network ticket flagged high risk by port rule");
                }
            }
        }
        let now = Utc::now().format("%Y-%m-%d %H:%M").to_string();
        obj.entry("createTime".to_string())
            .or_insert(Value::String(now.clone()));
        obj.entry("updateTime".to_string())
            .or_insert(Value::String(now));
        obj.entry("deliveryStatus".to_string())
            .or_insert(Value::String("未交付".to_string()));
        obj.entry("ticketType".to_string())
            .or_insert(Value::String("create".to_string()));
        obj.entry("riskLevel".to_string())
            .or_insert(Value::String("normal".to_string()));
        obj.entry("approvalStage".to_string())
            .or_insert(Value::Number(1.into()));
        obj.entry("approvalTotal".to_string())
            .or_insert(Value::Number(1.into()));
        obj.entry("currentApprovalRole".to_string())
            .or_insert(Value::String("资源管理员".to_string()));
        obj.entry("createdBy".to_string())
            .or_insert(Value::String(user.username.clone()));
        obj.entry("applicantName".to_string())
            .or_insert(Value::String(user.username.clone()));
        // 客户=申请人：政务云场景提单人就是资源归属人，无需替谁申请。
        // 用户名跨租户不唯一：租户优先命中（同 dept::resolve_user_dept_id 语义）。
        let customer_id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM system_users
             WHERE username=$1 AND deleted=0
             ORDER BY (tenant_id=$2) DESC, id LIMIT 1",
        )
        .bind(&user.username)
        .bind(tenant.id())
        .fetch_optional(&s.pool)
        .await
        .ok()
        .flatten();
        obj.entry("customerUserId".to_string())
            .or_insert(json!(customer_id));
        obj.entry("customerName".to_string())
            .or_insert(Value::String(user.username.clone()));
    }
    let (Json(created), inserted) = repository::create(&s.pool, &tenant, payload).await?;
    let Ok(id) = created.data.parse::<i64>() else {
        return Ok(Json(created));
    };
    if let Some(ids) = contract_file_ids.as_deref() {
        bind_ticket_files(&s.pool, tenant.id(), id, ids, "contract", &user.username).await?;
    }
    let mut auto_approved = false;
    if inserted && let Some(rule) = match_approval_rule(&s, &tenant, id).await? {
        apply_auto_approval(&s, &tenant, id, &rule).await?;
        auto_approved = true;
    }
    // 原生流程：未命中自动审批规则的工单一律启动「资源工单审批流程（台账
    // 触发）」，流程即审批权威（替代已退役的 FLOW_TICKET_MODE 影子机制）。
    if inserted && !auto_approved {
        start_ticket_approval_flow(&s, &tenant, id).await;
    }
    Ok(Json(created))
}

/// 工单创建钩子：查启用的「资源工单审批流程（台账触发）」并启动实例
/// （payload=工单 JSON，biz 绑定）。幂等：同 biz_type+biz_id 已有实例则
/// 跳过。失败只告警不阻断工单创建。
async fn start_ticket_approval_flow(s: &InfraState, tenant: &TenantContext, ticket_id: i64) {
    let result: Result<(), String> = async {
        let existing: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM infra_flow_instance
             WHERE biz_type='ticket' AND biz_id=$1 AND tenant_id=$2 AND deleted=0",
        )
        .bind(ticket_id.to_string())
        .bind(tenant.id())
        .fetch_one(&s.pool)
        .await
        .map_err(|e| e.to_string())?;
        if existing > 0 {
            return Ok(());
        }
        let definition = sqlx::query(
            "SELECT id, name, definition, version FROM infra_flow_definition
             WHERE name='资源工单审批流程（台账触发）' AND tenant_id=$1 AND deleted=0 AND status=0",
        )
        .bind(tenant.id())
        .fetch_optional(&s.pool)
        .await
        .map_err(|e| e.to_string())?;
        let Some(definition) = definition else { return Ok(()) };
        let mut payload = repository::get(&s.pool, tenant, ticket_id)
            .await
            .map_err(|e| e.message().to_string())?;
        // 台账触发的 payload 即工单 JSON；department 供通知模板占位符。
        if let Some(object) = payload.as_object_mut() {
            object
                .entry("department".to_string())
                .or_insert_with(|| Value::String(String::new()));
        }
        let instance_id = super::workflow::instance::start_instance(
            s,
            tenant,
            definition.get::<i64, _>("id"),
            &definition.get::<String, _>("name"),
            definition.get::<i32, _>("version"),
            &(definition.get::<Value, _>("definition")),
            Some(format!("工单 #{ticket_id} 审批流程")),
            payload,
            "ticket",
            &ticket_id.to_string(),
            "system:ticket-hook",
        )
        .await
        .map_err(|e| e.message().to_string())?;
        // 首轮推进：激活审批步骤并发待办通知（影子机制遗留的启动不推进
        // 依赖 runner 兜底，原生路径立即推进缩短待办延迟）。
        super::workflow::engine::advance(s, tenant, instance_id).await;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::warn!(ticket_id, %error, "failed to start ticket approval flow");
    }
}

/// The first enabled rule whose resource type matches (empty = any) and
/// whose thresholds all cover the ticket.
async fn match_approval_rule(
    s: &InfraState,
    tenant: &TenantContext,
    ticket_id: i64,
) -> Result<Option<Value>, AppError> {
    let ticket = repository::get(&s.pool, tenant, ticket_id).await?;
    let rows = sqlx::query(
        "SELECT id, name, resource_type, max_cpu_cores, max_memory_gb, max_resource_count, auto_provision
         FROM infra_approval_rule WHERE tenant_id=$1 AND deleted = 0 AND status = 0 ORDER BY id",
    )
    .bind(tenant.id())
    .fetch_all(&s.pool)
    .await
    .map_err(|_| AppError::internal("failed to read approval rules"))?;
    for row in rows {
        let resource_type: String = row.get("resource_type");
        let ticket_type = ticket
            .get("resourceType")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !resource_type.is_empty() && resource_type != ticket_type {
            continue;
        }
        let within = |ticket_key: &str, column: &str| -> bool {
            let limit: Option<i32> = row.get(column);
            match limit {
                None => true,
                Some(limit) => ticket
                    .get(ticket_key)
                    .and_then(Value::as_i64)
                    .map(|value| value <= limit as i64)
                    .unwrap_or(true),
            }
        };
        if !within("cpuCores", "max_cpu_cores")
            || !within("memoryGb", "max_memory_gb")
            || !within("resourceCount", "max_resource_count")
        {
            continue;
        }
        let auto_provision: bool = row.get("auto_provision");
        return Ok(Some(json!({
            "id": row.get::<i64, _>("id"),
            "name": row.get::<String, _>("name"),
            "autoProvision": auto_provision,
        })));
    }
    Ok(None)
}

async fn apply_auto_approval(
    s: &InfraState,
    tenant: &TenantContext,
    id: i64,
    rule: &Value,
) -> Result<(), AppError> {
    let now = Utc::now().format("%Y-%m-%d %H:%M").to_string();
    let rule_name = rule.get("name").and_then(Value::as_str).unwrap_or("rule");
    let ticket = repository::get(&s.pool, tenant, id).await?;
    // 新建类工单走开通/交付流水线；针对既有资源的工单（变更/停机/回收）
    // 没有开通环节，审批通过即为执行完成，并立即回写台账状态形成闭环。
    let new_status = approved_next_status(&ticket);
    sqlx::query(
        "UPDATE infra_resource_ticket
         SET ticket_status=$2, approver=$3, approve_time=$4,
             approve_comment=$5, update_time=now()
         WHERE id=$1 AND tenant_id=$6 AND deleted=0",
    )
    .bind(id)
    .bind(new_status)
    .bind(format!("auto:{rule_name}"))
    .bind(&now)
    .bind(format!("命中自动审批规则 {rule_name}"))
    .bind(tenant.id())
    .execute(&s.pool)
    .await
    .map_err(|_| AppError::internal("failed to auto-approve"))?;
    if new_status == "delivered" {
        provisioning::apply_resource_side_effect(s, tenant, &ticket).await;
        return Ok(());
    }
    if new_status == "pending_provision"
        && rule
            .get("autoProvision")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        // A failed auto-provision must not fail ticket creation; the
        // ticket stays pending_provision with the failure recorded.
        if let Err(error) =
            provisioning::run(s, tenant, id, &format!("auto:{rule_name}"), &json!({})).await
        {
            warn!(error = ?error, ticket = id, "auto-provision failed");
        }
    }
    Ok(())
}

async fn update(
    State(s): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<UpdateResourceTicketRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let mut p = serde_json::to_value(request)
        .map_err(|_| AppError::bad_request("invalid resource ticket update"))?;
    if let Some(object) = p.as_object_mut()
        && let Some(Value::Bool(enabled)) = object.get("hasSecurityProduct").cloned()
    {
        object.insert(
            "hasSecurityProduct".to_string(),
            Value::Number((enabled as i32).into()),
        );
    }
    repository::update(&s.pool, &TenantContext::from_user(&user)?, p).await
}
async fn delete_one(
    State(s): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    repository::delete(&s.pool, &TenantContext::from_user(&user)?, &[id_param(&p)?]).await
}
async fn delete_list(
    State(s): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let ids = p
        .get("ids")
        .ok_or_else(|| AppError::bad_request("ids are required"))?
        .split(',')
        .map(|id| id.trim().parse::<i64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| AppError::bad_request("invalid ticket IDs"))?;
    repository::delete(&s.pool, &TenantContext::from_user(&user)?, &ids).await
}

/// 工单审批内核（HTTP handler 与流程引擎共用）。
/// 状态 UPDATE + 防火墙自动化 + 既有资源回写，返回 (新状态, 工单快照)。
pub(crate) async fn approve_core(
    s: &InfraState,
    tenant: &TenantContext,
    id: i64,
    operator: &str,
    approved: bool,
    comment: Option<&str>,
) -> Result<(&'static str, Value), AppError> {
    let now = Utc::now().format("%Y-%m-%d %H:%M").to_string();
    let ticket = repository::get(&s.pool, tenant, id).await?;
    if ticket.get("ticketStatus").and_then(|v| v.as_str()) != Some("pending_approval") {
        return Err(AppError::bad_request("只能审批待审批状态的工单"));
    }
    // 变更/停机/回收类工单审批通过即执行完成，并回写目标资源状态；
    // 云资源新建进入开通（provision），物理资源新建直接进入待交付。
    let new_status = if !approved {
        "rejected"
    } else {
        approved_next_status(&ticket)
    };
    sqlx::query("UPDATE infra_resource_ticket SET ticket_status=$2, approver=$3, approve_time=$4, approve_comment=$5, update_time=now() WHERE id=$1 AND tenant_id=$6 AND deleted=0")
        .bind(id).bind(new_status).bind(operator).bind(&now).bind(comment)
        .bind(tenant.id()).execute(&s.pool).await.map_err(|_| AppError::internal("failed"))?;
    // 防火墙策略自动化：网络工单审批后即触发（无论去向状态）
    if approved && ticket.get("resourceType").and_then(Value::as_str) == Some("network") {
            let decision = crate::automation::decide(
                &s.pool, tenant.id(), "firewall_provision",
            ).await;
            match decision {
                crate::automation::AutomationDecision::Auto(config) => {
                    let timer = crate::automation::AutoTimer::start();
                    if let Some(req) = crate::automation::firewall::extract_policy_request(&ticket) {
                        let result = crate::automation::firewall::execute_policy(&s.pool, tenant.id(), config.scope_config.as_deref().unwrap_or(""), &req).await;
                        let elapsed = timer.elapsed_ms();
                        if result.success {
                            crate::automation::on_success(&s.pool, tenant.id(), "firewall_provision").await;
                        } else {
                            crate::automation::on_failure(&s.pool, tenant.id(), "firewall_provision", &result.detail).await;
                        }
                        crate::automation::audit(
                            &s.pool, tenant.id(), "firewall_provision", Some(id),
                            "auto_provision",
                            if result.success { "executed" } else { "failed" },
                            &result.detail, Some(elapsed),
                            Some(&req.policy_name),
                        ).await;
                    }
                }
                _ => {
                    // 开关关闭或熔断 → 审计留痕，工单留在待下发由人工执行
                    crate::automation::audit(
                        &s.pool, tenant.id(), "firewall_provision", Some(id),
                        "auto_provision", "skipped_manual",
                        "自动化开关关闭或熔断，由网络管理员人工下发", None, None,
                    ).await;
                }
            }
        }
    if approved && new_status == "delivered" {
        provisioning::apply_resource_side_effect(s, tenant, &ticket).await;
    }
    // 防火墙策略撤除：回收工单审批通过后联动（与下发分支对称）。
    // 策略不会随 valid_until 自动过期，不撤则永久残留；撤除失败/无法
    // 定位原工单时审计留痕，不阻塞台账流转。
    if approved && ticket.get("ticketType").and_then(Value::as_str) == Some("reclaim")
        && ticket.get("resourceType").and_then(Value::as_str) == Some("network")
    {
        crate::automation::firewall::revoke_policy_for_reclaim(
            &s.pool,
            tenant.id(),
            id,
        )
        .await;
    }
    Ok((new_status, ticket))
}

async fn approve(
    State(s): State<InfraState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    user: CurrentUser,
    Json(payload): Json<ApproveResourceTicketRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let (new_status, _) = approve_core(
        &s, &tenant, id, &user.username, payload.approved, payload.comment.as_deref(),
    ).await?;
    Ok(Json(ApiResponse::new(
        json!({"message": if payload.approved { "工单审批通过" } else { "工单已拒绝" }, "id": id, "ticketStatus": new_status}),
    )))
}

/// 审批通过后的流转去向：
/// - 云资源新建 → pending_provision（走 OpenTofu 开通）
/// - 物理资源新建 → pending_delivery（无开通环节，等待上架交付）
/// - 既有资源工单（变更/停机/回收）→ delivered（执行完成并回写台账）
pub(crate) fn approved_next_status(ticket: &Value) -> &'static str {
    let ticket_type = ticket
        .get("ticketType")
        .and_then(Value::as_str)
        .unwrap_or("create");
    if ticket_type != "create" {
        return "delivered";
    }
    match ticket.get("resourceType").and_then(Value::as_str) {
        Some("physical") | Some("network") => "pending_delivery",
        _ => "pending_provision",
    }
}

/// 闭环回写：针对既有资源的工单审批通过后，把台账行的状态推进到位。
/// - 停机：云资源 → 已停止，物理资源 → offline
/// - 回收：两类资源 → retired（已退役）
/// - 变更：只修改配置，不改状态（变更内容记录在工单上）
async fn provision(
    State(s): State<InfraState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    user: CurrentUser,
    Json(payload): Json<ProvisionResourceTicketRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let payload = serde_json::to_value(payload)
        .map_err(|_| AppError::bad_request("invalid provision request"))?;
    Ok(Json(ApiResponse::new(
        provisioning::run(&s, &tenant, id, &user.username, &payload).await?,
    )))
}

/// Real provisioning: resolve cloud credentials, render the tofu workspace,
/// run init/apply, record logs/outputs on the ticket, write the result into
/// CMDB, and advance the ticket on success.
async fn rule_page(
    State(s): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    tenant_table_page(
        &s.pool,
        TenantContext::from_user(&user)?.id(),
        APPROVAL_RULE,
        p,
    )
    .await
}
async fn rule_list(
    State(s): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    tenant_table_list(
        &s.pool,
        TenantContext::from_user(&user)?.id(),
        APPROVAL_RULE,
    )
    .await
}
async fn rule_create(
    State(s): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<CreateApprovalRuleRequest>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    validate_rule(&request)?;
    let mut payload = serde_json::to_value(request)
        .map_err(|_| AppError::bad_request("invalid approval rule"))?;
    let object = payload
        .as_object_mut()
        .expect("request serializes as object");
    object.insert("creator".into(), Value::String(user.username.clone()));
    object.insert("updater".into(), Value::String(user.username.clone()));
    tenant_table_create(
        &s.pool,
        TenantContext::from_user(&user)?.id(),
        APPROVAL_RULE,
        payload,
    )
    .await
}
async fn rule_update(
    State(s): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<UpdateApprovalRuleRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    validate_rule(&request.rule)?;
    let mut payload = serde_json::to_value(request)
        .map_err(|_| AppError::bad_request("invalid approval rule"))?;
    payload
        .as_object_mut()
        .expect("request serializes as object")
        .insert("updater".into(), Value::String(user.username.clone()));
    tenant_table_update(
        &s.pool,
        TenantContext::from_user(&user)?.id(),
        APPROVAL_RULE,
        payload,
    )
    .await
}

fn validate_rule(rule: &CreateApprovalRuleRequest) -> Result<(), AppError> {
    if rule.name.trim().is_empty() || rule.name.chars().count() > 128 {
        return Err(AppError::bad_request("规则名称需要 1-128 个字符"));
    }
    if rule.resource_type.chars().count() > 64
        || [
            rule.max_cpu_cores,
            rule.max_memory_gb,
            rule.max_resource_count,
        ]
        .into_iter()
        .flatten()
        .any(|value| value < 0)
    {
        return Err(AppError::bad_request("规则上限必须是非负整数"));
    }
    if !matches!(rule.status, 0 | 1) {
        return Err(AppError::bad_request("规则状态必须是 0 或 1"));
    }
    Ok(())
}
async fn rule_delete(
    State(s): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &s.pool,
        TenantContext::from_user(&user)?.id(),
        APPROVAL_RULE.table,
        &[id_param(&p)?],
    )
    .await
}

/// 工单交付内核（HTTP handler 与流程引擎共用）。
/// 状态 UPDATE + 台账落行 + 交付附件绑定，同事务。
pub(crate) async fn deliver_core(
    s: &InfraState,
    tenant: &TenantContext,
    id: i64,
    operator: &str,
    comment: Option<&str>,
    file_ids: Option<&[i64]>,
) -> Result<(), AppError> {
    let now = Utc::now().format("%Y-%m-%d %H:%M").to_string();
    let ticket = repository::get(&s.pool, tenant, id).await?;
    if ticket.get("ticketStatus").and_then(|v| v.as_str()) != Some("pending_delivery") {
        return Err(AppError::bad_request("只能交付待交付状态的工单"));
    }
    let mut tx = s
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin delivery"))?;
    sqlx::query("UPDATE infra_resource_ticket SET ticket_status='delivered', delivery_status='已交付', deliverer=$2, deliver_time=$3, deliver_comment=$4, update_time=now() WHERE id=$1 AND tenant_id=$5 AND deleted=0")
        .bind(id).bind(operator).bind(&now).bind(comment)
        .bind(tenant.id()).execute(&mut *tx).await.map_err(|_| AppError::internal("failed"))?;
    // 闭环：新建类工单交付完成后，自动在业务资源台账落一条对应记录，
    // 与工单状态更新同事务，避免"交付了但台账没有"的半程状态。
    if ticket
        .get("ticketType")
        .and_then(Value::as_str)
        .unwrap_or("create")
        == "create"
    {
        insert_delivered_ledger_row(&mut tx, tenant, &ticket, operator).await?;
    }
    // 交付材料（验收报告、配置清单等）与状态更新同事务绑定。
    if let Some(ids) = file_ids.filter(|ids| !ids.is_empty()) {
        bind_ticket_files(&mut *tx, tenant.id(), id, ids, "delivery", operator).await?;
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit delivery"))?;
    Ok(())
}

async fn deliver(
    State(s): State<InfraState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    user: CurrentUser,
    Json(payload): Json<DeliverResourceTicketRequest>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    deliver_core(
        &s,
        &tenant,
        id,
        &user.username,
        payload.comment.as_deref(),
        payload.file_ids.as_deref(),
    )
    .await?;
    Ok(Json(ApiResponse::new(
        json!({"message": "工单交付完成", "id": id, "ticketStatus": "delivered"}),
    )))
}

/// 把已上传的 infra_file 绑定为工单附件；文件 ID 必须全部真实存在，
/// 任一缺失则拒绝整批。
async fn bind_ticket_files<'e, E>(
    executor: E,
    tenant_id: i64,
    ticket_id: i64,
    file_ids: &[i64],
    kind: &str,
    operator: &str,
) -> Result<(), AppError>
where
    E: sqlx::PgExecutor<'e>,
{
    let result = sqlx::query(
        "INSERT INTO infra_resource_ticket_attachment
         (id, ticket_id, file_id, kind, creator, updater, tenant_id)
         SELECT nextval('infra_resource_ticket_attachment_seq'), $1, f.file_id, $3, $4, $4, $5
         FROM (SELECT DISTINCT unnest($2::bigint[]) AS file_id) f
         JOIN infra_file file ON file.id = f.file_id AND file.deleted = 0",
    )
    .bind(ticket_id)
    .bind(file_ids)
    .bind(kind)
    .bind(operator)
    .bind(tenant_id)
    .execute(executor)
    .await
    .map_err(|_| AppError::internal("failed to bind ticket attachment"))?;
    if result.rows_affected() as usize != file_ids.len() {
        return Err(AppError::bad_request("部分附件文件不存在或已删除"));
    }
    Ok(())
}

/// 工单附件清单（含文件名、下载地址、类型和大小），按绑定顺序返回。
async fn attachments(
    State(state): State<InfraState>,
    axum::extract::Path(id): axum::extract::Path<i64>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT coalesce(json_agg(row_to_json(t)), '[]'::json) FROM (
             SELECT a.id, a.kind, a.create_time AS \"createTime\",
                    f.id AS \"fileId\", f.name, f.url, f.type AS \"fileType\", f.size
             FROM infra_resource_ticket_attachment a
             JOIN infra_file f ON f.id = a.file_id AND f.deleted = 0
             WHERE a.ticket_id = $1 AND a.tenant_id = $2 AND a.deleted = 0
             ORDER BY a.id
         ) t",
    )
    .bind(id)
    .bind(tenant.id())
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to load ticket attachments"))?;
    Ok(Json(ApiResponse::new(
        rows.as_array().cloned().unwrap_or_default(),
    )))
}

/// 把一张已交付的新建工单按资源类型写进对应台账
/// （`infra_cloud_resource` 或 `infra_physical_resource`）。
async fn insert_delivered_ledger_row(
    tx: &mut DbTransaction<'_>,
    tenant: &TenantContext,
    ticket: &Value,
    operator: &str,
) -> Result<(), AppError> {
    let ticket_id = ticket.get("id").and_then(Value::as_i64).unwrap_or_default();
    let str_field = |key: &str| {
        ticket
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or_default()
            .to_string()
    };
    let i32_field = |key: &str| -> i32 {
        ticket
            .get(key)
            .and_then(Value::as_i64)
            .map(|value| value as i32)
            .unwrap_or(0)
    };
    let opt_i64_field = |key: &str| -> Option<i64> { ticket.get(key).and_then(Value::as_i64) };
    let opt_str_field = |key: &str| -> Option<String> {
        ticket
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let resource_type = {
        let value = str_field("resourceType");
        if value.is_empty() {
            "cloud".to_string()
        } else {
            value
        }
    };
    // 部门绑定（0081）：使用人 → 部门；未绑使用人时按申请人/创建人用户名
    // 租户优先解析（resolve_user_dept_id 同款语义，此处事务内联查询）。
    let dept_id: Option<i64> = match opt_i64_field("customerUserId") {
        Some(user_id) => {
            sqlx::query_scalar::<_, Option<i64>>(
                "SELECT dept_id FROM system_users WHERE id=$1 AND deleted=0",
            )
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| AppError::internal("failed to read user dept"))?
            .flatten()
        }
        None => {
            let username = str_field("applicantName");
            let username = if username.is_empty() {
                str_field("createdBy")
            } else {
                username
            };
            if username.is_empty() {
                None
            } else {
                sqlx::query_scalar::<_, i64>(
                    "SELECT dept_id FROM system_users
                     WHERE username=$1 AND deleted=0 AND dept_id IS NOT NULL
                     ORDER BY (tenant_id=$2) DESC, id LIMIT 1",
                )
                .bind(username)
                .bind(tenant.id())
                .fetch_optional(&mut **tx)
                .await
                .map_err(|_| AppError::internal("failed to read user dept"))?
            }
        }
    };
    // 归属兜底：工单未绑应用但带了应用名时，按同租户名称认领或自动建户。
    let application_id = match opt_i64_field("applicationId") {
        Some(id) => Some(id),
        None => {
            let name = str_field("applicationName");
            if name.is_empty() {
                None
            } else {
                let app_id = sqlx::query_scalar::<_, i64>(
                    "SELECT id FROM infra_business_application
                     WHERE tenant_id=$1 AND name=$2 AND deleted=0
                     ORDER BY id LIMIT 1",
                )
                .bind(tenant.id())
                .bind(&name)
                .fetch_optional(&mut **tx)
                .await
                .map_err(|_| AppError::internal("failed to look up application"))?;
                match app_id {
                    Some(existing) => Some(existing),
                    None => Some(sqlx::query_scalar::<_, i64>(
                        "INSERT INTO infra_business_application
                         (id, name, description, dept_id, creator, updater, tenant_id)
                         VALUES (nextval('infra_business_application_seq'), $1,
                                 '由资源工单自动建户', $2, 'system', 'system', $3)
                         RETURNING id",
                    )
                    .bind(&name)
                    .bind(dept_id)
                    .bind(tenant.id())
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|_| AppError::internal("failed to create application"))?),
                }
            }
        }
    };
    let ecs_status = if resource_type == "physical" {
        "available"
    } else {
        "运行中"
    };
    // IP 回写：优先用工单登记的 IP；否则从 tofu 输出解析——模板实际产出
    // public_ips/private_ips/instance_ids 数组（旧实现按 public_ip 单值找，
    // 经常落空）；数组取首值并以逗号合并。
    let tf_outputs = ticket
        .get("tfOutputs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let output_str = |keys: &[&str]| -> Option<String> {
        for key in keys {
            if let Some(value) = tf_outputs.get(*key) {
                match value {
                    Value::String(text) if !text.trim().is_empty() => {
                        return Some(text.trim().to_string());
                    }
                    Value::Array(items) => {
                        let joined: Vec<String> = items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|item| !item.is_empty())
                            .map(str::to_string)
                            .collect();
                        if !joined.is_empty() {
                            return Some(joined.join(", "));
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    };
    let ip_address = match str_field("ipAddress") {
        ip if !ip.is_empty() => ip,
        _ => output_str(&["public_ips", "public_ip", "ip_address", "ip", "private_ips"])
            .unwrap_or_default(),
    };
    let instance_id_value = str_field("instanceId");
    // OS 兜底：工单没填时从 tofu 输出镜像字段带出（旧实现直接丢弃）。
    let ecs_os = {
        let from_ticket = str_field("ecsOs");
        if from_ticket.is_empty() {
            output_str(&["os", "image", "ecs_os"]).unwrap_or_default()
        } else {
            from_ticket
        }
    };
    // 多台多行：resourceCount>1 且 tofu 产出多实例时按实例拆行——每行独立
    // instance_id 与 IP（IP 不足的留空），名称带序号；单台/无实例清单时仍
    // 落一行（instance_id 缺省留空，不再用工单号冒充）。
    let instance_ids: Vec<String> = tf_outputs
        .get("instance_ids")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let ip_list: Vec<String> = ip_address
        .split(", ")
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect();
    let row_count = instance_ids.len().max(1);
    let remark = format!("由资源工单 #{ticket_id} 交付生成");
    if resource_type == "physical" {
        sqlx::query(
            "INSERT INTO infra_physical_resource
             (id, ecs_name, ecs_status, cloud_region, cloud_category, customer_name,
              customer_user_id, management_ip, cpu_cores, memory_gb, deployment_type,
              machine_room_id, contract_name, application_id, application_name, project_name,
              expire_at, application_status, delivery_status, remarks, dept_id,
              creator, updater, tenant_id)
             VALUES (nextval('infra_physical_resource_seq'), $1, $2, $3, $4, $5,
                     $6, $7, $8, $9, 'standalone', $10, $11, $12, $13, $14, $15,
                     '已批准', '已交付', $16, $17, $18, $18, $19)",
        )
        .bind(str_field("ecsName"))
        .bind(ecs_status)
        .bind(str_field("cloudRegion"))
        .bind(str_field("cloudCategory"))
        .bind(str_field("customerName"))
        .bind(opt_i64_field("customerUserId"))
        .bind(ip_address)
        .bind(i32_field("cpuCores"))
        .bind(i32_field("memoryGb"))
        .bind(opt_i64_field("machineRoomId"))
        .bind(opt_str_field("contractName"))
        .bind(application_id)
        .bind(opt_str_field("applicationName"))
        .bind(opt_str_field("projectName"))
        .bind(opt_str_field("expireAt"))
        .bind(&remark)
        .bind(dept_id)
        .bind(operator)
        .bind(tenant.id())
        .execute(&mut **tx)
        .await
        .map_err(|_| {
            AppError::internal("failed to create physical ledger row for delivered ticket")
        })?;
    } else if resource_type == "network" {
        // 网络策略工单交付：自动登记策略台账（记录保留，设备下发由网络管理员执行）
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let dest_port = str_field("fwDestPort");
        let service_port = if dest_port.is_empty() {
            str_field("fwSourcePort")
        } else {
            dest_port
        };
        let policy_id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO infra_network_policy
             (id, application_id, status, firewall_name,
              source_security_zone, source_ip, destination_security_zone, destination_ip,
              service_port, traffic_direction, action, applicant, application_date,
              creator, updater, tenant_id)
             VALUES (nextval('infra_network_policy_seq'), $1, 0, $2,
                     $3, $4, $5, $6,
                     $7, $8, 'allow', $9, $10::text::date,
                     $11, $11, $12)
             RETURNING id",
        )
        .bind(application_id)
        .bind(str_field("fwFirewallName"))
        .bind(str_field("fwSourceZone"))
        .bind(str_field("fwSourceAddress"))
        .bind(str_field("fwDestZone"))
        .bind(str_field("fwDestAddress"))
        .bind(service_port)
        .bind({
            let direction = str_field("fwDirection");
            if direction.is_empty() {
                "正向".to_string()
            } else {
                direction
            }
        })
        .bind(str_field("applicantName"))
        .bind(today.as_str())
        .bind(operator)
        .bind(tenant.id())
        .fetch_one(&mut **tx)
        .await;
        match policy_id {
            Ok(policy_id) => tracing::info!(ticket_id, policy_id,
                "network policy recorded in ledger by ticket delivery"),
            Err(error) => {
                tracing::warn!(ticket_id, %error,
                    "failed to record network policy on delivery; manual registration required")
            }
        }
    } else {
        // 多台拆行：instance_ids 优先，退化到 IP 数；名称带 #序号（仅多行时）。
        for index in 0..row_count {
            let row_name = if row_count > 1 {
                format!("{}-{}", str_field("ecsName"), index + 1)
            } else {
                str_field("ecsName")
            };
            let row_instance = instance_ids.get(index).cloned().unwrap_or_default();
            let row_ip = ip_list.get(index).cloned().unwrap_or_default();
            sqlx::query(
                "INSERT INTO infra_cloud_resource
                 (id, ecs_name, ecs_status, resource_id, cloud_region, cloud_category,
                  customer_name, customer_user_id, instance_id, ecs_type, ecs_os,
                  cpu_cores, memory_gb, system_disk, system_disk_size_gb, ip_address,
                  cloud_platform_id, platform_name, zone_name,
                  contract_name, application_id, application_name, project_name, expire_at,
                  application_status, delivery_status, remarks, dept_id, creator, updater, tenant_id)
                 VALUES (nextval('infra_cloud_resource_seq'), $1, $2, $3, $4, $5,
                         $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                         $16, $17, $18, $19, $20, $21, $22, $23,
                         '已批准', '已交付', $24, $25, $26, $26, $27)",
            )
            .bind(&row_name)
            .bind(ecs_status)
            // resource_id 缺省留空（不再用工单号冒充实例标识）。
            .bind(&row_instance)
            .bind(str_field("cloudRegion"))
            .bind(str_field("cloudCategory"))
            .bind(str_field("customerName"))
            .bind(opt_i64_field("customerUserId"))
            .bind(&row_instance)
            .bind(str_field("ecsType"))
            .bind(&ecs_os)
            .bind(i32_field("cpuCores"))
            .bind(i32_field("memoryGb"))
            .bind(str_field("systemDisk"))
            .bind(i32_field("systemDiskSizeGb"))
            .bind(&row_ip)
            .bind(opt_i64_field("cloudPlatformId"))
            .bind(opt_str_field("cloudPlatformName"))
            .bind(opt_str_field("zoneName"))
            .bind(opt_str_field("contractName"))
            .bind(application_id)
            .bind(opt_str_field("applicationName"))
            .bind(opt_str_field("projectName"))
            .bind(opt_str_field("expireAt"))
            .bind(&remark)
            .bind(dept_id)
            .bind(operator)
            .bind(tenant.id())
            .execute(&mut **tx)
            .await
            .map_err(|_| {
                AppError::internal("failed to create cloud ledger row for delivered ticket")
            })?;
        }
    }
    tracing::info!(
        ticket_id,
        "delivered ticket recorded in business resource ledger"
    );
    Ok(())
}
