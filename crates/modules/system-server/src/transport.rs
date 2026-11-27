use aide::axum::ApiRouter;
use aide::axum::routing::{get, post};
use axum::{
    Json,
    extract::{Query, State},
    middleware::from_fn_with_state,
};
use rustset_framework_database::DbPool;
use sqlx::Row;
use rustset_framework_common::ApiResponse;
use rustset_framework_security::{CurrentUser, DataScope, authenticate};
use rustset_framework_web::AppError;
use rustset_system_api::{
    CurrentUserResponse, LoginRequest, LogoutRequest, RefreshTokenRequest, SystemCapability,
    TokenResponse,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{SystemState, application};

pub fn routes(state: SystemState) -> ApiRouter {
    let protected = ApiRouter::new()
        .api_route("/system/auth/me", get(me))
        .api_route("/system/auth/get-permission-info", get(permission_info))
        .merge(crate::audit::routes())
        .merge(crate::management::routes())
        .route_layer(from_fn_with_state(state.tokens.clone(), authenticate));

    ApiRouter::new()
        .api_route("/system/capabilities", get(capabilities))
        .api_route("/system/auth/login", post(login))
        .api_route("/system/tenant/simple-list", get(tenant_simple_list))
        .api_route("/system/tenant/get-by-website", get(tenant_by_website))
        .api_route(
            "/system/auth/refresh-token",
            get(refresh_token).post(refresh_token),
        )
        .api_route("/system/auth/logout", post(logout))
        .merge(protected)
        .with_state(state)
}

async fn capabilities() -> Json<ApiResponse<SystemCapability>> {
    Json(ApiResponse::new(SystemCapability::default()))
}

async fn tenant_simple_list(
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object(
                    'id', id,
                    'name', name,
                    'contactUserId', contact_user_id,
                    'contactName', contact_name,
                    'contactMobile', contact_mobile,
                    'status', status,
                    'websites', string_to_array(websites, ','),
                    'packageId', package_id,
                    'expireTime', expire_time,
                    'accountCount', account_count,
                    'createTime', create_time,
                    'updateTime', update_time
                )
         FROM system_tenant
         WHERE deleted = 0 AND status = 0
         ORDER BY id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list tenants"))?;

    Ok(Json(ApiResponse::new(rows)))
}

async fn tenant_by_website(
    State(state): State<SystemState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let website = params
        .get("website")
        .map(String::as_str)
        .unwrap_or_default();
    let row = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object(
                    'id', id,
                    'name', name,
                    'contactUserId', contact_user_id,
                    'contactName', contact_name,
                    'contactMobile', contact_mobile,
                    'status', status,
                    'websites', string_to_array(websites, ','),
                    'packageId', package_id,
                    'expireTime', expire_time,
                    'accountCount', account_count,
                    'createTime', create_time,
                    'updateTime', update_time
                )
         FROM system_tenant
         WHERE deleted = 0 AND status = 0
           AND ($1 = '' OR (','||websites||',') LIKE ('%,'||$1||',%'))
         ORDER BY id
         LIMIT 1",
    )
    .bind(website)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to get tenant"))?;
    Ok(Json(ApiResponse::new(row.unwrap_or_else(|| json!({})))))
}

async fn login(
    State(state): State<SystemState>,
    Json(request): Json<LoginRequest>,
) -> Result<Json<ApiResponse<TokenResponse>>, AppError> {
    application::login(&state, request)
        .await
        .map(|response| Json(ApiResponse::new(response)))
        .map_err(|error| match error {
            application::LoginError::InvalidCredentials => {
                AppError::unauthorized("invalid username or password")
            }
            application::LoginError::Disabled => AppError::forbidden("account is disabled"),
            application::LoginError::Locked => AppError::forbidden("account is locked"),
            application::LoginError::Internal => AppError::internal("authentication failed"),
        })
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RefreshTokenQuery {
    #[serde(alias = "refreshToken")]
    refresh_token: String,
}

async fn refresh_token(
    State(state): State<SystemState>,
    Query(query): Query<RefreshTokenQuery>,
) -> Result<Json<ApiResponse<TokenResponse>>, AppError> {
    application::refresh(
        &state,
        RefreshTokenRequest {
            refresh_token: query.refresh_token,
        },
    )
    .await
    .map(|response| Json(ApiResponse::new(response)))
    .map_err(refresh_error)
}

async fn logout(
    State(state): State<SystemState>,
    Json(request): Json<LogoutRequest>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    application::logout(&state, request.refresh_token.as_deref())
        .await
        .map(|()| Json(ApiResponse::new(())))
        .map_err(refresh_error)
}

fn refresh_error(error: application::RefreshError) -> AppError {
    match error {
        application::RefreshError::Invalid => AppError::unauthorized("invalid refresh token"),
        application::RefreshError::Disabled => AppError::forbidden("account is disabled"),
        application::RefreshError::Locked => AppError::forbidden("account is locked"),
        application::RefreshError::Internal => AppError::internal("authentication failed"),
    }
}

async fn me(user: CurrentUser) -> Json<ApiResponse<CurrentUserResponse>> {
    let permissions = user.permissions.iter().map(ToString::to_string).collect();
    let data_scope = match user.data_scope {
        DataScope::SelfOnly => "self_only",
        DataScope::Department => "department",
        DataScope::Organization => "organization",
        DataScope::All => "all",
    };

    Json(ApiResponse::new(CurrentUserResponse {
        user_id: user.user_id,
        username: user.username,
        tenant_id: user.tenant_id,
        role_codes: user.role_codes,
        permissions,
        data_scope: data_scope.into(),
    }))
}

#[derive(sqlx::FromRow)]
struct AuthorizedMenuRow {
    id: i64,
    parent_id: i64,
    sort: i32,
    name: String,
    path: Option<String>,
    component: Option<String>,
    component_name: Option<String>,
    active_menu_id: Option<i64>,
    icon: Option<String>,
    visible: bool,
    keep_alive: bool,
    always_show: bool,
}

/// 补齐祖先目录：授权/套餐可能只含页面，目录是菜单树的载体（无
/// permission、纯结构），缺目录时子节点成孤儿、build_menu_tree 渲染不上。
/// 对结果集做祖先闭包，缺的目录行按同结构查回并追加。
async fn with_ancestor_menus(
    pool: &DbPool,
    rows: Vec<AuthorizedMenuRow>,
) -> Result<Vec<AuthorizedMenuRow>, AppError> {
    let parent_edges: Vec<(i64, i64)> =
        sqlx::query_as("SELECT id, parent_id FROM system_menu WHERE deleted = 0")
            .fetch_all(pool)
            .await
            .map_err(|_| AppError::internal("failed to read menu tree"))?;
    let parent_of: std::collections::HashMap<i64, i64> = parent_edges.into_iter().collect();
    let mut known: std::collections::HashSet<i64> =
        rows.iter().map(|row| row.id).collect();
    let mut missing: Vec<i64> = Vec::new();
    for row in &rows {
        let mut cursor = row.id;
        for _ in 0..16 {
            let Some(parent) = parent_of.get(&cursor).copied() else {
                break;
            };
            if parent == 0 {
                break;
            }
            if !known.insert(parent) {
                break; // 祖先已在（其祖先必然已覆盖）
            }
            missing.push(parent);
            cursor = parent;
        }
    }
    if missing.is_empty() {
        return Ok(rows);
    }
    let placeholders = rustset_framework_database::expand_in_placeholders(&missing, 1);
    let sql = sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT m.id, m.parent_id, m.sort, m.name, m.path, m.component,
                m.component_name, m.active_menu_id, m.icon, m.visible,
                m.keep_alive, m.always_show
         FROM system_menu m
         WHERE m.deleted = 0 AND m.status = 0 AND m.id IN ({placeholders})"
    ));
    let mut query = sqlx::query_as::<_, AuthorizedMenuRow>(sql);
    for id in &missing {
        query = query.bind(*id);
    }
    let ancestor_rows = query
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to load ancestor menus"))?;
    let mut rows = rows;
    rows.extend(ancestor_rows);
    Ok(rows)
}

async fn authorized_menus(
    pool: &DbPool,
    user_id: &str,
) -> Result<Vec<AuthorizedMenuRow>, AppError> {
    sqlx::query_as::<_, AuthorizedMenuRow>(
        "SELECT DISTINCT m.id, m.parent_id, m.sort, m.name, m.path, m.component,
                m.component_name, m.active_menu_id, m.icon, m.visible,
                m.keep_alive, m.always_show
         FROM system_users u
         JOIN system_tenant tenant
           ON tenant.id = u.tenant_id AND tenant.deleted = 0 AND tenant.status = 0
         LEFT JOIN system_tenant_package package
           ON package.id = tenant.package_id AND package.deleted = 0 AND package.status = 0
         JOIN system_user_role ur ON ur.user_id = u.id AND ur.deleted = 0
         JOIN system_role r ON r.id = ur.role_id AND r.deleted = 0 AND r.status = 0
         LEFT JOIN system_role_menu rm ON rm.role_id = r.id AND rm.deleted = 0
         JOIN system_menu m ON m.deleted = 0 AND m.status = 0 AND m.type <> 3
             AND (
                 r.code = 'super_admin'
                 OR m.id = rm.menu_id
                 OR (
                     m.visible = false
                     AND m.active_menu_id IS NOT NULL
                     AND EXISTS (
                         SELECT 1
                         FROM system_role_menu owner_rm
                         WHERE owner_rm.role_id = r.id
                           AND owner_rm.menu_id = m.active_menu_id
                           AND owner_rm.deleted = 0
                     )
                 )
                 -- 租户管理员：菜单直接由套餐推导（单一数据源，不依赖
                 -- role_menu 快照；套餐调整即时生效）。
                 OR (
                     r.code = 'tenant_admin'
                     AND EXISTS (
                         SELECT 1
                         FROM jsonb_array_elements_text(package.menu_ids::jsonb) ta(menu_id)
                         WHERE ta.menu_id::bigint = m.id
                     )
                 )
                 OR (
                     r.code = 'tenant_admin'
                     AND m.visible = false
                     AND m.active_menu_id IS NOT NULL
                     AND EXISTS (
                         SELECT 1
                         FROM jsonb_array_elements_text(package.menu_ids::jsonb) ta(menu_id)
                         WHERE ta.menu_id::bigint = m.active_menu_id
                     )
                 )
             )
             AND (
                 tenant.package_id = 0
                 OR EXISTS (
                     SELECT 1
                     FROM jsonb_array_elements_text(package.menu_ids::jsonb) allowed(menu_id)
                     WHERE allowed.menu_id::bigint = m.id
                 )
                 OR (
                     m.visible = false
                     AND m.active_menu_id IS NOT NULL
                     AND EXISTS (
                         SELECT 1
                         FROM jsonb_array_elements_text(package.menu_ids::jsonb) allowed(menu_id)
                         WHERE allowed.menu_id::bigint = m.active_menu_id
                     )
                 )
             )
         WHERE u.identity_uuid = $1
           AND u.deleted = 0 AND u.status = 0
         ORDER BY m.id",
    )
    .bind(uuid::Uuid::parse_str(user_id).unwrap_or_default())
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to load authorized menus"))
}

async fn permission_info(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let profile_row = sqlx::query(
        "SELECT id, nickname, avatar, dept_id, username, email, tenant_id
         FROM system_users
         WHERE identity_uuid = $1 AND deleted = 0
         ORDER BY id
         LIMIT 1",
    )
    .bind(uuid::Uuid::parse_str(&user.user_id).unwrap_or_default())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to load user profile"))?;
    let row = profile_row.as_ref();
    let profile = json!({
        "id": row.map(|r| r.get::<i64, _>("id")).unwrap_or_default(),
        "nickname": row.map(|r| r.get::<String, _>("nickname")).unwrap_or_else(|| user.username.clone()),
        "avatar": row.and_then(|r| r.get::<Option<String>, _>("avatar")).unwrap_or_default(),
        "deptId": row.and_then(|r| r.get::<Option<i64>, _>("dept_id")),
        "username": row.map(|r| r.get::<String, _>("username")).unwrap_or_else(|| user.username.clone()),
        "email": row.and_then(|r| r.get::<Option<String>, _>("email")).unwrap_or_default(),
    });

    // 租户访问视角：请求头 visit-tenant-id 生效时 CurrentUser.tenant_id 已被
    // 中间件改写为目标租户。此时菜单按目标租户的套餐出（访问者看该租户
    // 买了什么，超管的全部菜单旁路不生效）；本租户则照常按本人角色算。
    let own_tenant = row.and_then(|r| r.get::<Option<i64>, _>("tenant_id"));
    let active_tenant = user
        .tenant_id
        .as_deref()
        .and_then(|id| id.parse::<i64>().ok());
    let menus = match (active_tenant, own_tenant) {
        (Some(active), Some(own)) if active != own => {
            visit_scoped_menus(&state.pool, active).await?
        }
        _ => authorized_menus(&state.pool, &user.user_id).await?,
    };
    // 目录是菜单树的载体：授权/套餐只含页面时向上补齐祖先目录，
    // 否则 build_menu_tree 挂不上子节点（侧边栏缺目录）。
    let menus = with_ancestor_menus(&state.pool, menus).await?;

    let menu_tree = build_menu_tree(&menus, 0);
    let permissions = user
        .permissions
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    Ok(Json(ApiResponse::new(json!({
        "user": profile,
        "roles": user.role_codes,
        "permissions": permissions,
        "menus": menu_tree
    }))))
}

/// 租户访问视角的菜单：目标租户套餐内的可见菜单（含隐藏的详情子页）。
/// 与 authorized_menus 的套餐过滤同构，但不走访问者角色（超管旁路不生效）。
async fn visit_scoped_menus(
    pool: &DbPool,
    tenant_id: i64,
) -> Result<Vec<AuthorizedMenuRow>, AppError> {
    sqlx::query_as::<_, AuthorizedMenuRow>(
        "SELECT DISTINCT m.id, m.parent_id, m.sort, m.name, m.path, m.component,
                m.component_name, m.active_menu_id, m.icon, m.visible,
                m.keep_alive, m.always_show
         FROM system_tenant t
         LEFT JOIN system_tenant_package package
           ON package.id = t.package_id AND package.deleted = 0 AND package.status = 0
         JOIN system_menu m ON m.deleted = 0 AND m.status = 0 AND m.type <> 3
             AND (
                 EXISTS (
                     SELECT 1 FROM jsonb_array_elements_text(package.menu_ids::jsonb) allowed(menu_id)
                     WHERE allowed.menu_id::bigint = m.id
                 )
                 OR (
                     m.visible = false
                     AND m.active_menu_id IS NOT NULL
                     AND EXISTS (
                         SELECT 1
                         FROM jsonb_array_elements_text(package.menu_ids::jsonb) allowed(menu_id)
                         WHERE allowed.menu_id::bigint = m.active_menu_id
                     )
                 )
             )
         WHERE t.id = $1 AND t.deleted = 0 AND t.status = 0",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to load visit-scoped menus"))
}

fn build_menu_tree(rows: &[AuthorizedMenuRow], parent_id: i64) -> Vec<Value> {
    let mut children = rows
        .iter()
        .filter(|row| row.parent_id == parent_id)
        .map(|row| {
            json!({
                "id": row.id,
                "parentId": row.parent_id,
                "name": row.name,
                "path": row.path,
                "component": row.component,
                "componentName": row.component_name,
                "activeMenuId": row.active_menu_id,
                "icon": row.icon,
                "visible": row.visible,
                "keepAlive": row.keep_alive,
                "alwaysShow": row.always_show,
                "children": build_menu_tree(rows, row.id)
            })
        })
        .collect::<Vec<_>>();
    children.sort_by_key(|node| {
        rows.iter()
            .find(|row| row.id == node["id"].as_i64().unwrap_or_default())
            .map(|row| (row.sort, row.id))
            .unwrap_or_default()
    });
    children
}
