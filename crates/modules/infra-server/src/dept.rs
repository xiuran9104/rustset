//! 部门解析辅助（0081 资产台账部门绑定）。
//!
//! 与 vlan.rs（终端 IP 按网段分配）解耦：本模块只提供「用户名/部门名 →
//! 部门 id」的解析，供终端入账、终端变更/直改、资源工单交付与
//! create_ticket 动作共用。云/物理资源按使用人部门绑定 dept_id，
//! 与 VLAN 网段划分无关。

/// 按用户名解析部门 id（租户优先；用户名跨租户不唯一）。
/// vlan.rs 的 VLAN 候选解析、actions.rs 终端入账共用。
pub(crate) async fn resolve_user_dept_id(
    pool: &sqlx::PgPool,
    username: &str,
    tenant_id: i64,
) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT dept_id FROM system_users
         WHERE username=$1 AND deleted=0 AND dept_id IS NOT NULL
         ORDER BY (tenant_id=$2) DESC, id LIMIT 1",
    )
    .bind(username)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
}

/// 按部门名解析 id（本租户+租户 0，唯一命中才返回；部门名不唯一，
/// 重名/未命中返回 None 交调用方保留原值）。台账直改与变更流程共用。
pub(crate) async fn resolve_dept_id_by_name(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    name: &str,
) -> Option<i64> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let rows: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM system_dept WHERE name=$1 AND tenant_id IN ($2, 0) AND deleted=0 ORDER BY id",
    )
    .bind(name)
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .ok()?;
    match rows.as_slice() {
        [id] => Some(*id),
        _ => None,
    }
}
