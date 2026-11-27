//! 角色挂载部门（`system_role.dept_id`）的分配规则。
//!
//! - `dept_id = 0`：公司级角色（虚拟租户根）。SaaS 多租户下部门树形态不可控
//!   （可能为空或多顶级森林），真实根节点表达不了"覆盖全租户"，因此公司级
//!   用虚拟根 0 表示：可分配给租户内任何用户，但只有公司级管理员能发放。
//! - `dept_id ≠ 0`：挂载到部门树节点，受两条规则约束：
//!   1. 角色侧：只能分配给「挂载节点子树内」的用户（挂在上级的角色可以发给下级用户）；
//!   2. 操作者侧：非公司级管理员只能发放「挂载节点落在自己部门子树内」的角色，
//!      发放权不逆向流——下级管理员不能把上级挂载或公司级的角色发出去。
//!
//! 公司级 = `super_admin` 或任一角色 `data_scope = 1`（全部数据权限）。
//! 数据权限（data_scope 1-5）语义不变，仍相对用户自己的部门解析。

use std::collections::HashSet;

use rustset_framework_database::{BindIn, expand_in_placeholders};
use rustset_framework_security::{CurrentUser, DataScope};
use rustset_framework_web::AppError;

/// 部门树递归深度上限（防异常成环，正常 ≤3 级）。
const DEPT_TREE_DEPTH_LIMIT: i32 = 8;

pub fn is_company_level(user: &CurrentUser) -> bool {
    user.role_codes.iter().any(|code| code == "super_admin")
        || user.data_scope == DataScope::All
}

/// 节点子树 id 集合（含自身）：向下。
async fn dept_subtree_ids(
    conn: &mut sqlx::PgConnection,
    dept_id: i64,
    tenant_id: i64,
) -> Result<HashSet<i64>, AppError> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE subtree AS (
             SELECT d.id, 0 AS depth FROM system_dept d
             WHERE d.id = $1 AND d.deleted = 0 AND d.tenant_id = $2
             UNION ALL
             SELECT d.id, s.depth + 1 FROM system_dept d
             JOIN subtree s ON d.parent_id = s.id
             WHERE d.deleted = 0 AND d.tenant_id = $2 AND s.depth < $3
         )
         SELECT id FROM subtree",
    )
    .bind(dept_id)
    .bind(tenant_id)
    .bind(DEPT_TREE_DEPTH_LIMIT)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read dept subtree"))?;
    Ok(ids.into_iter().collect())
}

/// 节点自身 + 祖先链：判断「挂载节点是否覆盖该部门」用（节点覆盖自身及其后代，
/// 等价于挂载节点 ∈ 该部门的自身+祖先链）。
async fn dept_self_or_ancestors(
    conn: &mut sqlx::PgConnection,
    dept_id: i64,
    tenant_id: i64,
) -> Result<HashSet<i64>, AppError> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE up AS (
             SELECT d.id, d.parent_id, 0 AS depth FROM system_dept d
             WHERE d.id = $1 AND d.deleted = 0 AND d.tenant_id = $2
             UNION ALL
             SELECT d.id, d.parent_id, up.depth + 1 FROM system_dept d
             JOIN up ON d.id = up.parent_id
             WHERE d.deleted = 0 AND d.tenant_id = $2 AND up.depth < $3
         )
         SELECT id FROM up",
    )
    .bind(dept_id)
    .bind(tenant_id)
    .bind(DEPT_TREE_DEPTH_LIMIT)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read dept ancestors"))?;
    Ok(ids.into_iter().collect())
}

/// 操作者（登录态）的归属部门。查不到（无部门/已删除）返回 None。
async fn operator_dept_id(
    conn: &mut sqlx::PgConnection,
    operator: &CurrentUser,
    tenant_id: i64,
) -> Result<Option<i64>, AppError> {
    let identity_uuid = uuid::Uuid::parse_str(&operator.user_id)
        .map_err(|_| AppError::bad_request("invalid operator identity"))?;
    sqlx::query_scalar::<_, Option<i64>>(
        "SELECT dept_id FROM system_users
         WHERE identity_uuid = $1 AND deleted = 0 AND tenant_id = $2",
    )
    .bind(identity_uuid)
    .bind(tenant_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read operator department"))
    .map(|row| row.flatten())
}

/// 非公司级操作者的管辖子树；公司级返回 None（不限制）。
async fn operator_scope(
    conn: &mut sqlx::PgConnection,
    operator: Option<&CurrentUser>,
    tenant_id: i64,
) -> Result<Option<HashSet<i64>>, AppError> {
    let Some(operator) = operator else {
        return Ok(None);
    };
    if is_company_level(operator) {
        return Ok(None);
    }
    let scope = match operator_dept_id(conn, operator, tenant_id).await? {
        Some(dept_id) => dept_subtree_ids(conn, dept_id, tenant_id).await?,
        None => HashSet::new(),
    };
    Ok(Some(scope))
}

struct MountedRole {
    #[allow(dead_code)]
    id: i64,
    name: String,
    dept_id: i64,
}

/// 拉取这批角色（含公司级 dept_id=0）。不存在的角色由 `replace_roles`
/// 的插入校验兜底，这里只管挂载规则。
async fn bound_roles(
    conn: &mut sqlx::PgConnection,
    role_ids: &[i64],
    tenant_id: i64,
) -> Result<Vec<MountedRole>, AppError> {
    let placeholders = expand_in_placeholders(role_ids, 2);
    // 占位符展开的动态 SQL（受控输入：仅占位符计数）。
    let rows = sqlx::query_as::<_, (i64, String, i64)>(sqlx::AssertSqlSafe(format!(
        "SELECT id, name, dept_id FROM system_role
         WHERE deleted = 0 AND tenant_id = $1 AND id IN ({placeholders})"
    )))
    .bind(tenant_id)
    .bind_in(role_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read role mounts"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name, dept_id)| MountedRole { id, name, dept_id })
        .collect())
}

/// 分配角色前的双侧校验（规则一 + 规则二）。`target_dept` 是目标用户
/// 【分配后】的部门（调用方在事务里先更新部门再校验即可拿到新值）。
pub async fn validate_role_assignment(
    conn: &mut sqlx::PgConnection,
    operator: Option<&CurrentUser>,
    target_dept: Option<i64>,
    role_ids: &[i64],
    tenant_id: i64,
) -> Result<(), AppError> {
    if role_ids.is_empty() {
        return Ok(());
    }
    // 去重，保序
    let mut unique: Vec<i64> = Vec::with_capacity(role_ids.len());
    for id in role_ids {
        if !unique.contains(id) {
            unique.push(*id);
        }
    }
    let roles = bound_roles(conn, &unique, tenant_id).await?;
    if roles.is_empty() {
        return Ok(());
    }

    // 规则一：目标用户的部门必须被角色挂载节点覆盖（挂载节点 ∈ 部门自身+祖先链）。
    // 公司级（dept_id=0）覆盖全租户，天然通过。
    let mounted: Vec<&MountedRole> = roles.iter().filter(|role| role.dept_id != 0).collect();
    let target_chain = match target_dept {
        Some(dept_id) => dept_self_or_ancestors(conn, dept_id, tenant_id).await?,
        // 无部门的用户不能被分配挂载角色
        None => HashSet::new(),
    };
    let out_of_reach: Vec<&str> = mounted
        .iter()
        .filter(|role| !target_chain.contains(&role.dept_id))
        .map(|role| role.name.as_str())
        .collect();
    if !out_of_reach.is_empty() {
        return Err(AppError::bad_request(format!(
            "角色「{}」挂载的部门不覆盖该用户所在部门，无法分配",
            out_of_reach.join("、")
        )));
    }

    // 规则二：非公司级管理员只能发放自己管辖子树内挂载的角色；
    // 公司级角色（dept_id=0）是虚拟租户根，不在任何子树内——只有公司级管理员能发。
    let scope = operator_scope(conn, operator, tenant_id).await?;
    if let Some(scope) = scope {
        let beyond: Vec<&str> = roles
            .iter()
            .filter(|role| !scope.contains(&role.dept_id))
            .map(|role| role.name.as_str())
            .collect();
        if !beyond.is_empty() {
            return Err(AppError::bad_request(format!(
                "角色「{}」为上级/公司级角色，超出您的管辖范围，无法由您分配",
                beyond.join("、")
            )));
        }
    }
    Ok(())
}

/// 角色创建/改挂载时的挂载点校验：节点存在，且在操作者管辖子树内。
pub async fn validate_role_mount(
    conn: &mut sqlx::PgConnection,
    operator: Option<&CurrentUser>,
    dept_id: i64,
    tenant_id: i64,
) -> Result<(), AppError> {
    if dept_id == 0 {
        return Ok(()); // 0 = 全局（未挂载）
    }
    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM system_dept WHERE id = $1 AND deleted = 0 AND tenant_id = $2",
    )
    .bind(dept_id)
    .bind(tenant_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read dept"))?;
    if exists == 0 {
        return Err(AppError::bad_request("挂载部门不存在"));
    }
    let scope = operator_scope(conn, operator, tenant_id).await?;
    if let Some(scope) = scope {
        if !scope.contains(&dept_id) {
            return Err(AppError::bad_request(
                "不能在您的管辖范围之外的部门挂载角色",
            ));
        }
    }
    Ok(())
}

/// 用户调动部门时的冲突检查：现有挂载角色必须仍覆盖新部门，
/// 否则阻止调动（明示冲突角色，不静默摘除）。
pub async fn ensure_roles_cover_dept(
    conn: &mut sqlx::PgConnection,
    user_id: i64,
    new_dept: Option<i64>,
    tenant_id: i64,
) -> Result<(), AppError> {
    let chain = match new_dept {
        Some(dept_id) => dept_self_or_ancestors(conn, dept_id, tenant_id).await?,
        None => HashSet::new(),
    };
    let rows = sqlx::query_as::<_, (String, i64)>(
        "SELECT r.name, r.dept_id
         FROM system_user_role ur
         JOIN system_role r
           ON r.id = ur.role_id AND r.deleted = 0 AND r.tenant_id = $2
         WHERE ur.user_id = $1 AND ur.deleted = 0 AND r.dept_id <> 0",
    )
    .bind(user_id)
    .bind(tenant_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read user roles"))?;
    let conflicts: Vec<String> = rows
        .into_iter()
        .filter(|(_, dept_id)| !chain.contains(dept_id))
        .map(|(name, _)| name)
        .collect();
    if !conflicts.is_empty() {
        return Err(AppError::bad_request(format!(
            "调动后部门不在角色「{}」的挂载子树内，请先调整这些角色的分配",
            conflicts.join("、")
        )));
    }
    Ok(())
}

/// 角色改挂载时的持有者冲突检查：现有分配者的部门必须都落在新挂载子树内。
pub async fn ensure_holders_within_mount(
    conn: &mut sqlx::PgConnection,
    role_id: i64,
    new_dept_id: i64,
    tenant_id: i64,
) -> Result<(), AppError> {
    let subtree = dept_subtree_ids(conn, new_dept_id, tenant_id).await?;
    let depts: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT DISTINCT u.dept_id
         FROM system_user_role ur
         JOIN system_users u ON u.id = ur.user_id AND u.deleted = 0
         WHERE ur.role_id = $1 AND ur.deleted = 0 AND ur.tenant_id = $2",
    )
    .bind(role_id)
    .bind(tenant_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to read role holders"))?;
    let outside = depts
        .into_iter()
        .filter(|dept| !dept.is_some_and(|dept| subtree.contains(&dept)))
        .count();
    if outside > 0 {
        return Err(AppError::bad_request(format!(
            "有 {outside} 个已分配该角色的用户不在新挂载部门的子树内，请先调整他们的角色"
        )));
    }
    Ok(())
}

/// 可分配给目标部门的角色 id 集合（规则一 ∧ 规则二；公司级角色仅对
/// 公司级操作者可见可发），并集上 `held_user_id` 当前已持有的角色
/// （避免编辑视图里出现幽灵 id）。供角色选择下拉过滤用。
pub async fn assignable_role_ids(
    conn: &mut sqlx::PgConnection,
    operator: &CurrentUser,
    target_dept: Option<i64>,
    held_user_id: Option<i64>,
    tenant_id: i64,
) -> Result<HashSet<i64>, AppError> {
    let rows = sqlx::query_as::<_, (i64, i64)>(
        "SELECT id, dept_id FROM system_role WHERE deleted = 0 AND tenant_id = $1",
    )
    .bind(tenant_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| AppError::internal("failed to list roles"))?;
    let chain = match target_dept {
        Some(dept_id) => dept_self_or_ancestors(conn, dept_id, tenant_id).await?,
        None => HashSet::new(),
    };
    let scope = operator_scope(conn, Some(operator), tenant_id).await?;
    let mut allowed: HashSet<i64> = rows
        .into_iter()
        .filter(|(_, dept_id)| {
            // 公司级（0）：覆盖目标部门，但只有公司级操作者（scope=None）能发放；
            // 挂载角色：须覆盖目标部门 且 落在操作者管辖子树内。
            scope.is_none() && *dept_id == 0
                || (chain.contains(dept_id) && scope.as_ref().is_none_or(|s| s.contains(dept_id)))
        })
        .map(|(id, _)| id)
        .collect();
    if let Some(held_user_id) = held_user_id {
        let held: Vec<i64> = sqlx::query_scalar(
            "SELECT role_id FROM system_user_role WHERE user_id = $1 AND deleted = 0",
        )
        .bind(held_user_id)
        .fetch_all(&mut *conn)
        .await
        .map_err(|_| AppError::internal("failed to read held roles"))?;
        allowed.extend(held);
    }
    Ok(allowed)
}
