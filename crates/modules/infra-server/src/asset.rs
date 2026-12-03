// policy_risk/repository 供 mcp-server 复用查询函数（对外 MCP 工具）。
pub mod policy_risk;
pub mod repository;
use rustset_framework_database::{DbPool};
use crate::{
    InfraState, QueryParams, TableSpec, id_param, ids_param, table_value, tenant_soft_delete,
    tenant_table_create, tenant_table_get, tenant_table_get_value, tenant_table_list,
    tenant_table_page, tenant_table_update,
};
use aide::axum::ApiRouter;
use aide::axum::routing::{delete, get, post, put};
use axum::{
    Json,
    extract::{Query, State},
};
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_tenant::TenantContext;
use rustset_framework_web::AppError;
use rustset_infra_api::{CreateNetworkPolicyRequest, UpdateNetworkPolicyRequest};
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashMap;

/// 资产网段（0094）：云资产/物理资产各自的网段池，扫描新发现按最长前缀
/// 匹配判定归属（task/worker.rs upsert_ledger_asset）。
const ASSET_SEGMENT: TableSpec = TableSpec {
    table: "infra_asset_segment",
    seq: "infra_asset_segment_seq",
};
const CLOUD_ASSET: TableSpec = TableSpec {
    table: "infra_cloud_asset",
    seq: "infra_cloud_asset_seq",
};
const CLOUD_RESOURCE: TableSpec = TableSpec {
    table: "infra_cloud_resource",
    seq: "infra_cloud_resource_seq",
};
const PHYSICAL_RESOURCE: TableSpec = TableSpec {
    table: "infra_physical_resource",
    seq: "infra_physical_resource_seq",
};
/// 供 mcp-server 复用的表规格（对外 MCP 工具）。
pub const NETWORK_POLICY: TableSpec = TableSpec {
    table: "infra_network_policy",
    seq: "infra_network_policy_seq",
};
/// 终端台账（办公网IP申报闭环，register_terminal 动作写入；页面只读）。
const TERMINAL: TableSpec = TableSpec {
    table: "infra_terminal",
    seq: "infra_terminal_seq",
};

pub fn routes() -> ApiRouter<InfraState> {
    ApiRouter::new()
        .api_route(
            "/infra/asset-segment/list",
            get(asset_segment_list),
        )
        .api_route(
            "/infra/asset-segment/create",
            post(asset_segment_create),
        )
        .api_route(
            "/infra/asset-segment/update",
            put(asset_segment_update),
        )
        .api_route(
            "/infra/asset-segment/delete",
            delete(asset_segment_delete),
        )
        .api_route("/infra/terminal/page", get(terminal_page))
        .api_route("/infra/terminal/list", get(terminal_list))
        .api_route("/infra/terminal/update", put(terminal_update))
        .api_route("/infra/terminal/delete", delete(terminal_delete))
        .api_route(
            "/infra/terminal/delete-list",
            delete(terminal_delete_list),
        )
        .api_route("/infra/network-policy/page", get(network_policy_page))
        .api_route("/infra/network-policy/list", get(network_policy_list))
        .api_route("/infra/network-policy/get", get(network_policy_get))
        .api_route("/infra/network-policy/create", post(network_policy_create))
        .api_route("/infra/network-policy/update", put(network_policy_update))
        .api_route(
            "/infra/network-policy/delete",
            delete(network_policy_delete),
        )
        .api_route(
            "/infra/network-policy/delete-list",
            delete(network_policy_delete_list),
        )
        .api_route("/infra/cloud-asset/page", get(cloud_asset_page))
        .api_route("/infra/cloud-asset/list", get(cloud_asset_list))
        .api_route("/infra/cloud-asset/discover", post(cloud_asset_discover))
        .api_route("/infra/cloud-asset/get", get(cloud_asset_get))
        .api_route("/infra/cloud-asset/create", post(cloud_asset_create))
        .api_route("/infra/cloud-asset/update", put(cloud_asset_update))
        .api_route("/infra/cloud-asset/delete", delete(cloud_asset_delete))
        .api_route("/infra/cloud-resource/page", get(cloud_resource_page))
        .api_route("/infra/cloud-resource/list", get(cloud_resource_list))
        .api_route("/infra/cloud-resource/get", get(cloud_resource_get))
        .api_route("/infra/cloud-resource/create", post(cloud_resource_create))
        .api_route("/infra/cloud-resource/update", put(cloud_resource_update))
        .api_route(
            "/infra/cloud-resource/ip/list",
            get(cloud_resource_ip_list),
        )
        .api_route(
            "/infra/cloud-resource/ip/replace",
            put(cloud_resource_ip_replace),
        )
        .api_route(
            "/infra/network-policy/recheck-risks",
            post(network_policy_recheck_risks),
        )
        .api_route(
            "/infra/cloud-resource/delete",
            delete(cloud_resource_delete),
        )
        .api_route(
            "/infra/cloud-resource/delete-list",
            delete(cloud_resource_delete_list),
        )
        .api_route(
            "/infra/cloud-resource/export-excel",
            get(crate::excel::cloud_resource_export),
        )
        .api_route(
            "/infra/cloud-resource/import-template",
            get(crate::excel::cloud_resource_import_template),
        )
        .api_route(
            "/infra/cloud-resource/import",
            post(crate::excel::cloud_resource_import),
        )
        .api_route("/infra/physical-resource/page", get(physical_resource_page))
        .api_route("/infra/physical-resource/list", get(physical_resource_list))
        .api_route("/infra/physical-resource/get", get(physical_resource_get))
        .api_route(
            "/infra/physical-resource/create",
            post(physical_resource_create),
        )
        .api_route(
            "/infra/physical-resource/update",
            put(physical_resource_update),
        )
        .api_route(
            "/infra/physical-resource/ip/list",
            get(physical_resource_ip_list),
        )
        .api_route(
            "/infra/physical-resource/ip/replace",
            put(physical_resource_ip_replace),
        )
        .api_route(
            "/infra/physical-resource/delete",
            delete(physical_resource_delete),
        )
        .api_route(
            "/infra/physical-resource/delete-list",
            delete(physical_resource_delete_list),
        )
        .api_route(
            "/infra/physical-resource/export-excel",
            get(crate::excel::physical_resource_export),
        )
        .api_route(
            "/infra/physical-resource/import-template",
            get(crate::excel::physical_resource_import_template),
        )
        .api_route(
            "/infra/physical-resource/import",
            post(crate::excel::physical_resource_import),
        )
        .api_route(
            "/infra/terminal/export-excel",
            get(crate::excel::terminal_export),
        )
        .api_route(
            "/infra/terminal/import-template",
            get(crate::excel::terminal_import_template),
        )
        .api_route("/infra/terminal/import", post(crate::excel::terminal_import))
}


/// 云/物理资产写入后：若绑定了已归档业务应用则复活（含名下网络策略）。
async fn resurrect_bound_application(
    pool: &DbPool,
    tenant_id: i64,
    application_id: i64,
) {
    super::ticket::resurrect_bound_application(pool, tenant_id, application_id).await;
}

async fn network_policy_page(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    policy_risk::page(&state.pool, &tenant, p).await
}
async fn network_policy_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    policy_risk::list(&state.pool, &tenant).await
}
async fn network_policy_get(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    Ok(Json(ApiResponse::new(
        repository::get(&state.pool, NETWORK_POLICY, &tenant, id_param(&p)?).await?,
    )))
}
async fn network_policy_create(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(p): Json<CreateNetworkPolicyRequest>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let mut payload = crate::request_value(p)?;
    if let Some(object) = payload.as_object_mut() {
        // 可选字段（status/application_id 等）为 null 时交给列默认值，避免显式 NULL 违约
        object.retain(|_, value| !value.is_null());
    }
    policy_risk::create(&state.pool, &tenant, payload).await
}
async fn network_policy_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(p): Json<UpdateNetworkPolicyRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let mut payload = crate::request_value(p)?;
    if let Some(object) = payload.as_object_mut() {
        object.retain(|_, value| !value.is_null());
    }
    policy_risk::update(&state.pool, &tenant, payload).await
}
async fn network_policy_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    policy_risk::delete(&state.pool, &tenant, &[id_param(&p)?]).await
}
async fn network_policy_delete_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    policy_risk::delete(&state.pool, &tenant, &ids_param(&p)).await
}

async fn network_policy_recheck_risks(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<policy_risk::RiskMatchSummary>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    policy_risk::recheck(&state.pool, &tenant).await
}

/// 终端台账（只读）：办公网IP申报自动入账的终端清单。
async fn terminal_page(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    tenant_table_page(&state.pool, tenant.id(), TERMINAL, p).await
}
async fn terminal_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    tenant_table_list(&state.pool, tenant.id(), TERMINAL).await
}

/// 终端台账直改（编辑弹窗）：低风险字段管理语义；入网/退役/换人等
/// 高风险变更走「终端变更申请流程」（操作列"工单"按钮）。
/// 分配 IP 与 VLAN 地址池的占用状态绑定，直改一律拒绝（0078）；
/// 部门按 id 定位（0082）：deptId 优先（树选择，名字由 id 反查），
/// 未带 id 时按名解析兜底（重名保留原值）。
async fn terminal_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    if let Some(object) = p.as_object_mut() {
        if let Some(dept_id) = object
            .get("deptId")
            .and_then(Value::as_i64)
            .filter(|id| *id > 0)
        {
            let name = sqlx::query_scalar::<_, Option<String>>(
                "SELECT name FROM system_dept WHERE id=$1 AND tenant_id IN ($2, 0) AND deleted=0",
            )
            .bind(dept_id)
            .bind(tenant.id())
            .fetch_optional(&state.pool)
            .await
            .map_err(|_| AppError::internal("failed to read dept"))?
            .flatten();
            match name {
                Some(name) => {
                    object.insert("department".to_string(), Value::String(name));
                }
                None => return Err(AppError::bad_request("目标部门不存在")),
            }
        } else if let Some(department) = object
            .get("department")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            if let Some(dept_id) =
                crate::dept::resolve_dept_id_by_name(&state.pool, tenant.id(), department).await
            {
                object.insert("deptId".to_string(), Value::from(dept_id));
            }
        }
    }
    if p
        .as_object_mut()
        .map(|object| object.remove("ipAddress").is_some())
        .unwrap_or(false)
    {
        tracing::warn!(operator = %user.username, "terminal_update: ipAddress change rejected (use terminal change flow)");
        return Err(AppError::bad_request(
            "分配 IP 不能直改，请通过「终端变更申请流程」换址",
        ));
    }
    let _ = user;
    repository::update(&state.pool, TERMINAL, &tenant, p).await
}
async fn terminal_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    repository::delete(&state.pool, TERMINAL, &tenant, &[id_param(&p)?]).await
}
async fn terminal_delete_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    repository::delete(&state.pool, TERMINAL, &tenant, &ids_param(&p)).await
}
/// 网段表达式解析（0095）：支持单 IP、CIDR（前缀≤32）、全范围
/// `a.b.c.d-e.f.g.h`、末段简写 `a.b.c.d-nn`；逗号/换行/分号分隔批量。
/// 返回 (原文展示, start_ip, end_ip)。
/// 解析网段表达式（云/物理资产网段与办公网 VLAN 共用）：单 IP / CIDR /
/// IP 范围（10.1.1.5-10.1.1.20 或 10.1.1.5-50）/ 逗号分号换行批量。
/// 返回 (原文写法, 起始地址, 结束地址)，单条范围上限约一个 /12。
pub(crate) fn parse_ip_expression(text: &str) -> Result<Vec<(String, i64, i64)>, AppError> {
    const MAX_SPAN: i64 = 1 << 20; // 单条范围上限：约一个 /12，防误录入超大段
    let mut entries = Vec::new();
    for token in text
        .split([',', '，', ';', '；', '\n', '\r'])
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        let (start, end) = if let Some((left, right)) = token.split_once('-') {
            let base = left
                .trim()
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| AppError::bad_request(format!("网段格式无效：{token}")))?;
            let octets = base.octets();
            let right_trim = right.trim();
            let end_addr = if right_trim.contains('.') {
                right_trim
                    .parse::<std::net::Ipv4Addr>()
                    .map_err(|_| AppError::bad_request(format!("网段格式无效：{token}")))?
            } else {
                let last = right_trim
                    .parse::<u32>()
                    .ok()
                    .filter(|value| *value <= 255)
                    .ok_or_else(|| AppError::bad_request(format!("网段格式无效：{token}")))?;
                std::net::Ipv4Addr::new(octets[0], octets[1], octets[2], last as u8)
            };
            let start = u32::from(base) as i64;
            let end = u32::from(end_addr) as i64;
            if end < start {
                return Err(AppError::bad_request(format!(
                    "网段终点小于起点：{token}"
                )));
            }
            if end - start > MAX_SPAN {
                return Err(AppError::bad_request(format!(
                    "网段范围过大（上限 {MAX_SPAN} 个地址）：{token}"
                )));
            }
            (start, end)
        } else if let Some((address, prefix)) = token.split_once('/') {
            let network = address
                .trim()
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| AppError::bad_request(format!("网段格式无效：{token}")))?;
            let prefix = prefix
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|value| *value <= 32)
                .ok_or_else(|| AppError::bad_request(format!("网段格式无效：{token}")))?;
            let start = u32::from(network) as i64;
            let span = 1i64 << (32 - prefix as u32);
            (start, start + span - 1)
        } else {
            let addr = token
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| AppError::bad_request(format!("网段格式无效：{token}")))?;
            let value = u32::from(addr) as i64;
            (value, value)
        };
        entries.push((token.to_string(), start, end));
    }
    if entries.is_empty() {
        return Err(AppError::bad_request("请填写网段"));
    }
    Ok(entries)
}

/// 部门链工具：同租户部门平表 → (id → parent_id) 映射。
fn build_dept_relations(
    rows: &[(i64, Option<i64>)],
) -> std::collections::HashMap<i64, Option<i64>> {
    rows.iter().cloned().collect()
}

/// 严格祖先判定：ancestor 是 descendant 的真上级（不含自身）。
fn dept_is_strict_ancestor(
    relations: &std::collections::HashMap<i64, Option<i64>>,
    ancestor: i64,
    descendant: i64,
) -> bool {
    if ancestor == descendant {
        return false;
    }
    let mut cursor = descendant;
    for _ in 0..16 {
        match relations.get(&cursor) {
            Some(Some(parent)) if *parent > 0 => {
                if *parent == ancestor {
                    return true;
                }
                cursor = *parent;
            }
            _ => return false,
        }
    }
    false
}

/// 两个部门是否同链（相等/祖先/后代任一）。
fn dept_is_related(
    relations: &std::collections::HashMap<i64, Option<i64>>,
    a: Option<i64>,
    b: Option<i64>,
) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            if x == y {
                return true;
            }
            let mut cur = Some(x);
            for _ in 0..16 {
                match relations.get(&cur.unwrap()) {
                    Some(Some(p)) if *p != 0 => {
                        if *p == y {
                            return true;
                        }
                        cur = Some(*p);
                    }
                    _ => break,
                }
            }
            let mut cur = Some(y);
            for _ in 0..16 {
                match relations.get(&cur.unwrap()) {
                    Some(Some(p)) if *p != 0 => {
                        if *p == x {
                            return true;
                        }
                        cur = Some(*p);
                    }
                    _ => break,
                }
            }
            false
        }
        _ => false,
    }
}

/// 网段保存校验（0099 部门归属版）：
/// - 完全同段同部门：重复拒绝（编辑回写时排除自身）；
/// - 与同链（祖先/后代部门）段重叠/嵌套：允许——层级归属靠嵌套表达，
///   扫描按跨度最小（最具体）优先；
/// - 与旁支部门段重叠：冲突拒绝（归属歧义）；
/// - 祖先部门配了覆盖本段范围的大段时，本段必须包含于其中（子 ⊆ 父）。
async fn validate_segment_rules(
    pool: &DbPool,
    tenant_id: i64,
    exclude_id: Option<i64>,
    asset_type: &str,
    dept_id: Option<i64>,
    entries: &[(String, i64, i64)],
) -> Result<(), AppError> {
    for (a_index, (a_text, a_start, a_end)) in entries.iter().enumerate() {
        for (b_text, b_start, b_end) in entries.iter().skip(a_index + 1) {
            if a_start == b_start && a_end == b_end {
                return Err(AppError::bad_request(format!(
                    "网段重复：{a_text} 与 {b_text} 为同一段"
                )));
            }
        }
    }
    // system_dept 的 tenant_id 未随租户初始化（页面新建为 0），与部门链
    // 解析同一口径：不按租户过滤。
    let dept_rows: Vec<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT id, parent_id FROM system_dept WHERE deleted=0",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read depts"))?;
    let relations = build_dept_relations(&dept_rows);
    let existing = sqlx::query(
        "SELECT id, asset_type, dept_id, name, cidr, start_ip, end_ip
         FROM infra_asset_segment
         WHERE tenant_id=$1 AND deleted=0
           AND start_ip IS NOT NULL AND end_ip IS NOT NULL",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read segments"))?;
    for (expr, start, end) in entries {
        for row in &existing {
            let id: i64 = row.get("id");
            if exclude_id.is_some_and(|value| value == id) {
                continue;
            }
            let other_type: String = row.get("asset_type");
            let other_dept: Option<i64> = row.get("dept_id");
            let other_start: i64 = row.get("start_ip");
            let other_end: i64 = row.get("end_ip");
            let overlaps = *start <= other_end && other_start <= *end;
            if !overlaps {
                continue;
            }
            // 任一侧未绑定部门（公共池粗分类）→ 不做部门链判定，直接放行。
            if dept_id.is_none() || other_dept.is_none() {
                continue;
            }
            if other_type != asset_type {
                return Err(AppError::bad_request(format!(
                    "网段冲突：{expr} 与{other_type}网段「{}」({}) 重叠",
                    row.get::<String, _>("name"),
                    row.get::<String, _>("cidr")
                )));
            }
            if !dept_is_related(&relations, dept_id, other_dept) {
                let name: String = row.get("name");
                let cidr: String = row.get("cidr");
                return Err(AppError::bad_request(format!(
                    "网段冲突：{expr} 与部门「{name}」的网段 ({cidr}) 归属重叠"
                )));
            }
            // 层级方向不变量：祖先段必须严格包含后代段，否则互不相交
            // （父部门建段不得倒挂进子部门段内，也不得斜切）。
            let other_dept_id = other_dept.unwrap_or(0);
            let dept_id_value = dept_id.unwrap_or(0);
            let new_is_ancestor =
                dept_is_strict_ancestor(&relations, dept_id_value, other_dept_id);
            let other_is_ancestor =
                dept_is_strict_ancestor(&relations, other_dept_id, dept_id_value);
            if new_is_ancestor || other_is_ancestor {
                let (anc_start, anc_end, desc_start, desc_end) = if new_is_ancestor {
                    (*start, *end, other_start, other_end)
                } else {
                    (other_start, other_end, *start, *end)
                };
                let strictly_contains = anc_start <= desc_start
                    && desc_end <= anc_end
                    && (anc_start < desc_start || desc_end < anc_end);
                if !strictly_contains {
                    let name: String = row.get("name");
                    let cidr: String = row.get("cidr");
                    return Err(AppError::bad_request(format!(
                        "网段层级冲突：{expr} 与部门「{name}」的网段 ({cidr}) 必须是父段严格包含子段，或是互不相交"
                    )));
                }
            }
        }
    }
    // 父部门包含关系：祖链（严格上级）上存在同类型已绑段时，每个新段必须
    // 包含于其中任一段；祖链整链无段时放开（顶层自由建池）。存量段不受影响
    // （同步模型只校验新增行）。
    if let Some(dept) = dept_id {
        let mut ancestors: Vec<i64> = Vec::new();
        let mut cursor = dept;
        while let Some(parent) = relations.get(&cursor).copied().flatten() {
            if ancestors.contains(&parent) {
                break;
            }
            ancestors.push(parent);
            cursor = parent;
        }
        let ancestor_segments: Vec<(i64, i64)> = existing
            .iter()
            .filter_map(|row| {
                let other_type: String = row.get("asset_type");
                let other_dept: Option<i64> = row.get("dept_id");
                if other_type != asset_type {
                    return None;
                }
                let owner = other_dept?;
                if !ancestors.contains(&owner) {
                    return None;
                }
                Some((
                    row.get::<i64, _>("start_ip"),
                    row.get::<i64, _>("end_ip"),
                ))
            })
            .collect();
        if !ancestor_segments.is_empty() {
            for (expr, start, end) in entries {
                let contained = ancestor_segments
                    .iter()
                    .any(|(s, e)| *s <= *start && *end <= *e);
                if !contained {
                    return Err(AppError::bad_request(format!(
                        "网段超出上级部门网段范围：{expr} 未包含于任一上级部门已绑网段"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// 资产网段（0094）：列表按租户过滤，云/物理两池。
async fn asset_segment_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    tenant_table_list(&state.pool, tenant.id(), ASSET_SEGMENT).await
}
async fn asset_segment_create(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let asset_type = p
        .get("assetType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if asset_type.is_empty() {
        return Err(AppError::bad_request("assetType is required"));
    }
    let text = p
        .get("cidr")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let entries = parse_ip_expression(&text)?;
    let dept_id = p.get("deptId").and_then(Value::as_i64);
    let filter_base = 1i64;
    let _ = filter_base;
    validate_segment_rules(
        &state.pool,
        tenant.id(),
        None,
        &asset_type,
        dept_id,
        &entries,
    )
    .await?;
    let existing = sqlx::query(
        "SELECT asset_type, dept_id, start_ip, end_ip FROM infra_asset_segment
         WHERE tenant_id=$1 AND deleted=0
           AND start_ip IS NOT NULL AND end_ip IS NOT NULL",
    )
    .bind(tenant.id())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read segments"))?;
    let mut to_create: Vec<(String, i64, i64)> = Vec::new();
    let mut skipped = 0usize;
    for (expr, start, end) in &entries {
        let mut same_pool_dup = false;
        let mut conflict: Option<String> = None;
        for row in &existing {
            let other_type: String = row.get("asset_type");
            let other_dept: Option<i64> = row.get("dept_id");
            let other_start: i64 = row.get("start_ip");
            let other_end: i64 = row.get("end_ip");
            if *start == other_start && *end == other_end {
                if other_type == asset_type {
                    // 完全同段同归属（含都未绑定）：重复粘贴静默跳过。
                    if other_dept == dept_id {
                        same_pool_dup = true;
                    } else {
                        // 同段已绑定到其他部门：归属冲突拒绝。
                        conflict = Some(format!("dept#{other_dept:?}"));
                    }
                } else {
                    // 同一段被登记成另一类资产：归类歧义，冲突拒绝。
                    conflict = Some(other_type.clone());
                }
                break;
            }
        }
        if let Some(reason) = conflict {
            return Err(AppError::bad_request(format!(
                "网段冲突：{expr} {reason}"
            )));
        }
        if same_pool_dup {
            skipped += 1;
            continue;
        }
        // 批量内部相同段也只建一次。
        if to_create
            .iter()
            .any(|(_, s, e)| s == start && e == end)
        {
            skipped += 1;
            continue;
        }
        to_create.push((expr.clone(), *start, *end));
    }
    if let Some(value) = dept_id {
        p["deptId"] = Value::from(value);
    }
    for (expr, start, end) in &to_create {
        let mut row = p.clone();
        row["cidr"] = Value::String(expr.clone());
        row["startIp"] = Value::from(*start);
        row["endIp"] = Value::from(*end);
        tenant_table_create(&state.pool, tenant.id(), ASSET_SEGMENT, row).await?;
    }
    Ok(Json(ApiResponse::new(format!("{}", to_create.len()))))
}
async fn asset_segment_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let text = p
        .get("cidr")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let entries = parse_ip_expression(&text)?;
    if entries.len() != 1 {
        return Err(AppError::bad_request(
            "编辑仅支持单一网段表达式，批量请使用新增",
        ));
    }
    let id = p
        .get("id")
        .and_then(Value::as_i64)
        .ok_or_else(|| AppError::bad_request("id is required"))?;
    let asset_type = p
        .get("assetType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let dept_id = p.get("deptId").and_then(Value::as_i64);
    validate_segment_rules(
        &state.pool,
        tenant.id(),
        Some(id),
        &asset_type,
        dept_id,
        &entries,
    )
    .await?;
    let (expr, start, end) = &entries[0];
    p["cidr"] = Value::String(expr.clone());
    p["startIp"] = Value::from(*start);
    p["endIp"] = Value::from(*end);
    tenant_table_update(&state.pool, tenant.id(), ASSET_SEGMENT, p).await
}
async fn asset_segment_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        ASSET_SEGMENT.table,
        &[id_param(&p)?],
    )
    .await
}

async fn cloud_asset_page(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    tenant_table_page(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_ASSET,
        p,
    )
    .await
}
async fn cloud_asset_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    tenant_table_list(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_ASSET,
    )
    .await
}

async fn cloud_asset_discover(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let rows = sqlx::query("SELECT id, ecs_name, ecs_status, resource_id, cloud_region, cloud_category, cloud_provider_config_id, platform_name, instance_id, ecs_type, ecs_os, cpu_cores, memory_gb, ip_address, remarks FROM infra_cloud_resource WHERE tenant_id=$1 AND deleted = 0 ORDER BY id")
        .bind(tenant.id()).fetch_all(&state.pool).await.map_err(|_| AppError::internal("failed to read cloud resources"))?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to start cloud discovery"))?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(tenant.id())
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to lock cloud discovery"))?;
    let mut created = 0_i64;
    let mut updated = 0_i64;
    let synced_at = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
    for source in rows {
        let instance_id: String = source.get("instance_id");
        let config_id: Option<i64> = source.get("cloud_provider_config_id");
        let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM infra_cloud_asset WHERE instance_id = $1 AND cloud_provider_config_id IS NOT DISTINCT FROM $2 AND tenant_id=$3 AND deleted = 0 FOR UPDATE")
            .bind(&instance_id).bind(config_id).bind(tenant.id()).fetch_optional(&mut *tx).await.map_err(|_| AppError::internal("failed to match cloud asset"))?;
        if let Some(id) = existing {
            sqlx::query("UPDATE infra_cloud_asset SET provider_type=$2, platform_name=$3, region_id=$4, name=$5, status=$6, private_ip=$7, cpu_cores=$8, memory_gb=$9, instance_type=$10, os_name=$11, raw_payload=$12, synced_at=$15, updater=$13, update_time=now() WHERE id=$1 AND tenant_id=$14")
                .bind(id).bind(source.get::<String, _>("cloud_category")).bind(source.get::<Option<String>, _>("platform_name")).bind(source.get::<String, _>("cloud_region")).bind(source.get::<String, _>("ecs_name")).bind(source.get::<String, _>("ecs_status")).bind(source.get::<String, _>("ip_address")).bind(source.get::<i32, _>("cpu_cores")).bind(source.get::<i32, _>("memory_gb")).bind(source.get::<String, _>("ecs_type")).bind(source.get::<String, _>("ecs_os")).bind(source.get::<Option<String>, _>("remarks")).bind(&user.username).bind(tenant.id()).bind(synced_at.clone()).execute(&mut *tx).await.map_err(|_| AppError::internal("failed to update discovered cloud asset"))?;
            updated += 1;
        } else {
            sqlx::query("INSERT INTO infra_cloud_asset (cloud_provider_config_id, provider_type, platform_name, region_id, instance_id, name, status, private_ip, cpu_cores, memory_gb, instance_type, os_name, raw_payload, synced_at, creator, updater, tenant_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$16,$14,$14,$15)")
                .bind(config_id).bind(source.get::<String, _>("cloud_category")).bind(source.get::<Option<String>, _>("platform_name")).bind(source.get::<String, _>("cloud_region")).bind(&instance_id).bind(source.get::<String, _>("ecs_name")).bind(source.get::<String, _>("ecs_status")).bind(source.get::<String, _>("ip_address")).bind(source.get::<i32, _>("cpu_cores")).bind(source.get::<i32, _>("memory_gb")).bind(source.get::<String, _>("ecs_type")).bind(source.get::<String, _>("ecs_os")).bind(source.get::<Option<String>, _>("remarks")).bind(&user.username).bind(tenant.id()).bind(synced_at.clone()).execute(&mut *tx).await.map_err(|_| AppError::internal("failed to create discovered cloud asset"))?;
            created += 1;
        }
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit cloud discovery"))?;
    Ok(Json(ApiResponse::new(
        json!({"source": "infra_cloud_resource", "created": created, "updated": updated, "total": created + updated}),
    )))
}
async fn cloud_asset_get(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    tenant_table_get(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_ASSET,
        id_param(&p)?,
    )
    .await
}
async fn cloud_asset_create(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(p): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    tenant_table_create(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_ASSET,
        p,
    )
    .await
}
async fn cloud_asset_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(p): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_table_update(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_ASSET,
        p,
    )
    .await
}
async fn cloud_asset_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_ASSET.table,
        &[id_param(&p)?],
    )
    .await
}

async fn cloud_resource_page(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    tenant_table_page(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE,
        p,
    )
    .await
}
async fn cloud_resource_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    tenant_table_list(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE,
    )
    .await
}
async fn cloud_resource_get(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    tenant_table_get(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE,
        id_param(&p)?,
    )
    .await
}
async fn cloud_resource_create(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let bound_application = p.get("applicationId").and_then(Value::as_i64);
    if let Some(object) = p.as_object_mut() {
        normalize_security_product(object);
        let resource_id = uuid::Uuid::new_v4().to_string();
        object
            .entry("resourceId".to_string())
            .or_insert(Value::String(resource_id.clone()));
        object
            .entry("instanceId".to_string())
            .or_insert(Value::String(resource_id));
    }
    let created = tenant_table_create(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE,
        p,
    )
    .await?;
    if let (Ok(tenant), Some(application_id)) =
        (TenantContext::from_user(&user), bound_application)
    {
        resurrect_bound_application(&state.pool, tenant.id(), application_id).await;
    }
    Ok(created)
}
async fn cloud_resource_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let bound_application = p.get("applicationId").and_then(Value::as_i64);
    if let Some(object) = p.as_object_mut() {
        normalize_security_product(object);
    }
    let updated = tenant_table_update(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE,
        p,
    )
    .await?;
    if let (Ok(tenant), Some(application_id)) =
        (TenantContext::from_user(&user), bound_application)
    {
        resurrect_bound_application(&state.pool, tenant.id(), application_id).await;
    }
    Ok(updated)
}
async fn cloud_resource_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE.table,
        &[id_param(&p)?],
    )
    .await
}
async fn cloud_resource_delete_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        CLOUD_RESOURCE.table,
        &ids_param(&p),
    )
    .await
}

async fn physical_resource_page(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    tenant_table_page(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE,
        p,
    )
    .await
}
async fn physical_resource_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    tenant_table_list(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE,
    )
    .await
}
async fn physical_resource_get(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    tenant_table_get(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE,
        id_param(&p)?,
    )
    .await
}
async fn physical_resource_create(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let bound_application = p.get("applicationId").and_then(Value::as_i64);
    if let Some(object) = p.as_object_mut() {
        normalize_security_product(object);
    }
    let created = tenant_table_create(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE,
        p,
    )
    .await?;
    if let (Ok(tenant), Some(application_id)) =
        (TenantContext::from_user(&user), bound_application)
    {
        resurrect_bound_application(&state.pool, tenant.id(), application_id).await;
    }
    Ok(created)
}
async fn physical_resource_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut p): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let bound_application = p.get("applicationId").and_then(Value::as_i64);
    if let Some(object) = p.as_object_mut() {
        normalize_security_product(object);
    }
    let updated = tenant_table_update(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE,
        p,
    )
    .await?;
    if let (Ok(tenant), Some(application_id)) =
        (TenantContext::from_user(&user), bound_application)
    {
        resurrect_bound_application(&state.pool, tenant.id(), application_id).await;
    }
    Ok(updated)
}
async fn physical_resource_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE.table,
        &[id_param(&p)?],
    )
    .await
}
async fn physical_resource_delete_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    tenant_soft_delete(
        &state.pool,
        TenantContext::from_user(&user)?.id(),
        PHYSICAL_RESOURCE.table,
        &ids_param(&p),
    )
    .await
}

// ---------- 资源 IP 子表（0089/0090）：资产多平面地址台账 ----------
//
// 一台资产可挂多行地址（NAT公网IP / NAT政务网IP / 内网IP / 其他，类型走字典
// infra_resource_ip_type，后台可扩展；服务器/主用 IP 由主表 ip_address 表达，
// 不在清单中重复）。NAT 公网 IP 会被多台资产共用（端口段复用），故不做全局
// 唯一；保存采用整体替换（软删旧行 + 插入新行，事务内幂等）。主表 ip_address
// 与既有链路保持不变。

/// 列表：resourceId 缺省时返回该资源类型全量行（台账页关键字联搜用）。
async fn resource_ip_list_inner(
    state: &InfraState,
    tenant_id: i64,
    resource_type: &'static str,
    resource_id: Option<i64>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let mut sql = String::from(
        "SELECT to_jsonb(t) FROM infra_resource_ip t \
         WHERE tenant_id=$1 AND resource_type=$2 AND deleted=0",
    );
    if resource_id.is_some() {
        sql.push_str(" AND resource_id=$3");
    }
    sql.push_str(" ORDER BY resource_id, id");
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql))
        .bind(tenant_id)
        .bind(resource_type);
    if let Some(id) = resource_id {
        query = query.bind(id);
    }
    let list = query
        .fetch_all(&state.pool)
        .await
        .map_err(|_| AppError::internal("failed to list resource ips"))?
        .into_iter()
        .map(table_value)
        .collect();
    Ok(Json(ApiResponse::new(list)))
}

/// 保存：整体替换该资产的 IP 行。载荷 { resourceId, ips: [{ip, ipType, remark}] }。
async fn resource_ip_replace_inner(
    state: &InfraState,
    user: &CurrentUser,
    tenant_id: i64,
    resource_type: &'static str,
    spec: TableSpec,
    payload: Value,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let resource_id = payload
        .get("resourceId")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if resource_id <= 0 {
        return Err(AppError::bad_request("resourceId is required"));
    }
    let rows = payload
        .get("ips")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if rows.len() > 50 {
        return Err(AppError::bad_request("too many ip rows (max 50)"));
    }
    let mut cleaned: Vec<(String, String, Option<String>)> = Vec::new();
    for row in &rows {
        let ip = row
            .get("ip")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if ip.is_empty() {
            continue;
        }
        if ip.len() > 64 {
            return Err(AppError::bad_request("ip is too long"));
        }
        let ip_type = row
            .get("ipType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if ip_type.is_empty() || ip_type.len() > 32 {
            return Err(AppError::bad_request("ipType is required"));
        }
        let remark = row
            .get("remark")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if let Some(value) = &remark {
            if value.len() > 256 {
                return Err(AppError::bad_request("remark is too long"));
            }
        }
        if cleaned
            .iter()
            .any(|(seen_ip, seen_type, _)| seen_ip == &ip && seen_type == &ip_type)
        {
            return Err(AppError::bad_request(format!(
                "duplicate ip row: {ip} ({ip_type})"
            )));
        }
        cleaned.push((ip, ip_type, remark));
    }
    // 父资产必须存在且属于当前租户（防悬空行/跨租户写入）。
    tenant_table_get_value(&state.pool, tenant_id, spec, resource_id).await?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin transaction"))?;
    sqlx::query(
        "UPDATE infra_resource_ip SET deleted=1, updater=$2, update_time=CURRENT_TIMESTAMP \
         WHERE tenant_id=$1 AND resource_type=$3 AND resource_id=$4 AND deleted=0",
    )
    .bind(tenant_id)
    .bind(&user.username)
    .bind(resource_type)
    .bind(resource_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| AppError::internal("failed to clear resource ips"))?;
    for (ip, ip_type, remark) in &cleaned {
        sqlx::query(
            "INSERT INTO infra_resource_ip \
             (tenant_id, resource_type, resource_id, ip, ip_type, remark, creator, updater) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$7)",
        )
        .bind(tenant_id)
        .bind(resource_type)
        .bind(resource_id)
        .bind(ip)
        .bind(ip_type)
        .bind(remark)
        .bind(&user.username)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to save resource ip"))?;
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit resource ips"))?;
    Ok(Json(ApiResponse::new(())))
}

fn optional_resource_id(p: &HashMap<String, String>) -> Result<Option<i64>, AppError> {
    match p.get("resourceId").map(String::as_str) {
        None | Some("") => Ok(None),
        Some(raw) => raw
            .parse::<i64>()
            .map(Some)
            .map_err(|_| AppError::bad_request("resourceId is invalid")),
    }
}

async fn cloud_resource_ip_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    resource_ip_list_inner(&state, tenant.id(), "cloud", optional_resource_id(&p)?).await
}

async fn cloud_resource_ip_replace(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    resource_ip_replace_inner(&state, &user, tenant.id(), "cloud", CLOUD_RESOURCE, payload).await
}

async fn physical_resource_ip_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    resource_ip_list_inner(&state, tenant.id(), "physical", optional_resource_id(&p)?).await
}

async fn physical_resource_ip_replace(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    resource_ip_replace_inner(
        &state,
        &user,
        tenant.id(),
        "physical",
        PHYSICAL_RESOURCE,
        payload,
    )
    .await
}

/// `hasSecurityProduct` arrives as a boolean from the form but persists as an
/// integer flag.
fn normalize_security_product(object: &mut serde_json::Map<String, Value>) {
    if let Some(Value::Bool(enabled)) = object.get("hasSecurityProduct").cloned() {
        object.insert(
            "hasSecurityProduct".to_string(),
            Value::Number((enabled as i32).into()),
        );
    }
}
