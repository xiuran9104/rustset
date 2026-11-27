use axum::{
    extract::{Request, State},
    http::header::AUTHORIZATION,
    middleware::Next,
    response::Response,
};
use rustset_framework_security::{CurrentUser, Permission, SecurityError};
use uuid::Uuid;

use crate::{SystemState, cache, infrastructure};

/// 租户切换请求头（前端 accessStore.visitTenantId）。
const VISIT_TENANT_HEADER: &str = "visit-tenant-id";

/// 是否允许跨租户访问：超管，或持有「租户切换」按钮权限（菜单 5010）。
fn may_visit_tenants(user: &CurrentUser) -> bool {
    user.role_codes.iter().any(|code| code == "super_admin")
        || Permission::new("system:tenant:visit")
            .map(|permission| user.can(&permission))
            .unwrap_or(false)
}

#[derive(Clone)]
pub struct DatabaseAuthState {
    state: SystemState,
}

impl DatabaseAuthState {
    pub(crate) fn new(state: SystemState) -> Self {
        Self { state }
    }
}

/// Validates bearer tokens against RustSet system storage and replaces JWT-embedded
/// authorization data with the user's current roles and permissions.
/// Requests without a bearer token continue so public routes remain public;
/// their route-level authentication still rejects missing credentials where required.
pub async fn authenticate_from_database(
    State(auth): State<DatabaseAuthState>,
    mut request: Request,
    next: Next,
) -> Result<Response, SecurityError> {
    let Some(authorization) = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return Ok(next.run(request).await);
    };
    let token = authorization
        .strip_prefix("Bearer ")
        .ok_or(SecurityError::InvalidCredentials)?;
    // MCP API Key（mcp_ 前缀）不是 JWT，由 /mcp 路由内的密钥鉴权接管；
    // 这里必须放行，否则网关层会先以 JWT 校验拒绝外部 MCP 客户端。
    if token.starts_with("mcp_") {
        return Ok(next.run(request).await);
    }
    let claims = auth.state.tokens.verify_access_token(token)?;
    let user_id = Uuid::parse_str(&claims.sub).map_err(|_| SecurityError::InvalidCredentials)?;

    let is_active = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (
             SELECT 1
             FROM system_oauth2_access_token access
             JOIN system_users users ON users.id = access.user_id
             WHERE access.access_token = $1
               AND users.identity_uuid = $2
               AND access.deleted = 0
               AND access.expires_time > now()
               AND users.deleted = 0
               AND users.status = 0
         )",
    )
    .bind(token)
    .bind(user_id)
    .fetch_one(&auth.state.pool)
    .await
    .map_err(|_| SecurityError::InvalidCredentials)?;
    if !is_active {
        return Err(SecurityError::InvalidCredentials);
    }

    let account = infrastructure::find_account_by_id(&auth.state.pool, user_id)
        .await
        .map_err(|_| SecurityError::InvalidCredentials)?
        .ok_or(SecurityError::InvalidCredentials)?;
    let mut current_user: CurrentUser = cache::load_current_user(&auth.state, &account)
        .await
        .map_err(|_| SecurityError::InvalidCredentials)?;
    // Tenant ownership is authoritative in the freshly loaded account, not in
    // a cached authorization snapshot (which may predate a tenant transfer).
    current_user.tenant_id = account.tenant_id.clone();
    // 租户切换：持有 system:tenant:visit（或超管）的管理员可按 visit-tenant-id
    // 头把数据视角切到目标租户（启用且未删除，否则静默回退本租户）。
    // current_user 是缓存条目的独立副本，改租户不污染缓存；权限集仍取本账号，
    // 数据隔离由各查询的 tenant_id 过滤保证。
    if let Some(visit_tenant) = request
        .headers()
        .get(VISIT_TENANT_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<i64>().ok())
    {
        let own_tenant = current_user
            .tenant_id
            .as_deref()
            .and_then(|id| id.parse::<i64>().ok());
        if own_tenant != Some(visit_tenant) && may_visit_tenants(&current_user) {
            let visitable = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                     SELECT 1
                     FROM system_tenant
                     WHERE id = $1 AND deleted = 0 AND status = 0
                 )",
            )
            .bind(visit_tenant)
            .fetch_one(&auth.state.pool)
            .await
            .unwrap_or(false);
            if visitable {
                current_user.tenant_id = Some(visit_tenant.to_string());
            }
        }
    }
    request.extensions_mut().insert(current_user);
    Ok(next.run(request).await)
}
