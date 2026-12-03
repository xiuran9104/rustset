//! VLAN 配置与终端 IP 按部门分配（迁移 0078）。
//!
//! 数据模型：`infra_vlan`（网段/网关/保留段）+ `infra_vlan_dept`（部门多对多
//! 绑定）+ `infra_ip_allocation`（地址池台账：reserved → active → released）。
//!
//! - 分配内核：同 VLAN 事务级 advisory lock 串行化；网段内取最小空闲地址，
//!   排除网关、保留段与已占用地址（含终端台账落在网段内的存量在用 IP）；
//!   部分唯一索引 `uk_infra_ip_allocation_in_use` 兜底防重。
//! - 部门解析：申请人部门逐级向上取第一个绑定层级（system_dept.tenant_id
//!   可能未随租户初始化，递归只按 deleted 过滤，租户约束落在 VLAN 一侧）。
//! - 生命周期：审批后 reserved（实例取消/拒绝自动释放）→ 终端入账 active →
//!   终端退役 released（地址回池可复用）。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::Ipv4Addr;

use crate::{InfraState, QueryParams, TableSpec, tenant_table_list};
use aide::axum::ApiRouter;
use aide::axum::routing::{delete, get, post, put};
use axum::{
    Json,
    extract::{Query, State},
};
use rustset_framework_common::ApiResponse;
use rustset_framework_database::{BindIn, expand_in_placeholders};
use rustset_framework_security::CurrentUser;
use rustset_framework_tenant::TenantContext;
use rustset_framework_web::AppError;
use rustset_infra_api::{
    CreateVlanRequest, ReleaseIpAllocationRequest, UpdateIpAllocationRequest,
};
use serde_json::{Value, json};
use sqlx::Row;

const VLAN: TableSpec = TableSpec {
    table: "infra_vlan",
    seq: "infra_vlan_seq",
};

/// 递归深度上限：部门树异常成环时兜底（正常 ≤ 3 级）。
const DEPT_CHAIN_MAX_DEPTH: i32 = 8;

// ==================== 纯函数：IPv4 / CIDR 工具 ====================

/// 解析 IPv4 网段为 (起始地址, 结束地址)。支持 CIDR（a.b.c.d/nn，掩码外
/// 主机位归零/归一）、IP 范围（a.b.c.d-e.f.g.h 或末段短式 a.b.c.d-50）
/// 与单 IP（等价 /32）。
fn cidr_bounds(cidr: &str) -> Option<(u32, u32)> {
    let text = cidr.trim();
    if let Some((addr, prefix)) = text.split_once('/') {
        let prefix: u8 = prefix.trim().parse().ok()?;
        if prefix > 32 {
            return None;
        }
        let ip: Ipv4Addr = addr.trim().parse().ok()?;
        let mask = if prefix == 0 {
            0
        } else {
            u32::MAX << (32 - prefix as u32)
        };
        let network = u32::from(ip) & mask;
        Some((network, network | !mask))
    } else if let Some((left, right)) = text.split_once('-') {
        let base: Ipv4Addr = left.trim().parse().ok()?;
        let right = right.trim();
        let end = if right.contains('.') {
            right.parse::<Ipv4Addr>().ok()?
        } else {
            let last: u8 = right.parse().ok()?;
            Ipv4Addr::new(
                base.octets()[0],
                base.octets()[1],
                base.octets()[2],
                last,
            )
        };
        let (start, end) = (u32::from(base), u32::from(end));
        (start <= end).then_some((start, end))
    } else {
        let ip: Ipv4Addr = text.parse().ok()?;
        let value = u32::from(ip);
        Some((value, value))
    }
}

fn ip_to_u32(ip: &str) -> Option<u32> {
    ip.trim().parse::<Ipv4Addr>().ok().map(u32::from)
}

/// 可分配的地址范围：CIDR 常规段挖掉网络地址与广播地址；/31、/32 主机段
/// 与范围/单 IP 写法（无掩码概念）段内地址全部可用。
fn usable_bounds(cidr: &str) -> Option<(u32, u32)> {
    let (network, broadcast) = cidr_bounds(cidr)?;
    if let Some((_, prefix)) = cidr.trim().split_once('/') {
        let prefix: u8 = prefix.trim().parse().ok()?;
        if prefix >= 31 {
            return Some((network, broadcast));
        }
        Some((network.checked_add(1)?, broadcast.checked_sub(1)?))
    } else {
        Some((network, broadcast))
    }
}

fn u32_to_ip(value: u32) -> String {
    Ipv4Addr::from(value).to_string()
}

/// 解析保留段文本：逗号（半/全角）、分号分隔，每项单个 IP 或 `起-止` 区间。
fn parse_reserved_ranges(text: &str) -> Result<Vec<(u32, u32)>, String> {
    let mut ranges = Vec::new();
    for entry in text.split([',', '，', ';', '；']) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let range = match entry.split_once('-') {
            Some((start, end)) => {
                let (start, end) = (
                    ip_to_u32(start).ok_or_else(|| format!("保留段 IP 无效：{entry}"))?,
                    ip_to_u32(end).ok_or_else(|| format!("保留段 IP 无效：{entry}"))?,
                );
                if start > end {
                    return Err(format!("保留段起止颠倒：{entry}"));
                }
                (start, end)
            }
            None => {
                let ip = ip_to_u32(entry).ok_or_else(|| format!("保留段 IP 无效：{entry}"))?;
                (ip, ip)
            }
        };
        ranges.push(range);
    }
    Ok(ranges)
}

/// 保留段规范化：裁剪到网段可用区间内，供容量与排除计算。
fn clamp_ranges(ranges: &[(u32, u32)], first: u32, last: u32) -> Vec<(u32, u32)> {
    ranges
        .iter()
        .filter_map(|(start, end)| {
            let start = (*start).max(first);
            let end = (*end).min(last);
            (start <= end).then_some((start, end))
        })
        .collect()
}

/// 网段重叠判定（闭区间相交）。
fn cidr_overlaps(a: (u32, u32), b: (u32, u32)) -> bool {
    a.0 <= b.1 && b.0 <= a.1
}

/// 跨 VLAN 段交叠是否属于父子划分（严格包含）：子部门从上级大段里切出
/// 更小的段放行；范围完全相同（同池重复绑）或部分交叠（斜切）有分配归属
/// 歧义，一律拒绝。
fn overlap_is_carve_out(a: (u32, u32), b: (u32, u32)) -> bool {
    a != b && ((a.0 >= b.0 && a.1 <= b.1) || (b.0 >= a.0 && b.1 <= a.1))
}

/// 取最小空闲地址：first..=last 中第一个不在 blocked 集合里的。
fn pick_free_address(first: u32, last: u32, blocked: &BTreeSet<u32>) -> Option<u32> {
    (first..=last).find(|ip| !blocked.contains(ip))
}

/// 严格落在 bounds 内的其他 VLAN 段（同租户、排除自身）。子网划分场景下
/// 这些范围已划给下级池，上级池自动分配与指定地址都必须跳过，防止同址
/// 双分配（重叠校验只放行严格包含，故此处无需再判包含方向）。
async fn nested_vlan_ranges(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    vlan_pk: i64,
    bounds: (u32, u32),
) -> Result<Vec<(u32, u32)>, String> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT cidr FROM infra_vlan WHERE tenant_id=$1 AND deleted=0 AND id <> $2",
    )
    .bind(tenant_id)
    .bind(vlan_pk)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("读取子网段失败: {e}"))?;
    Ok(rows
        .iter()
        .filter_map(|cidr| cidr_bounds(cidr))
        .filter(|span| span.0 >= bounds.0 && span.1 <= bounds.1)
        .collect())
}

/// 父部门包含关系：部门树自上而下分配——绑定部门的祖链上存在已绑段时，
/// 每个新段必须包含于其中任一段；祖链整链无段时放开（顶层自由建池）。
/// 上级沿用的存量段不受影响（同步模型只校验新增行）。
async fn ensure_within_ancestor_segments(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    dept_ids: &[i64],
    exclude_vlan_id: Option<i64>,
    entries: &[(String, u32, u32)],
) -> Result<(), AppError> {
    if dept_ids.is_empty() || entries.is_empty() {
        return Ok(());
    }
    let dept_rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id, parent_id FROM system_dept WHERE deleted=0",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read depts"))?;
    let parents: HashMap<i64, i64> = dept_rows.into_iter().collect();
    // 各绑定部门的祖链（严格上级，不含自身）。
    let mut ancestors: Vec<i64> = Vec::new();
    for &dept_id in dept_ids {
        let mut cursor = dept_id;
        while let Some(&parent) = parents.get(&cursor) {
            if parent <= 0 || ancestors.contains(&parent) {
                break;
            }
            ancestors.push(parent);
            cursor = parent;
        }
    }
    if ancestors.is_empty() {
        return Ok(());
    }
    // 祖链部门绑定的段（排除自身，更新场景）。
    let placeholders = expand_in_placeholders(&ancestors, 2);
    let sql = format!(
        "SELECT v.id, v.cidr FROM infra_vlan v
         JOIN infra_vlan_dept b ON b.vlan_id=v.id AND b.tenant_id=v.tenant_id AND b.deleted=0
         WHERE v.tenant_id=$1 AND v.deleted=0 AND b.dept_id IN ({placeholders})"
    );
    let mut query =
        sqlx::query_as::<_, (i64, String)>(sqlx::AssertSqlSafe(sql)).bind(tenant_id);
    query = query.bind_in(&ancestors);
    let rows: Vec<(i64, String)> = query
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to read ancestor vlans"))?;
    let ancestor_segments: Vec<(u32, u32)> = rows
        .into_iter()
        .filter(|(id, _)| exclude_vlan_id != Some(*id))
        .filter_map(|(_, cidr)| cidr_bounds(&cidr))
        .collect();
    if ancestor_segments.is_empty() {
        return Ok(());
    }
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
    Ok(())
}

// ==================== 校验（CRUD 入口） ====================

/// 校验 VLAN 请求，返回 (可用首地址, 可用末地址, 保留段区间)。
fn validate_vlan_request(
    request: &CreateVlanRequest,
) -> Result<(u32, u32, Vec<(u32, u32)>), AppError> {
    let name = request.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(AppError::bad_request("VLAN 名称需要 1-64 个字符"));
    }
    if !(1..=4094).contains(&request.vlan_id) {
        return Err(AppError::bad_request("VLAN ID 必须在 1-4094 之间"));
    }
    let Some((network, broadcast)) = cidr_bounds(&request.cidr) else {
        return Err(AppError::bad_request(
            "网段格式无效，示例：192.168.1.0/24 或 10.191.0.0-10.191.255.255",
        ));
    };
    let prefix = request
        .cidr
        .split_once('/')
        .and_then(|(_, p)| p.trim().parse::<u8>().ok())
        .unwrap_or(32);
    if request.cidr.contains('/') {
        if !(8..=32).contains(&prefix) {
            return Err(AppError::bad_request("网段前缀须在 /8 - /32 之间"));
        }
    } else {
        // 范围/单 IP 写法：总量上限与资产网段解析器一致（约一个 /12）。
        const MAX_RANGE_SPAN: i64 = 1 << 20;
        let span = (broadcast as i64) - (network as i64);
        if span > MAX_RANGE_SPAN {
            return Err(AppError::bad_request(
                "网段范围过大（上限 1048576 个地址）",
            ));
        }
    }
    let Some((first, last)) = usable_bounds(&request.cidr) else {
        return Err(AppError::bad_request(
            "网段格式无效，示例：192.168.1.0/24 或 10.191.0.0-10.191.255.255",
        ));
    };
    if first > last {
        return Err(AppError::bad_request("网段过小，无可用主机地址"));
    }
    let gateway = request.gateway.trim();
    if !gateway.is_empty() {
        let Some(gw) = ip_to_u32(gateway) else {
            return Err(AppError::bad_request("网关地址格式无效"));
        };
        // 主机段（/31、/32）网关天然在段外（本段只含主机自身/对端），不校验
        // 范围；常规段仍要求网关落在可用地址范围内。
        if prefix < 31 && !(first..=last).contains(&gw) {
            return Err(AppError::bad_request("网关必须在网段可用范围内"));
        }
    }
    let reserved = parse_reserved_ranges(&request.reserved_ranges).map_err(AppError::bad_request)?;
    for (start, end) in &reserved {
        if *start < network || *end > broadcast {
            return Err(AppError::bad_request("保留段必须落在网段内"));
        }
    }
    if !matches!(request.status, 0 | 1) {
        return Err(AppError::bad_request("状态必须是 0（启用）或 1（停用）"));
    }
    Ok((first, last, reserved))
}

// ==================== 部门链解析 ====================

/// 部门链上绑定的 VLAN 候选（浅层优先）。租户约束只落在 VLAN/绑定侧；
/// system_dept 的 tenant_id 未随租户初始化（页面新建为 0），不参与过滤。
pub(crate) struct VlanCandidate {
    pub id: i64,
    pub name: String,
    pub vlan_key: i32,
    pub cidr: String,
    pub gateway: String,
    pub reserved_ranges: String,
    /// 绑定层级的部门名（区分本部门还是上级沿用）。
    pub bound_dept_name: String,
}

/// 查部门链上绑定的启用 VLAN（含绑定层部门名），浅层优先、同 VLAN 去重。
async fn dept_chain_vlans(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    dept_id: i64,
) -> Result<Vec<VlanCandidate>, String> {
    // 递归 CTE 向上找父链；深度上限防环。
    let rows = sqlx::query(
        "WITH RECURSIVE chain AS (
             SELECT d.id, d.parent_id, d.name, 0 AS depth
             FROM system_dept d WHERE d.id=$2 AND d.deleted=0
             UNION ALL
             SELECT d.id, d.parent_id, d.name, c.depth+1
             FROM system_dept d JOIN chain c ON d.id=c.parent_id
             WHERE d.deleted=0 AND c.depth < $3
         )
         SELECT v.id, v.name, v.vlan_id, v.cidr, v.gateway, v.reserved_ranges,
                c.depth, bd.name AS bound_dept_name
         FROM infra_vlan v
         JOIN infra_vlan_dept b ON b.vlan_id=v.id AND b.tenant_id=v.tenant_id AND b.deleted=0
         JOIN chain c ON c.id=b.dept_id
         LEFT JOIN system_dept bd ON bd.id=b.dept_id AND bd.deleted=0
         WHERE v.tenant_id=$1 AND v.deleted=0 AND v.status=0
         ORDER BY c.depth, v.id",
    )
    .bind(tenant_id)
    .bind(dept_id)
    .bind(DEPT_CHAIN_MAX_DEPTH)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("查询部门 VLAN 绑定失败: {e}"))?;
    let mut candidates: Vec<VlanCandidate> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for row in rows {
        let id: i64 = row.get("id");
        // 同一 VLAN 在多层级绑定时只取最浅一层。
        if !seen.insert(id) {
            continue;
        }
        candidates.push(VlanCandidate {
            id,
            name: row.get("name"),
            vlan_key: row.get("vlan_id"),
            cidr: row.get("cidr"),
            gateway: row.get("gateway"),
            reserved_ranges: row.get("reserved_ranges"),
            bound_dept_name: row
                .get::<Option<String>, _>("bound_dept_name")
                .unwrap_or_default(),
        });
    }
    Ok(candidates)
}

// ==================== 分配内核 ====================

/// 为流程实例预分配地址（审批后 auto 动作调用）。
/// 幂等：实例已有 reserved 行时直接复用（动作退避重试不重复占号）。
/// 优先 payload.requestedIp（在网段内且空闲时精确预留，占用即报错），
/// 否则取网段内最小空闲地址。payload.vlanId 可指定部门链上的某个 VLAN。
pub(crate) async fn allocate_for_instance(
    pool: &sqlx::PgPool,
    tenant: &TenantContext,
    instance_id: i64,
    payload: &Value,
) -> Result<Value, String> {
    // 重试幂等：先查本实例的既有预留。
    if let Some((allocation_id, _)) = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, ip_address FROM infra_ip_allocation
         WHERE tenant_id=$1 AND flow_instance_id=$2 AND status='reserved' AND deleted=0
         ORDER BY id DESC LIMIT 1",
    )
    .bind(tenant.id())
    .bind(instance_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?
    {
        return load_allocation_output(pool, tenant.id(), allocation_id, "existing")
            .await?
            .ok_or_else(|| "既有分配记录读取失败".to_string());
    }

    // 部门定位：payload.deptId（normalize_applicant 写入，可信）；缺失时回退
    // 实例发起人 username（API 直调旧路径）。
    let starter: String = sqlx::query_scalar(
        "SELECT starter FROM infra_flow_instance WHERE id=$1 AND tenant_id=$2",
    )
    .bind(instance_id)
    .bind(tenant.id())
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?
    .unwrap_or_default();
    let dept_id = match payload
        .get("deptId")
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
    {
        Some(id) => Some(id),
        None => crate::dept::resolve_user_dept_id(pool, &starter, tenant.id()).await,
    };
    let Some(dept_id) = dept_id else {
        return Err("申请人未归属部门且未指定 VLAN，无法分配地址".to_string());
    };
    let candidates = dept_chain_vlans(pool, tenant.id(), dept_id).await?;
    if candidates.is_empty() {
        return Err("申请人部门（含上级）未绑定启用的 VLAN，请联系管理员配置".to_string());
    }
    // payload.vlanId 必须在部门链绑定集合内（防冒绑其他部门的网段）。
    let requested_vlan = payload.get("vlanId").and_then(Value::as_i64);
    let vlan = match requested_vlan {
        Some(id) => candidates
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| "指定的 VLAN 未绑定在申请人部门（或其上级）上".to_string())?,
        None => candidates.first().unwrap(),
    };

    let Some((first, last)) = usable_bounds(&vlan.cidr) else {
        return Err(format!("VLAN「{}」网段配置无效：{}", vlan.name, vlan.cidr));
    };
    if first > last {
        return Err(format!("VLAN「{}」网段过小，无可用地址", vlan.name));
    }
    let reserved = parse_reserved_ranges(&vlan.reserved_ranges).unwrap_or_default();
    let reserved = clamp_ranges(&reserved, first, last);
    let gateway_u32 = ip_to_u32(&vlan.gateway);
    // 子网划分隔离：本段内更小的下级段范围一律视为已占用。
    let nested = nested_vlan_ranges(pool, tenant.id(), vlan.id, (first, last)).await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("开启分配事务失败: {e}"))?;
    // 同 VLAN 串行化：占用读取、地址选取与落库在同一把事务级锁内。
    let acquired: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("rustset:vlan:{}", vlan.id))
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| format!("获取分配锁失败: {e}"))?;
    if !acquired {
        return Err("该 VLAN 正在分配地址，请稍后重试".to_string());
    }

    // 指定 IP：必须在网段内且未被占用（占用即报错，不悄悄换号）；
    // 非法格式不阻塞流程，转自动分配（前端已校验，API 直调兜底）。
    let requested_ip = payload
        .get("requestedIp")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if let Some(requested) = requested_ip {
        if let Some(ip) = ip_to_u32(requested) {
            if !(first..=last).contains(&ip) {
                return Err(format!(
                    "指定地址 {requested} 不在 VLAN「{}」网段 {} 内",
                    vlan.name, vlan.cidr
                ));
            }
            let occupied = occupied_set(&mut tx, tenant.id(), vlan.id, &vlan.cidr).await?;
            if occupied.contains(&ip)
                || gateway_u32 == Some(ip)
                || reserved.iter().any(|(s, e)| *s <= ip && ip <= *e)
                || nested.iter().any(|(s, e)| *s <= ip && ip <= *e)
            {
                return Err(format!("指定地址 {requested} 已被占用或保留"));
            }
            let Some(allocation_id) =
                insert_allocation(&mut tx, tenant.id(), vlan.id, ip, instance_id, payload).await?
            else {
                return Err(format!("指定地址 {requested} 已被占用或保留"));
            };
            tx.commit().await.map_err(|e| e.to_string())?;
            return load_allocation_output(pool, tenant.id(), allocation_id, "requested")
                .await?
                .ok_or_else(|| "分配记录读取失败".to_string());
        }
        tracing::warn!(instance_id, requested, "requestedIp 格式无效，转自动分配");
    }

    // 自动分配：占用集合 + 排除集 + 下级子段，取最小空闲；唯一索引冲突时换号重试。
    let mut blocked: BTreeSet<u32> = BTreeSet::new();
    for (start, end) in &reserved {
        blocked.extend(*start..=*end);
    }
    for (start, end) in &nested {
        blocked.extend(*start..=*end);
    }
    if let Some(gw) = gateway_u32 {
        blocked.insert(gw);
    }
    let mut allocated: Option<i64> = None;
    for _ in 0..3 {
        let occupied = occupied_set(&mut tx, tenant.id(), vlan.id, &vlan.cidr).await?;
        blocked.extend(occupied.iter().copied());
        let Some(ip) = pick_free_address(first, last, &blocked) else {
            return Err(format!("VLAN「{}」（{}）已无空闲地址", vlan.name, vlan.cidr));
        };
        match insert_allocation(&mut tx, tenant.id(), vlan.id, ip, instance_id, payload).await? {
            Some(allocation_id) => {
                allocated = Some(allocation_id);
                break;
            }
            // 并发冲突（唯一索引兜底命中）：换号重试。
            None => continue,
        }
    }
    let Some(allocation_id) = allocated else {
        return Err("地址分配并发冲突，请重试".to_string());
    };
    tx.commit().await.map_err(|e| e.to_string())?;
    load_allocation_output(pool, tenant.id(), allocation_id, "auto")
        .await?
        .ok_or_else(|| "分配记录读取失败".to_string())
}

/// 占用集合：本 VLAN 在用/预留地址 + 终端台账内落在网段的存量在用 IP。
async fn occupied_set(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: i64,
    vlan_pk: i64,
    cidr: &str,
) -> Result<BTreeSet<u32>, String> {
    let Some((network, broadcast)) = cidr_bounds(cidr) else {
        return Ok(BTreeSet::new());
    };
    let mut occupied = BTreeSet::new();
    let pool_rows: Vec<String> = sqlx::query_scalar(
        "SELECT ip_address FROM infra_ip_allocation
         WHERE tenant_id=$1 AND vlan_id=$2 AND status IN ('reserved','active') AND deleted=0",
    )
    .bind(tenant_id)
    .bind(vlan_pk)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    for ip in pool_rows {
        if let Some(value) = ip_to_u32(&ip) {
            occupied.insert(value);
        }
    }
    // 存量兼容：台账里手工录入、非本池来源的终端在用 IP 也算占用。
    let terminal_rows: Vec<String> = sqlx::query_scalar(
        "SELECT ip_address FROM infra_terminal
         WHERE tenant_id=$1 AND deleted=0 AND status='active'
           AND ip_address IS NOT NULL AND ip_address <> ''",
    )
    .bind(tenant_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| e.to_string())?;
    for cell in terminal_rows {
        for token in cell.split([',', ';', ' ']) {
            let Some(value) = ip_to_u32(token) else {
                continue;
            };
            if value >= network && value <= broadcast {
                occupied.insert(value);
            }
        }
    }
    Ok(occupied)
}

/// 写预留行；唯一索引冲突返回 None（并发换号重试）。
async fn insert_allocation(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: i64,
    vlan_pk: i64,
    ip: u32,
    instance_id: i64,
    payload: &Value,
) -> Result<Option<i64>, String> {
    let field = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO infra_ip_allocation
             (vlan_id, ip_address, status, flow_instance_id, mac_address,
              applicant_name, department, creator, tenant_id)
         VALUES ($1,$2,'reserved',$3,$4,$5,$6,'flow',$7)
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(vlan_pk)
    .bind(u32_to_ip(ip))
    .bind(instance_id)
    .bind(field("macAddress"))
    .bind(field("applicantName"))
    .bind(field("department"))
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| format!("写入分配记录失败: {e}"))
}

/// 读取分配行并组装动作输出（含真实 IP 与 VLAN 信息，供配置步回显与 context）。
async fn load_allocation_output(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    allocation_id: i64,
    mode: &str,
) -> Result<Option<Value>, String> {
    let row = sqlx::query(
        "SELECT a.id, a.ip_address, a.vlan_id, v.vlan_id AS vlan_key,
                v.name, v.cidr, v.gateway
         FROM infra_ip_allocation a
         JOIN infra_vlan v ON v.id=a.vlan_id AND v.deleted=0
         WHERE a.id=$1 AND a.tenant_id=$2",
    )
    .bind(allocation_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(row.map(|row| {
        json!({
            "allocationId": row.get::<i64, _>("id"),
            "vlanId": row.get::<i64, _>("vlan_id"),
            "vlanKey": row.get::<i32, _>("vlan_key"),
            "vlanName": row.get::<String, _>("name"),
            "cidr": row.get::<String, _>("cidr"),
            "gateway": row.get::<String, _>("gateway"),
            "ipAddress": row.get::<String, _>("ip_address"),
            "mode": mode,
        })
    }))
}

// ==================== 生命周期钩子（workflow 调用） ====================

/// 实例终止时释放仍处预留态的地址（取消/拒绝/失败收尾调用；尽力而为）。
pub(crate) async fn release_reserved_for_instance(pool: &sqlx::PgPool, instance_id: i64) {
    let result = sqlx::query(
        "UPDATE infra_ip_allocation
         SET status='released', released_at=now(), updater='flow', update_time=now()
         WHERE flow_instance_id=$1 AND status='reserved' AND deleted=0",
    )
    .bind(instance_id)
    .execute(pool)
    .await;
    if let Err(error) = result {
        tracing::warn!(instance_id, %error, "release reserved ip allocation failed");
    }
}

/// 终端退役释放：按 MAC / 终端 id 释放在用与预留地址。
pub(crate) async fn release_for_terminal(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    mac: &str,
    terminal_id: i64,
) {
    let result = sqlx::query(
        "UPDATE infra_ip_allocation
         SET status='released', released_at=now(), updater='flow', update_time=now()
         WHERE tenant_id=$1 AND status IN ('reserved','active') AND deleted=0
           AND (mac_address=$2 OR terminal_id=$3)",
    )
    .bind(tenant_id)
    .bind(mac)
    .bind(terminal_id)
    .execute(pool)
    .await;
    if let Err(error) = result {
        tracing::warn!(terminal_id, %error, "release terminal ip allocation failed");
    }
}

/// 终端变更换址（update_terminal 调用）：让出旧地址，新地址入所属 VLAN 池
/// （active）。新地址不属于任何网段时旧地址仍让出、新地址只记台账（沿用
/// 存量语义），返回 false。
pub(crate) async fn reassign_terminal_ip(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    mac: &str,
    terminal_id: i64,
    new_ip: &str,
) -> Result<bool, String> {
    let Some(ip) = ip_to_u32(new_ip) else {
        return Err(format!("新 IP 格式无效：{new_ip}"));
    };
    // 新地址所属 VLAN：取启用 VLAN 中包含它且最精确（跨度最小）的网段，
    // 子网划分时落入子段池而非上级大池。
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, cidr FROM infra_vlan WHERE tenant_id=$1 AND deleted=0 AND status=0 ORDER BY id")
            .bind(tenant_id)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
    let Some((vlan_pk, cidr)) = rows
        .iter()
        .filter_map(|(id, c)| cidr_bounds(c).map(|b| (b.1 - b.0, *id, c)))
        .filter(|(_, _, c)| {
            cidr_bounds(c).is_some_and(|(net, bcast)| ip >= net && ip <= bcast)
        })
        .min_by_key(|(span, _, _)| *span)
        .map(|(_, id, c)| (id, c.clone()))
    else {
        // 网段外地址：让出旧地址（回池），台账直存新地址。
        release_for_terminal(pool, tenant_id, mac, terminal_id).await;
        return Ok(false);
    };
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("rustset:vlan:{vlan_pk}"))
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    // 先让出本终端既有地址（换址后旧地址即空闲，不参与占用判定）。
    sqlx::query(
        "UPDATE infra_ip_allocation
         SET status='released', released_at=now(), updater='flow', update_time=now()
         WHERE tenant_id=$1 AND (mac_address=$2 OR terminal_id=$3)
           AND status IN ('reserved','active') AND deleted=0",
    )
    .bind(tenant_id)
    .bind(mac)
    .bind(terminal_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    let occupied = occupied_set(&mut tx, tenant_id, vlan_pk, &cidr).await?;
    if occupied.contains(&ip) {
        return Err(format!("新地址 {new_ip} 已被占用"));
    }
    let inserted = sqlx::query_scalar::<_, i64>(
        "INSERT INTO infra_ip_allocation
             (vlan_id, ip_address, status, terminal_id, mac_address, creator, tenant_id)
         VALUES ($1,$2,'active',$3,$4,'flow',$5)
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(vlan_pk)
    .bind(u32_to_ip(ip))
    .bind(terminal_id)
    .bind(mac)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| format!("写入换址记录失败: {e}"))?;
    if inserted.is_none() {
        return Err(format!("新地址 {new_ip} 已被占用"));
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(true)
}

// ==================== HTTP handlers ====================

pub fn routes() -> ApiRouter<InfraState> {
    ApiRouter::new()
        .api_route("/infra/vlan/page", get(vlan_page))
        .api_route("/infra/vlan/list", get(vlan_list))
        .api_route("/infra/vlan/dept-list", get(vlan_dept_list))
        .api_route("/infra/vlan/eligible", get(vlan_eligible))
        .api_route("/infra/vlan/usage", get(vlan_usage))
        .api_route("/infra/vlan/create", post(vlan_create))
        .api_route("/infra/vlan/update", put(vlan_update))
        .api_route("/infra/vlan/delete", delete(vlan_delete))
        .api_route("/infra/ip-allocation/release", post(allocation_release))
        .api_route("/infra/ip-allocation/update", put(allocation_update))
        .api_route("/infra/terminal-ip/eligible-vlans", get(eligible_vlans))
}

async fn vlan_page(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<QueryParams>,
) -> Result<Json<ApiResponse<crate::Page<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let size = p.page_size.unwrap_or(20).clamp(1, 200);
    let offset = (p.page_no.unwrap_or(1).max(1) - 1).saturating_mul(size);
    // 列表直出绑定部门名与在用地址数（避免前端逐行回查）。
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_vlan WHERE tenant_id=$1 AND deleted=0",
    )
    .bind(tenant.id())
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to count vlans"))?;
    let list = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object(
             'id', v.id, 'name', v.name, 'vlanId', v.vlan_id, 'cidr', v.cidr,
             'gateway', v.gateway, 'reservedRanges', v.reserved_ranges,
             'status', v.status, 'remarks', v.remarks, 'createTime', v.create_time,
             'deptNames', COALESCE((SELECT jsonb_agg(d.name ORDER BY d.name)
                 FROM infra_vlan_dept b
                 LEFT JOIN system_dept d ON d.id=b.dept_id AND d.deleted=0
                 WHERE b.vlan_id=v.id AND b.tenant_id=v.tenant_id AND b.deleted=0),
                 '[]'::jsonb),
             'deptIds', COALESCE((SELECT jsonb_agg(b.dept_id)
                 FROM infra_vlan_dept b
                 WHERE b.vlan_id=v.id AND b.tenant_id=v.tenant_id AND b.deleted=0),
                 '[]'::jsonb),
             'usedCount', (SELECT count(*) FROM infra_ip_allocation a
                 WHERE a.vlan_id=v.id AND a.tenant_id=v.tenant_id
                   AND a.status IN ('reserved','active') AND a.deleted=0)
         )
         FROM infra_vlan v
         WHERE v.tenant_id=$1 AND v.deleted=0
         ORDER BY v.id DESC LIMIT $2 OFFSET $3",
    )
    .bind(tenant.id())
    .bind(size)
    .bind(offset)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list vlans"))?;
    Ok(Json(ApiResponse::new(crate::Page { list, total })))
}

async fn vlan_list(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    tenant_table_list(&state.pool, tenant.id(), VLAN).await
}

/// VLAN 的部门绑定清单（编辑弹窗回显）。
async fn vlan_dept_list(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let vlan_id: i64 = p
        .get("vlanId")
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| AppError::bad_request("vlanId is required"))?;
    let rows: Vec<(i64, i64, Option<String>)> = sqlx::query_as(
        "SELECT b.id, b.dept_id, d.name FROM infra_vlan_dept b
         LEFT JOIN system_dept d ON d.id=b.dept_id AND d.deleted=0
         WHERE b.vlan_id=$1 AND b.tenant_id=$2 AND b.deleted=0 ORDER BY b.id",
    )
    .bind(vlan_id)
    .bind(tenant.id())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list vlan depts"))?;
    Ok(Json(ApiResponse::new(
        rows.into_iter()
            .map(|(id, dept_id, name)| {
                json!({ "id": id, "deptId": dept_id, "deptName": name.unwrap_or_default() })
            })
            .collect(),
    )))
}

/// 使用情况：已用/空闲计数与在用明细（管理页排查用）。
async fn vlan_usage(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let id: i64 = p
        .get("id")
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| AppError::bad_request("id is required"))?;
    let vlan = sqlx::query(
        "SELECT id, name, vlan_id, cidr, gateway, reserved_ranges FROM infra_vlan
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(id)
    .bind(tenant.id())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read vlan"))?
    .ok_or_else(|| AppError::not_found("VLAN 不存在"))?;
    let cidr: String = vlan.get("cidr");
    let Some((first, last)) = usable_bounds(&cidr) else {
        return Err(AppError::internal("VLAN 网段配置无效"));
    };
    let reserved =
        parse_reserved_ranges(&vlan.get::<String, _>("reserved_ranges")).unwrap_or_default();
    let reserved = clamp_ranges(&reserved, first, last);
    let excluded: u64 = reserved.iter().map(|(s, e)| (e - s + 1) as u64).sum();
    let capacity = (last - first + 1) as u64;
    let allocations = sqlx::query(
        "SELECT id, ip_address, status, mac_address, applicant_name, department,
                flow_instance_id, terminal_id
         FROM infra_ip_allocation
         WHERE tenant_id=$1 AND vlan_id=$2 AND status IN ('reserved','active') AND deleted=0
         ORDER BY id",
    )
    .bind(tenant.id())
    .bind(id)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list allocations"))?;
    let used = allocations.len() as u64;
    let free = capacity.saturating_sub(excluded).saturating_sub(used);
    Ok(Json(ApiResponse::new(json!({
        "id": vlan.get::<i64, _>("id"),
        "name": vlan.get::<String, _>("name"),
        "vlanId": vlan.get::<i32, _>("vlan_id"),
        "cidr": cidr,
        "gateway": vlan.get::<String, _>("gateway"),
        "total": capacity.saturating_sub(excluded),
        "used": used,
        "free": free,
        "allocations": allocations.iter().map(|row| json!({
            "id": row.get::<i64, _>("id"),
            "ipAddress": row.get::<String, _>("ip_address"),
            "status": row.get::<String, _>("status"),
            "macAddress": row.get::<String, _>("mac_address"),
            "applicantName": row.get::<String, _>("applicant_name"),
            "department": row.get::<String, _>("department"),
            "flowInstanceId": row.get::<Option<i64>, _>("flow_instance_id"),
            "terminalId": row.get::<Option<i64>, _>("terminal_id"),
        })).collect::<Vec<_>>(),
    }))))
}

/// 严格祖先判定：ancestor 是 descendant 的真上级（不含自身）。
fn dept_is_strict_ancestor(
    parent_map: &HashMap<i64, i64>,
    ancestor: i64,
    descendant: i64,
) -> bool {
    if ancestor == descendant {
        return false;
    }
    let mut cursor = descendant;
    let mut hops = 0;
    while let Some(&parent) = parent_map.get(&cursor) {
        if parent <= 0 || hops > 16 {
            return false;
        }
        if parent == ancestor {
            return true;
        }
        cursor = parent;
        hops += 1;
    }
    false
}

/// 部门祖链（含自身）：沿 parent_id 上溯，防环。
fn dept_ancestors_or_self(parent_map: &HashMap<i64, i64>, dept_id: i64) -> HashSet<i64> {    let mut chain = HashSet::new();
    let mut cursor = Some(dept_id);
    while let Some(id) = cursor {
        if !chain.insert(id) {
            break;
        }
        cursor = parent_map.get(&id).copied();
    }
    chain
}

/// 两组部门绑定是否在同一条祖链上（一方是另一方的上级或同部门）。
fn dept_lineage_related(a: &[i64], b: &[i64], parent_map: &HashMap<i64, i64>) -> bool {
    for dept_id in a {
        let chain = dept_ancestors_or_self(parent_map, *dept_id);
        if b.iter().any(|other| chain.contains(other)) {
            return true;
        }
    }
    for dept_id in b {
        let chain = dept_ancestors_or_self(parent_map, *dept_id);
        if a.iter().any(|other| chain.contains(other)) {
            return true;
        }
    }
    false
}

/// 网段重叠校验（排除自身）。跨 VLAN 部分交叠/完全相同会让同一地址在两
/// 个池内各自通过唯一索引校验而重复入账，必须在入口挡住；严格包含视为
/// 子网划分放行，但要求两个 VLAN 的部门在同一条祖链上（子部门从上级
/// 段里切块）——跨分支（兄弟部门）切块仍拒绝。分配侧由 nested_vlan_ranges
/// 隔离。
async fn ensure_no_overlap(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    cidr: &str,
    exclude_id: Option<i64>,
    dept_ids: &[i64],
) -> Result<(), AppError> {
    let Some(bounds) = cidr_bounds(cidr) else {
        return Err(AppError::bad_request("网段格式无效"));
    };
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, name, cidr FROM infra_vlan WHERE tenant_id=$1 AND deleted=0",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to list vlans"))?;
    // 部门祖链判定数据：VLAN→绑定部门、部门→父部门（dept 表不按租户过滤，
    // 与部门链解析同一口径）。
    let bindings: HashMap<i64, Vec<i64>> = {
        let pairs: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT vlan_id, dept_id FROM infra_vlan_dept
             WHERE tenant_id=$1 AND deleted=0",
        )
        .bind(tenant_id)
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to list vlan depts"))?;
        let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
        for (vlan_id, dept_id) in pairs {
            map.entry(vlan_id).or_default().push(dept_id);
        }
        map
    };
    let parent_map: HashMap<i64, i64> = sqlx::query_as(
        "SELECT id, parent_id FROM system_dept WHERE deleted=0",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read depts"))?
    .into_iter()
    .collect();
    for (id, name, other_cidr) in rows {
        if exclude_id == Some(id) {
            continue;
        }
        let Some(other) = cidr_bounds(&other_cidr) else {
            continue;
        };
        if !cidr_overlaps(bounds, other) {
            continue;
        }
        if !overlap_is_carve_out(bounds, other) {
            return Err(AppError::bad_request(format!(
                "网段与 VLAN「{name}」（{other_cidr}）重叠"
            )));
        }
        // 子网划分：仅限同一条部门祖链（本部门/上级/下级）。
        let Some(other_depts) = bindings.get(&id) else {
            return Err(AppError::bad_request(format!(
                "网段与 VLAN「{name}」（{other_cidr}）重叠：对方未绑定部门，无法做子网划分"
            )));
        };
        if dept_ids.is_empty() {
            return Err(AppError::bad_request(
                "请先选择归属部门：仅可在本部门（或其上级/下级）已绑网段内做子网划分",
            ));
        }
        if !dept_lineage_related(dept_ids, other_depts, &parent_map) {
            return Err(AppError::bad_request(format!(
                "网段与 VLAN「{name}」（{other_cidr}）重叠：仅可在本部门（或其上级/下级）已绑网段内做子网划分"
            )));
        }
        // 层级方向不变量：祖先段必须严格包含后代段，否则互不相交。
        // 父部门新建段不得倒挂进子部门段内，也不得与子部门段斜切。
        let new_contains_other = bounds.0 <= other.0 && other.1 <= bounds.1;
        let new_is_ancestor = dept_ids.iter().any(|d| {
            other_depts
                .iter()
                .any(|o| dept_is_strict_ancestor(&parent_map, *d, *o))
        });
        let new_is_descendant = dept_ids.iter().any(|d| {
            other_depts
                .iter()
                .any(|o| dept_is_strict_ancestor(&parent_map, *o, *d))
        });
        if new_is_ancestor && !new_contains_other {
            return Err(AppError::bad_request(format!(
                "网段层级冲突：新段必须包含下级部门「{name}」已绑网段（{other_cidr}），或是互不相交"
            )));
        }
        if new_is_descendant && new_contains_other {
            return Err(AppError::bad_request(format!(
                "网段层级冲突：新段嵌套在下级部门「{name}」已绑网段（{other_cidr}）内，父部门段不得倒挂"
            )));
        }
    }
    Ok(())
}

async fn vlan_create(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<CreateVlanRequest>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    // IP地址范围支持批量（分号/逗号/换行分隔的多条 CIDR/范围/单 IP），
    // 每条各建一行 VLAN（名称/VLAN ID/网关/部门绑定共享），同范围去重。
    let entries = crate::asset::parse_ip_expression(&request.cidr)?;
    let mut unique: Vec<(String, i64, i64)> = Vec::new();
    for (expr, start, end) in entries {
        if unique.iter().any(|(_, s, e)| *s == start && *e == end) {
            continue;
        }
        unique.push((expr, start, end));
    }
    // 批量内部不允许斜切（部分交叠）；包含关系合法（同批同部门，同链）。
    for (index, (_, start, end)) in unique.iter().enumerate() {
        for (_, other_start, other_end) in unique.iter().skip(index + 1) {
            let bounds = (*start as u32, *end as u32);
            let other = (*other_start as u32, *other_end as u32);
            if cidr_overlaps(bounds, other) && !overlap_is_carve_out(bounds, other) {
                return Err(AppError::bad_request(
                    "批量网段之间存在部分交叠，请拆分后分条录入",
                ));
            }
        }
    }
    // 父部门包含关系：子部门的段必须落在上级已绑段内。
    let unique_ranges: Vec<(String, u32, u32)> = unique
        .iter()
        .map(|(expr, start, end)| (expr.clone(), *start as u32, *end as u32))
        .collect();
    ensure_within_ancestor_segments(
        &state.pool,
        tenant.id(),
        &request.dept_ids,
        None,
        &unique_ranges,
    )
    .await?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin transaction"))?;
    let mut created = 0usize;
    let mut first_id = String::new();
    for (expr, _, _) in &unique {
        let entry = CreateVlanRequest {
            cidr: expr.clone(),
            ..request.clone()
        };
        validate_vlan_request(&entry)?;
        ensure_no_overlap(
            &state.pool,
            tenant.id(),
            expr,
            None,
            &request.dept_ids,
        )
        .await?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO infra_vlan
                 (name, vlan_id, cidr, gateway, reserved_ranges, status, remarks, creator, updater, tenant_id)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$8,$9) RETURNING id",
        )
        .bind(request.name.trim())
        .bind(request.vlan_id)
        .bind(expr.trim())
        .bind(request.gateway.trim())
        .bind(request.reserved_ranges.trim())
        .bind(request.status)
        .bind(request.remarks.as_deref().map(str::trim))
        .bind(&user.username)
        .bind(tenant.id())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::bad_request(format!("创建 VLAN 失败: {e}")))?;
        bind_depts(&mut tx, tenant.id(), id, &request.dept_ids, &user.username).await?;
        if first_id.is_empty() {
            first_id = id.to_string();
        }
        created += 1;
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit vlan"))?;
    Ok(Json(ApiResponse::new(first_id)))
}

async fn vlan_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(mut request): Json<rustset_infra_api::UpdateVlanRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    // 编辑仅支持单一表达式（CIDR/范围/单 IP）；批量请走新增。
    let entries = crate::asset::parse_ip_expression(&request.data.cidr)?;
    if entries.len() != 1 {
        return Err(AppError::bad_request(
            "编辑仅支持单一网段表达式，批量请使用新增",
        ));
    }
    request.data.cidr = entries[0].0.clone();
    validate_vlan_request(&request.data)?;
    let (entry_start, entry_end) = {
        let bounds = cidr_bounds(&request.data.cidr)
            .ok_or_else(|| AppError::bad_request("网段格式无效"))?;
        (bounds.0, bounds.1)
    };
    ensure_within_ancestor_segments(
        &state.pool,
        tenant.id(),
        &request.data.dept_ids,
        Some(request.id),
        &[(request.data.cidr.clone(), entry_start, entry_end)],
    )
    .await?;
    ensure_no_overlap(
        &state.pool,
        tenant.id(),
        &request.data.cidr,
        Some(request.id),
        &request.data.dept_ids,
    )
    .await?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin transaction"))?;
    let updated = sqlx::query(
        "UPDATE infra_vlan
         SET name=$3, vlan_id=$4, cidr=$5, gateway=$6, reserved_ranges=$7,
             status=$8, remarks=$9, updater=$10, update_time=now()
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(request.id)
    .bind(tenant.id())
    .bind(request.data.name.trim())
    .bind(request.data.vlan_id)
    .bind(request.data.cidr.trim())
    .bind(request.data.gateway.trim())
    .bind(request.data.reserved_ranges.trim())
    .bind(request.data.status)
    .bind(request.data.remarks.as_deref().map(str::trim))
    .bind(&user.username)
    .execute(&mut *tx)
    .await
    .map_err(|_| AppError::internal("failed to update vlan"))?;
    if updated.rows_affected() == 0 {
        return Err(AppError::not_found("VLAN 不存在"));
    }
    // 绑定全量重建：软删旧行（部分唯一索引只覆盖 deleted=0，不阻塞重绑）。
    sqlx::query(
        "UPDATE infra_vlan_dept SET deleted=1, updater=$3, update_time=now()
         WHERE vlan_id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(request.id)
    .bind(tenant.id())
    .bind(&user.username)
    .execute(&mut *tx)
    .await
    .map_err(|_| AppError::internal("failed to reset vlan depts"))?;
    bind_depts(&mut tx, tenant.id(), request.id, &request.data.dept_ids, &user.username).await?;
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit vlan"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn bind_depts(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: i64,
    vlan_id: i64,
    dept_ids: &[i64],
    username: &str,
) -> Result<(), AppError> {
    for dept_id in dept_ids {
        sqlx::query(
            "INSERT INTO infra_vlan_dept (vlan_id, dept_id, creator, updater, tenant_id)
             VALUES ($1,$2,$3,$3,$4) ON CONFLICT DO NOTHING",
        )
        .bind(vlan_id)
        .bind(dept_id)
        .bind(username)
        .bind(tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| AppError::internal("failed to bind vlan dept"))?;
    }
    Ok(())
}

async fn vlan_delete(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let id: i64 = p
        .get("id")
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| AppError::bad_request("id is required"))?;
    let in_use: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_ip_allocation
         WHERE tenant_id=$1 AND vlan_id=$2 AND status IN ('reserved','active') AND deleted=0",
    )
    .bind(tenant.id())
    .bind(id)
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to count allocations"))?;
    if in_use > 0 {
        return Err(AppError::bad_request(
            "该 VLAN 仍有预留或在用地址，先释放/退役后再删除",
        ));
    }
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin transaction"))?;
    for sql_text in [
        "UPDATE infra_vlan SET deleted=1, updater=$3, update_time=now() WHERE id=$1 AND tenant_id=$2 AND deleted=0",
        "UPDATE infra_vlan_dept SET deleted=1, updater=$3, update_time=now() WHERE vlan_id=$1 AND tenant_id=$2 AND deleted=0",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql_text.to_string()))
            .bind(id)
            .bind(tenant.id())
            .bind(&user.username)
            .execute(&mut *tx)
            .await
            .map_err(|_| AppError::internal("failed to delete vlan"))?;
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit delete"))?;
    Ok(Json(ApiResponse::new(())))
}

/// 人工释放预留地址（误分配兜底）。在用地址须走终端退役。
async fn allocation_release(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<ReleaseIpAllocationRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let updated = sqlx::query(
        "UPDATE infra_ip_allocation
         SET status='released', released_at=now(), updater=$3, update_time=now()
         WHERE id=$1 AND tenant_id=$2 AND status='reserved' AND deleted=0",
    )
    .bind(request.id)
    .bind(tenant.id())
    .bind(&user.username)
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to release allocation"))?;
    if updated.rows_affected() == 0 {
        return Err(AppError::bad_request(
            "预留不存在或已在用（在用地址请通过终端变更退役释放）",
        ));
    }
    Ok(Json(ApiResponse::new(())))
}

/// 配置步人工改址：新地址须同 VLAN 网段内、非网关/保留段且未被占用。
async fn allocation_update(
    State(state): State<InfraState>,
    user: CurrentUser,
    Json(request): Json<UpdateIpAllocationRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let Some(ip) = ip_to_u32(&request.ip_address) else {
        return Err(AppError::bad_request("IP 地址格式无效"));
    };
    let row = sqlx::query(
        "SELECT a.ip_address, a.vlan_id, v.cidr, v.gateway, v.reserved_ranges
         FROM infra_ip_allocation a
         JOIN infra_vlan v ON v.id=a.vlan_id AND v.tenant_id=a.tenant_id AND v.deleted=0
         WHERE a.id=$1 AND a.tenant_id=$2 AND a.deleted=0",
    )
    .bind(request.id)
    .bind(tenant.id())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read allocation"))?
    .ok_or_else(|| AppError::not_found("分配记录不存在"))?;
    let vlan_id: i64 = row.get("vlan_id");
    let old_ip: String = row.get("ip_address");
    let cidr: String = row.get("cidr");
    let Some((first, last)) = usable_bounds(&cidr) else {
        return Err(AppError::internal("VLAN 网段配置无效"));
    };
    if !(first..=last).contains(&ip) {
        return Err(AppError::bad_request(format!("新地址不在网段 {cidr} 内")));
    }
    let reserved =
        parse_reserved_ranges(&row.get::<String, _>("reserved_ranges")).map_err(AppError::bad_request)?;
    let gateway: String = row.get("gateway");
    if Some(ip) == ip_to_u32(&gateway)
        || reserved.iter().any(|(start, end)| *start <= ip && ip <= *end)
    {
        return Err(AppError::bad_request("新地址是网关或保留地址"));
    }
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin transaction"))?;
    sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("rustset:vlan:{vlan_id}"))
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to lock vlan"))?;
    let mut occupied =
        occupied_set(&mut tx, tenant.id(), vlan_id, &cidr).await.map_err(AppError::internal)?;
    // 本行旧地址改址后即让出，不参与占用判定。
    if let Some(old) = ip_to_u32(&old_ip) {
        occupied.remove(&old);
    }
    if occupied.contains(&ip) {
        return Err(AppError::bad_request("新地址已被占用"));
    }
    let updated = sqlx::query(
        "UPDATE infra_ip_allocation SET ip_address=$3, updater=$4, update_time=now()
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(request.id)
    .bind(tenant.id())
    .bind(u32_to_ip(ip))
    .bind(&user.username)
    .execute(&mut *tx)
    .await
    .map_err(|_| AppError::internal("failed to update allocation"))?;
    if updated.rows_affected() == 0 {
        return Err(AppError::not_found("分配记录不存在"));
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit allocation update"))?;
    Ok(Json(ApiResponse::new(())))
}

/// 申请人可用的 VLAN（部门链逐级向上），申报表单数据源。登录即可调用。
async fn eligible_vlans(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let Some(dept_id) = crate::dept::resolve_user_dept_id(&state.pool, &user.username, tenant.id())
        .await
        .filter(|id| *id > 0)
    else {
        return Ok(Json(ApiResponse::new(Vec::new())));
    };
    let candidates =
        dept_chain_vlans(&state.pool, tenant.id(), dept_id).await.map_err(AppError::internal)?;
    Ok(Json(ApiResponse::new(
        candidates
            .into_iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "name": c.name,
                    "cidr": c.cidr,
                    "gateway": c.gateway,
                    "reservedRanges": c.reserved_ranges,
                    "boundDeptName": c.bound_dept_name,
                })
            })
            .collect(),
    )))
}

/// 指定部门（含上级链）当前可用的 VLAN 只读视图——部门管理页「VLAN」
/// 入口用；配置仍在 VLAN 配置页维护。
async fn vlan_eligible(
    State(state): State<InfraState>,
    user: CurrentUser,
    Query(p): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let dept_id: i64 = p
        .get("deptId")
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| AppError::bad_request("deptId is required"))?;
    let candidates = dept_chain_vlans(&state.pool, tenant.id(), dept_id)
        .await
        .map_err(AppError::internal)?;
    Ok(Json(ApiResponse::new(
        candidates
            .into_iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "name": c.name,
                    "vlanKey": c.vlan_key,
                    "cidr": c.cidr,
                    "gateway": c.gateway,
                    "boundDeptName": c.bound_dept_name,
                })
            })
            .collect(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cidr_bounds_parses_and_normalizes_host_bits() {
        assert_eq!(
            cidr_bounds("192.168.1.13/24"),
            Some((0xC0A8_0100, 0xC0A8_01FF))
        );
        assert_eq!(cidr_bounds("10.0.0.5/8"), Some((0x0A00_0000, 0x0AFF_FFFF)));
        assert_eq!(cidr_bounds("1.2.3.4/32"), Some((0x0102_0304, 0x0102_0304)));
        assert_eq!(cidr_bounds("192.168.1.0/33"), None);
        // 单 IP 与范围写法（0102 起支持，与资产网段表达式同格式）。
        assert_eq!(cidr_bounds("10.177.1.2"), Some((0x0AB1_0102, 0x0AB1_0102)));
        assert_eq!(
            cidr_bounds("10.191.0.0-10.191.255.255"),
            Some((0x0ABF_0000, 0x0ABF_FFFF))
        );
        assert_eq!(cidr_bounds("10.1.1.5-50"), Some((0x0A01_0105, 0x0A01_0132)));
        assert_eq!(cidr_bounds("10.1.1.50-5"), None);
        assert_eq!(cidr_bounds("999.1.1.0/24"), None);
    }

    #[test]
    fn ip_u32_roundtrip() {
        let value = ip_to_u32("192.168.1.254").unwrap();
        assert_eq!(u32_to_ip(value), "192.168.1.254");
        assert!(ip_to_u32("999.0.0.1").is_none());
        assert!(ip_to_u32("not-an-ip").is_none());
    }

    #[test]
    fn reserved_ranges_parse_singles_ranges_and_separators() {
        let ranges =
            parse_reserved_ranges("192.168.1.1, 192.168.1.100-192.168.1.150；10.0.0.5").unwrap();
        assert_eq!(ranges.len(), 3);
        assert_eq!(ranges[0], (ip_to_u32("192.168.1.1").unwrap(), ip_to_u32("192.168.1.1").unwrap()));
        assert_eq!(
            ranges[1],
            (
                ip_to_u32("192.168.1.100").unwrap(),
                ip_to_u32("192.168.1.150").unwrap()
            )
        );
        assert!(parse_reserved_ranges("").unwrap().is_empty());
        assert!(parse_reserved_ranges("192.168.1.10-192.168.1.5").is_err());
        assert!(parse_reserved_ranges("abc").is_err());
    }

    #[test]
    fn pick_free_skips_blocked_and_takes_smallest() {
        let first = ip_to_u32("192.168.1.1").unwrap();
        let last = ip_to_u32("192.168.1.254").unwrap();
        let mut blocked = BTreeSet::new();
        blocked.insert(first);
        blocked.insert(ip_to_u32("192.168.1.2").unwrap());
        blocked.insert(ip_to_u32("192.168.1.4").unwrap());
        assert_eq!(pick_free_address(first, last, &blocked), ip_to_u32("192.168.1.3"));
        // 全占满返回 None。
        let mut full = BTreeSet::new();
        full.extend(first..=last);
        assert_eq!(pick_free_address(first, last, &full), None);
    }

    #[test]
    fn cidr_overlaps_detects_intersection() {
        let a = cidr_bounds("192.168.1.0/24").unwrap();
        let b = cidr_bounds("192.168.1.128/25").unwrap();
        let c = cidr_bounds("192.168.2.0/24").unwrap();
        assert!(cidr_overlaps(a, b));
        assert!(!cidr_overlaps(a, c));
    }

    #[test]
    fn clamp_ranges_trims_out_of_bound_entries() {
        let (network, broadcast) = cidr_bounds("192.168.1.0/24").unwrap();
        let ranges = vec![
            (network - 10, network + 5),
            // 越过可用末尾：裁剪到广播地址前一位。
            (broadcast - 5, broadcast + 10),
            // 整段在可用区间之外：丢弃。
            (broadcast + 1, broadcast + 10),
            (
                ip_to_u32("192.168.1.50").unwrap(),
                ip_to_u32("192.168.1.60").unwrap(),
            ),
        ];
        assert_eq!(
            clamp_ranges(&ranges, network + 1, broadcast - 1),
            vec![
                (network + 1, network + 5),
                (broadcast - 5, broadcast - 1),
                (
                    ip_to_u32("192.168.1.50").unwrap(),
                    ip_to_u32("192.168.1.60").unwrap()
                ),
            ]
        );
    }

    #[test]
    fn dept_lineage_related_only_on_same_chain() {
        // RustSet → 深圳总公司 → 研发部门；RustSet → 长沙分公司。
        let parent_map: HashMap<i64, i64> = HashMap::from([
            (101, 1), // 深圳总公司 → RustSet
            (102, 1), // 长沙分公司 → RustSet
            (103, 101), // 研发部门 → 深圳总公司
            (1, 0),
        ]);
        let hq = [101];
        let dev = [103];
        let changsha = [102];
        assert!(dept_lineage_related(&dev, &hq, &parent_map), "下级切块于上级段");
        assert!(dept_lineage_related(&hq, &dev, &parent_map), "上级段含下级切块（编辑父段）");
        assert!(
            !dept_lineage_related(&dev, &changsha, &parent_map),
            "跨分支（兄弟部门）切块拒绝"
        );
    }

    #[test]
    fn overlap_is_carve_out_only_for_strict_containment() {
        let parent = (u32::from(Ipv4Addr::new(10, 177, 0, 0)), u32::from(Ipv4Addr::new(10, 177, 255, 255)));
        let child = (u32::from(Ipv4Addr::new(10, 177, 1, 2)), u32::from(Ipv4Addr::new(10, 177, 1, 2)));
        let small = (u32::from(Ipv4Addr::new(10, 177, 1, 1)), u32::from(Ipv4Addr::new(10, 177, 1, 3)));
        let slant_a = (u32::from(Ipv4Addr::new(10, 177, 1, 1)), u32::from(Ipv4Addr::new(10, 177, 1, 3)));
        let slant_b = (u32::from(Ipv4Addr::new(10, 177, 1, 2)), u32::from(Ipv4Addr::new(10, 177, 1, 4)));
        assert!(overlap_is_carve_out(child, parent), "子段含于父段：子网划分放行");
        assert!(overlap_is_carve_out(parent, child), "父段含子段：同义放行");
        assert!(overlap_is_carve_out(child, small), "子段含于小段：同为父子划分放行");
        assert!(!overlap_is_carve_out(parent, parent), "范围相同：同池重复绑拒绝");
        assert!(!overlap_is_carve_out(slant_a, slant_b), "部分交叠（斜切）拒绝");
    }

    #[test]
    fn validate_vlan_request_enforces_bounds() {
        let valid = CreateVlanRequest {
            name: "办公网研发".to_string(),
            vlan_id: 100,
            cidr: "192.168.1.0/24".to_string(),
            gateway: "192.168.1.1".to_string(),
            reserved_ranges: "192.168.1.200-192.168.1.250".to_string(),
            dept_ids: vec![103],
            status: 0,
            remarks: None,
        };
        let (_, last, reserved) = validate_vlan_request(&valid).unwrap();
        assert_eq!(last, ip_to_u32("192.168.1.254").unwrap());
        assert_eq!(reserved.len(), 1);
        // /31、/32 主机段：段内地址全部可分配（0102 放宽，单 IP 绑定场景）。
        let single = CreateVlanRequest {
            cidr: "10.177.1.2/32".to_string(),
            gateway: "10.177.1.1".to_string(),
            reserved_ranges: String::new(),
            ..valid.clone()
        };
        let (first, last, _) = validate_vlan_request(&single).unwrap();
        assert_eq!(first, ip_to_u32("10.177.1.2").unwrap());
        assert_eq!(last, ip_to_u32("10.177.1.2").unwrap());
        let p2p = CreateVlanRequest {
            cidr: "10.0.0.10/31".to_string(),
            gateway: "10.0.0.9".to_string(),
            reserved_ranges: String::new(),
            ..valid.clone()
        };
        let (first, last, _) = validate_vlan_request(&p2p).unwrap();
        assert_eq!(first, ip_to_u32("10.0.0.10").unwrap());
        assert_eq!(last, ip_to_u32("10.0.0.11").unwrap());
        // 范围/单 IP 写法：全部地址可用（无网络/广播位概念）。
        let ranged = CreateVlanRequest {
            cidr: "10.191.0.0-10.191.0.3".to_string(),
            gateway: String::new(),
            reserved_ranges: String::new(),
            ..valid.clone()
        };
        let (first, last, _) = validate_vlan_request(&ranged).unwrap();
        assert_eq!(first, ip_to_u32("10.191.0.0").unwrap());
        assert_eq!(last, ip_to_u32("10.191.0.3").unwrap());
        let bare_single = CreateVlanRequest {
            cidr: "10.177.1.2".to_string(),
            gateway: String::new(),
            reserved_ranges: String::new(),
            ..valid.clone()
        };
        let (first, last, _) = validate_vlan_request(&bare_single).unwrap();
        assert_eq!(first, ip_to_u32("10.177.1.2").unwrap());
        assert_eq!(last, ip_to_u32("10.177.1.2").unwrap());
        let cases: Vec<(&str, CreateVlanRequest)> = vec![
            ("vlan_id 0", CreateVlanRequest { vlan_id: 0, ..valid.clone() }),
            ("vlan_id 4095", CreateVlanRequest { vlan_id: 4095, ..valid.clone() }),
            ("bad cidr", CreateVlanRequest { cidr: "192.168.1.999/24".to_string(), ..valid.clone() }),
            ("prefix too small", CreateVlanRequest { cidr: "10.0.0.0/7".to_string(), ..valid.clone() }),
            ("prefix too big", CreateVlanRequest { cidr: "10.0.0.0/33".to_string(), ..valid.clone() }),
            ("range too big", CreateVlanRequest { cidr: "10.0.0.1-11.0.0.1".to_string(), ..valid.clone() }),
            (
                "gateway outside",
                CreateVlanRequest { gateway: "10.0.0.1".to_string(), ..valid.clone() },
            ),
            (
                "reserved outside",
                CreateVlanRequest { reserved_ranges: "10.0.0.1".to_string(), ..valid.clone() },
            ),
            ("bad status", CreateVlanRequest { status: 2, ..valid.clone() }),
            ("empty name", CreateVlanRequest { name: "  ".to_string(), ..valid.clone() }),
        ];
        for (label, request) in cases {
            assert!(validate_vlan_request(&request).is_err(), "{label}");
        }
    }
}
