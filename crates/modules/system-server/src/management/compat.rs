use schemars::JsonSchema;
use std::collections::HashMap;

use crate::{
    SystemState,
    management::shared::{parse_id, require},
};
use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Utc};
use rustset_framework_common::ApiResponse;
use rustset_framework_security::CurrentUser;
use rustset_framework_web::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow};
use rustset_framework_database::{BindIn, DbPool, DbTransaction, expand_in_placeholders};
use uuid::Uuid;

#[derive(Debug, Serialize, JsonSchema)]
struct Page<T> {
    list: Vec<T>,
    total: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QueryParams {
    #[serde(default, rename = "pageNo")]
    page_no: Option<i64>,
    #[serde(default, rename = "pageSize")]
    page_size: Option<i64>,
    /// user/page 专用：username/nickname 关键词（大小写不敏感包含）。
    #[serde(default)]
    keyword: Option<String>,
    /// user/page 专用：select-modal 的精确 id 集合（逗号分隔，如 "1,2,3"）。
    #[serde(default, rename = "userIds")]
    user_ids: Option<String>,
    /// user/page 专用：左侧部门树过滤（含该部门全部子孙部门）。
    #[serde(default, rename = "deptId")]
    dept_id: Option<i64>,
    /// dict-type/page：字典名称模糊（大小写不敏感包含）。
    #[serde(default)]
    name: Option<String>,
    /// dict-type/page：字典类型标识模糊（JSON 键 "type"）。
    #[serde(default)]
    r#type: Option<String>,
    /// dict-data/page：字典标签模糊。
    #[serde(default)]
    label: Option<String>,
    /// dict-data/page：精确 dictType（左栏点选类型行联动右栏）。
    #[serde(default, rename = "dictType")]
    dict_type: Option<String>,
    /// dict 两列表共用：状态精确（0 开启 / 1 停用）。
    #[serde(default)]
    status: Option<i16>,
}

pub fn routes() -> aide::axum::ApiRouter<SystemState> {
    aide::axum::ApiRouter::new()
        .api_route("/system/user/page", aide::axum::routing::get(user_page))
        .api_route("/system/user/list", aide::axum::routing::get(user_list))
        .api_route(
            "/system/user/simple-list",
            aide::axum::routing::get(user_simple_list),
        )
        .api_route(
            "/system/user/get-simple",
            aide::axum::routing::get(user_get),
        )
        .api_route(
            "/system/user/list-by-nickname",
            aide::axum::routing::get(user_simple_list),
        )
        .api_route("/system/user/get", aide::axum::routing::get(user_get))
        .api_route(
            "/system/user/create",
            aide::axum::routing::post(user_create),
        )
        .api_route("/system/user/update", aide::axum::routing::put(user_update))
        .api_route(
            "/system/user/update-status",
            aide::axum::routing::put(user_update_status),
        )
        .api_route(
            "/system/user/update-password",
            aide::axum::routing::put(user_update_password),
        )
        .api_route(
            "/system/user/delete",
            aide::axum::routing::delete(user_delete),
        )
        .api_route(
            "/system/user/delete-list",
            aide::axum::routing::delete(user_delete_list),
        )
        .api_route(
            "/system/user/export-excel",
            aide::axum::routing::get(super::excel::user_export),
        )
        .api_route(
            "/system/user/get-import-template",
            aide::axum::routing::get(super::excel::user_import_template),
        )
        .api_route(
            "/system/user/import",
            aide::axum::routing::post(super::excel::user_import),
        )
        .api_route(
            "/system/dept/get-import-template",
            aide::axum::routing::get(super::excel::dept_import_template),
        )
        .api_route(
            "/system/dept/export-excel",
            aide::axum::routing::get(super::excel::dept_export),
        )
        .api_route(
            "/system/dept/import",
            aide::axum::routing::post(super::excel::dept_import),
        )
        .api_route(
            "/system/role/get-import-template",
            aide::axum::routing::get(super::excel::role_import_template),
        )
        .api_route(
            "/system/role/import",
            aide::axum::routing::post(super::excel::role_import),
        )
        .api_route("/system/role/page", aide::axum::routing::get(role_page))
        .api_route(
            "/system/role/simple-list",
            aide::axum::routing::get(role_list),
        )
        .api_route("/system/role/get", aide::axum::routing::get(role_get))
        .api_route(
            "/system/role/create",
            aide::axum::routing::post(role_create),
        )
        .api_route("/system/role/update", aide::axum::routing::put(role_update))
        .api_route(
            "/system/role/delete",
            aide::axum::routing::delete(role_delete),
        )
        .api_route(
            "/system/role/delete-list",
            aide::axum::routing::delete(role_delete_list),
        )
        .api_route(
            "/system/role/export-excel",
            aide::axum::routing::get(super::excel::role_export),
        )
        .api_route(
            "/system/permission/list-user-roles",
            aide::axum::routing::get(permission_user_roles),
        )
        .api_route(
            "/system/permission/assign-user-role",
            aide::axum::routing::post(permission_assign_user_roles),
        )
        .api_route(
            "/system/permission/assign-dept-role",
            aide::axum::routing::post(permission_assign_dept_roles),
        )
        .api_route(
            "/system/permission/list-role-menus",
            aide::axum::routing::get(permission_role_menus),
        )
        .api_route(
            "/system/permission/assign-role-menu",
            aide::axum::routing::post(permission_assign_role_menus),
        )
        .api_route(
            "/system/permission/assign-role-data-scope",
            aide::axum::routing::post(role_update_data_scope),
        )
        .api_route(
            "/system/menu/page",
            aide::axum::routing::get(menu_page),
        )
        .api_route(
            "/system/menu/simple-list",
            aide::axum::routing::get(menu_list),
        )
        .api_route("/system/menu/list", aide::axum::routing::get(menu_list))
        .api_route(
            "/system/menu/get",
            aide::axum::routing::get(generic_get_menu),
        )
        .api_route(
            "/system/menu/create",
            aide::axum::routing::post(generic_create_menu),
        )
        .api_route(
            "/system/menu/update",
            aide::axum::routing::put(generic_update_menu),
        )
        .api_route(
            "/system/menu/delete",
            aide::axum::routing::delete(generic_delete_menu),
        )
        .api_route(
            "/system/menu/delete-list",
            aide::axum::routing::delete(generic_delete_list_menu),
        )
        .api_route(
            "/system/dept/page",
            aide::axum::routing::get(generic_page_dept),
        )
        .api_route(
            "/system/dept/simple-list",
            aide::axum::routing::get(generic_list_dept),
        )
        .api_route(
            "/system/dept/list",
            aide::axum::routing::get(generic_list_dept),
        )
        .api_route(
            "/system/dept/get",
            aide::axum::routing::get(generic_get_dept),
        )
        .api_route(
            "/system/dept/create",
            aide::axum::routing::post(generic_create_dept),
        )
        .api_route(
            "/system/dept/update",
            aide::axum::routing::put(generic_update_dept),
        )
        .api_route(
            "/system/dept/delete",
            aide::axum::routing::delete(generic_delete_dept),
        )
        .api_route(
            "/system/dept/delete-list",
            aide::axum::routing::delete(generic_delete_list_dept),
        )
        .api_route(
            "/system/post/page",
            aide::axum::routing::get(generic_page_post),
        )
        .api_route(
            "/system/post/simple-list",
            aide::axum::routing::get(generic_list_post),
        )
        .api_route(
            "/system/post/get",
            aide::axum::routing::get(generic_get_post),
        )
        .api_route(
            "/system/post/create",
            aide::axum::routing::post(generic_create_post),
        )
        .api_route(
            "/system/post/update",
            aide::axum::routing::put(generic_update_post),
        )
        .api_route(
            "/system/post/delete",
            aide::axum::routing::delete(generic_delete_post),
        )
        .api_route(
            "/system/post/delete-list",
            aide::axum::routing::delete(generic_delete_list_post),
        )
        .api_route(
            "/system/post/export-excel",
            aide::axum::routing::get(super::excel::post_export),
        )
        .api_route(
            "/system/dict-type/list-all-simple",
            aide::axum::routing::get(generic_list_dict_type),
        )
        .api_route(
            "/system/dict-type/page",
            aide::axum::routing::get(generic_page_dict_type),
        )
        .api_route(
            "/system/dict-type/get",
            aide::axum::routing::get(generic_get_dict_type),
        )
        .api_route(
            "/system/dict-type/create",
            aide::axum::routing::post(generic_create_dict_type),
        )
        .api_route(
            "/system/dict-type/update",
            aide::axum::routing::put(generic_update_dict_type),
        )
        .api_route(
            "/system/dict-type/delete",
            aide::axum::routing::delete(generic_delete_dict_type),
        )
        .api_route(
            "/system/dict-type/delete-list",
            aide::axum::routing::delete(generic_delete_list_dict_type),
        )
        .api_route(
            "/system/dict-type/export-excel",
            aide::axum::routing::get(super::excel::dict_type_export),
        )
        .api_route(
            "/system/dict-data/simple-list",
            aide::axum::routing::get(generic_list_dict_data),
        )
        .api_route(
            "/system/dict-data/page",
            aide::axum::routing::get(generic_page_dict_data),
        )
        .api_route(
            "/system/dict-data/get",
            aide::axum::routing::get(generic_get_dict_data),
        )
        .api_route(
            "/system/dict-data/create",
            aide::axum::routing::post(generic_create_dict_data),
        )
        .api_route(
            "/system/dict-data/update",
            aide::axum::routing::put(generic_update_dict_data),
        )
        .api_route(
            "/system/dict-data/delete",
            aide::axum::routing::delete(generic_delete_dict_data),
        )
        .api_route(
            "/system/dict-data/delete-list",
            aide::axum::routing::delete(generic_delete_list_dict_data),
        )
        .api_route(
            "/system/dict-data/export-excel",
            aide::axum::routing::get(super::excel::dict_data_export),
        )
        .api_route(
            "/system/tenant/page",
            aide::axum::routing::get(generic_page_tenant),
        )
        .api_route(
            "/system/tenant/get",
            aide::axum::routing::get(generic_get_tenant),
        )
        .api_route(
            "/system/tenant/create",
            aide::axum::routing::post(generic_create_tenant),
        )
        .api_route(
            "/system/tenant/update",
            aide::axum::routing::put(generic_update_tenant),
        )
        .api_route(
            "/system/tenant/admin-user",
            aide::axum::routing::get(tenant_admin_user),
        )
        .api_route(
            "/system/tenant/update-admin-user",
            aide::axum::routing::put(tenant_admin_update),
        )
        .api_route(
            "/system/tenant/reset-admin-password",
            aide::axum::routing::put(tenant_admin_reset_password),
        )
        .api_route(
            "/system/tenant/delete",
            aide::axum::routing::delete(generic_delete_tenant),
        )
        .api_route(
            "/system/tenant/delete-list",
            aide::axum::routing::delete(generic_delete_list_tenant),
        )
        .api_route(
            "/system/tenant/export-excel",
            aide::axum::routing::get(super::excel::tenant_export),
        )
        .api_route(
            "/system/tenant-package/page",
            aide::axum::routing::get(generic_page_tenant_package),
        )
        .api_route(
            "/system/tenant-package/get-simple-list",
            aide::axum::routing::get(generic_list_tenant_package),
        )
        .api_route(
            "/system/tenant-package/get",
            aide::axum::routing::get(generic_get_tenant_package),
        )
        .api_route(
            "/system/tenant-package/create",
            aide::axum::routing::post(generic_create_tenant_package),
        )
        .api_route(
            "/system/tenant-package/update",
            aide::axum::routing::put(generic_update_tenant_package),
        )
        .api_route(
            "/system/tenant-package/delete",
            aide::axum::routing::delete(generic_delete_tenant_package),
        )
        .api_route(
            "/system/tenant-package/delete-list",
            aide::axum::routing::delete(generic_delete_list_tenant_package),
        )
        .api_route("/system/area/tree", aide::axum::routing::get(area_tree))
        .api_route(
            "/system/area/get-by-ip",
            aide::axum::routing::get(area_by_ip),
        )
        .api_route(
            "/system/operate-log/page",
            aide::axum::routing::get(operate_log_page),
        )
        .api_route(
            "/system/operate-log/export-excel",
            aide::axum::routing::get(super::excel::operate_log_export),
        )
        .api_route(
            "/system/login-log/page",
            aide::axum::routing::get(login_log_page),
        )
        .api_route(
            "/system/login-log/export-excel",
            aide::axum::routing::get(super::excel::login_log_export),
        )
        .api_route(
            "/system/notice/page",
            aide::axum::routing::get(generic_page_notice),
        )
        .api_route(
            "/system/notice/get",
            aide::axum::routing::get(generic_get_notice),
        )
        .api_route(
            "/system/notice/create",
            aide::axum::routing::post(generic_create_notice),
        )
        .api_route(
            "/system/notice/update",
            aide::axum::routing::put(generic_update_notice),
        )
        .api_route(
            "/system/notice/delete",
            aide::axum::routing::delete(generic_delete_notice),
        )
        .api_route(
            "/system/notice/delete-list",
            aide::axum::routing::delete(generic_delete_list_notice),
        )
        .api_route(
            "/system/notice/push",
            aide::axum::routing::post(super::messaging::notice_push),
        )
        .api_route(
            "/system/user/profile/get",
            aide::axum::routing::get(profile_get),
        )
        .api_route(
            "/system/user/profile/update",
            aide::axum::routing::put(profile_update),
        )
        .api_route(
            "/system/user/profile/update-password",
            aide::axum::routing::put(profile_password),
        )
        .api_route(
            "/system/oauth2-client/page",
            aide::axum::routing::get(generic_page_oauth2_client),
        )
        .api_route(
            "/system/oauth2-client/get",
            aide::axum::routing::get(generic_get_oauth2_client),
        )
        .api_route(
            "/system/oauth2-client/create",
            aide::axum::routing::post(generic_create_oauth2_client),
        )
        .api_route(
            "/system/oauth2-client/update",
            aide::axum::routing::put(generic_update_oauth2_client),
        )
        .api_route(
            "/system/oauth2-client/delete",
            aide::axum::routing::delete(generic_delete_oauth2_client),
        )
        .api_route(
            "/system/oauth2-client/delete-list",
            aide::axum::routing::delete(generic_delete_list_oauth2_client),
        )
        .api_route(
            "/system/oauth2-token/page",
            aide::axum::routing::get(oauth2_token_page),
        )
        .api_route(
            "/system/oauth2-token/delete",
            aide::axum::routing::delete(oauth2_token_delete),
        )
        .api_route(
            "/system/social-client/page",
            aide::axum::routing::get(generic_page_social_client),
        )
        .api_route(
            "/system/social-client/get",
            aide::axum::routing::get(generic_get_social_client),
        )
        .api_route(
            "/system/social-client/create",
            aide::axum::routing::post(generic_create_social_client),
        )
        .api_route(
            "/system/social-client/update",
            aide::axum::routing::put(generic_update_social_client),
        )
        .api_route(
            "/system/social-client/delete",
            aide::axum::routing::delete(generic_delete_social_client),
        )
        .api_route(
            "/system/social-client/delete-list",
            aide::axum::routing::delete(generic_delete_list_social_client),
        )
        .api_route(
            "/system/social-user/page",
            aide::axum::routing::get(social_user_page),
        )
        .api_route(
            "/system/social-user/get",
            aide::axum::routing::get(social_user_get),
        )
        .api_route(
            "/system/social-user/bind",
            aide::axum::routing::post(ok_bool),
        )
        .api_route(
            "/system/social-user/unbind",
            aide::axum::routing::delete(ok_bool),
        )
        .api_route(
            "/system/social-user/simple-list",
            aide::axum::routing::get(social_user_list),
        )
        .api_route(
            "/system/social-user/get-bind-list",
            aide::axum::routing::get(social_user_bind_list),
        )
        .api_route(
            "/system/notify-template/page",
            aide::axum::routing::get(generic_page_notify_template),
        )
        .api_route(
            "/system/notify-template/simple-list",
            aide::axum::routing::get(generic_list_notify_template),
        )
        .api_route(
            "/system/notify-template/get",
            aide::axum::routing::get(generic_get_notify_template),
        )
        .api_route(
            "/system/notify-template/create",
            aide::axum::routing::post(generic_create_notify_template),
        )
        .api_route(
            "/system/notify-template/update",
            aide::axum::routing::put(generic_update_notify_template),
        )
        .api_route(
            "/system/notify-template/delete",
            aide::axum::routing::delete(generic_delete_notify_template),
        )
        .api_route(
            "/system/notify-template/delete-list",
            aide::axum::routing::delete(generic_delete_list_notify_template),
        )
        .api_route(
            "/system/notify-template/export-excel",
            aide::axum::routing::get(super::excel::notify_template_export),
        )
        .api_route(
            "/system/notify-template/send-notify",
            aide::axum::routing::post(super::notify::send_notify),
        )
        .api_route(
            "/system/notify-message/page",
            aide::axum::routing::get(generic_page_notify_message),
        )
        .api_route(
            "/system/notify-message/my-page",
            aide::axum::routing::get(super::notify::my_page),
        )
        .api_route(
            "/system/notify-message/my-list",
            aide::axum::routing::get(super::notify::my_list),
        )
        .api_route(
            "/system/notify-message/get-unread-list",
            aide::axum::routing::get(super::notify::unread_list),
        )
        .api_route(
            "/system/notify-message/get-unread-count",
            aide::axum::routing::get(super::notify::unread_count),
        )
        .api_route(
            "/system/notify-message/update-read",
            aide::axum::routing::put(super::notify::update_read),
        )
        .api_route(
            "/system/notify-message/update-all-read",
            aide::axum::routing::put(super::notify::update_all_read),
        )
        .api_route(
            "/system/mail-account/page",
            aide::axum::routing::get(generic_page_mail_account),
        )
        .api_route(
            "/system/mail-account/simple-list",
            aide::axum::routing::get(generic_list_mail_account),
        )
        .api_route(
            "/system/mail-account/get",
            aide::axum::routing::get(generic_get_mail_account),
        )
        .api_route(
            "/system/mail-account/create",
            aide::axum::routing::post(generic_create_mail_account),
        )
        .api_route(
            "/system/mail-account/update",
            aide::axum::routing::put(generic_update_mail_account),
        )
        .api_route(
            "/system/mail-account/delete",
            aide::axum::routing::delete(generic_delete_mail_account),
        )
        .api_route(
            "/system/mail-account/delete-list",
            aide::axum::routing::delete(generic_delete_list_mail_account),
        )
        .api_route(
            "/system/mail-template/page",
            aide::axum::routing::get(generic_page_mail_template),
        )
        .api_route(
            "/system/mail-template/simple-list",
            aide::axum::routing::get(generic_list_mail_template),
        )
        .api_route(
            "/system/mail-template/get",
            aide::axum::routing::get(generic_get_mail_template),
        )
        .api_route(
            "/system/mail-template/create",
            aide::axum::routing::post(generic_create_mail_template),
        )
        .api_route(
            "/system/mail-template/update",
            aide::axum::routing::put(generic_update_mail_template),
        )
        .api_route(
            "/system/mail-template/delete",
            aide::axum::routing::delete(generic_delete_mail_template),
        )
        .api_route(
            "/system/mail-template/delete-list",
            aide::axum::routing::delete(generic_delete_list_mail_template),
        )
        .api_route(
            "/system/mail-template/send-mail",
            aide::axum::routing::post(super::messaging::mail_template_send),
        )
        .api_route(
            "/system/mail-log/page",
            aide::axum::routing::get(generic_page_mail_log),
        )
        .api_route(
            "/system/mail-log/export-excel",
            aide::axum::routing::get(super::excel::mail_log_export),
        )
        .api_route(
            "/system/sms-channel/page",
            aide::axum::routing::get(generic_page_sms_channel),
        )
        .api_route(
            "/system/sms-channel/simple-list",
            aide::axum::routing::get(generic_list_sms_channel),
        )
        .api_route(
            "/system/sms-channel/get",
            aide::axum::routing::get(generic_get_sms_channel),
        )
        .api_route(
            "/system/sms-channel/create",
            aide::axum::routing::post(generic_create_sms_channel),
        )
        .api_route(
            "/system/sms-channel/update",
            aide::axum::routing::put(generic_update_sms_channel),
        )
        .api_route(
            "/system/sms-channel/delete",
            aide::axum::routing::delete(generic_delete_sms_channel),
        )
        .api_route(
            "/system/sms-channel/delete-list",
            aide::axum::routing::delete(generic_delete_list_sms_channel),
        )
        .api_route(
            "/system/sms-channel/export-excel",
            aide::axum::routing::get(super::excel::sms_channel_export),
        )
        .api_route(
            "/system/sms-template/page",
            aide::axum::routing::get(generic_page_sms_template),
        )
        .api_route(
            "/system/sms-template/simple-list",
            aide::axum::routing::get(generic_list_sms_template),
        )
        .api_route(
            "/system/sms-template/get",
            aide::axum::routing::get(generic_get_sms_template),
        )
        .api_route(
            "/system/sms-template/create",
            aide::axum::routing::post(generic_create_sms_template),
        )
        .api_route(
            "/system/sms-template/update",
            aide::axum::routing::put(generic_update_sms_template),
        )
        .api_route(
            "/system/sms-template/delete",
            aide::axum::routing::delete(generic_delete_sms_template),
        )
        .api_route(
            "/system/sms-template/delete-list",
            aide::axum::routing::delete(generic_delete_list_sms_template),
        )
        .api_route(
            "/system/sms-template/export-excel",
            aide::axum::routing::get(super::excel::sms_template_export),
        )
        .api_route(
            "/system/sms-template/send-sms",
            aide::axum::routing::post(super::messaging::sms_template_send),
        )
        .api_route(
            "/system/sms-log/page",
            aide::axum::routing::get(generic_page_sms_log),
        )
        .api_route(
            "/system/sms-log/export-excel",
            aide::axum::routing::get(super::excel::sms_log_export),
        )
        .api_route(
            "/system/oauth2/authorize",
            aide::axum::routing::get(oauth2_authorize_get).post(oauth2_authorize_post),
        )
}

macro_rules! generic_page_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Query(params): Query<QueryParams>,
        ) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
            require_resource(&user, $kind, "query")?;
            generic_page(&state.pool, $kind, current_tenant_id(&user)?, params).await
        }
    };
}

macro_rules! generic_list_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Query(params): Query<QueryParams>,
        ) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
            require_resource(&user, $kind, "query")?;
            generic_list(&state.pool, $kind, current_tenant_id(&user)?, params).await
        }
    };
}

macro_rules! generic_get_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Query(params): Query<HashMap<String, String>>,
        ) -> Result<Json<ApiResponse<Value>>, AppError> {
            require_resource(&user, $kind, "query")?;
            generic_get(&state.pool, $kind, current_tenant_id(&user)?, params).await
        }
    };
}

macro_rules! generic_create_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Json(payload): Json<Value>,
        ) -> Result<Json<ApiResponse<String>>, AppError> {
            require_resource(&user, $kind, "create")?;
            let result = generic_create(&state.pool, $kind, current_tenant_id(&user)?, payload).await;
            if result.is_ok() && invalidates_authorization($kind) {
                crate::cache::invalidate_all_current_users(&state).await;
            }
            result
        }
    };
}

macro_rules! generic_update_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Json(payload): Json<Value>,
        ) -> Result<Json<ApiResponse<()>>, AppError> {
            require_resource(&user, $kind, "update")?;
            let result = generic_update(&state.pool, $kind, current_tenant_id(&user)?, payload).await;
            if result.is_ok() && invalidates_authorization($kind) {
                crate::cache::invalidate_all_current_users(&state).await;
            }
            result
        }
    };
}

macro_rules! generic_delete_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Query(params): Query<HashMap<String, String>>,
        ) -> Result<Json<ApiResponse<()>>, AppError> {
            require_resource(&user, $kind, "delete")?;
            let result = generic_delete(&state.pool, $kind, current_tenant_id(&user)?, params).await;
            if result.is_ok() && invalidates_authorization($kind) {
                crate::cache::invalidate_all_current_users(&state).await;
            }
            result
        }
    };
}

macro_rules! generic_delete_list_handler {
    ($kind:literal, $handler:ident) => {
        async fn $handler(
            user: CurrentUser,
            State(state): State<SystemState>,
            Query(params): Query<HashMap<String, String>>,
        ) -> Result<Json<ApiResponse<()>>, AppError> {
            require_resource(&user, $kind, "delete")?;
            let result = generic_delete_list(&state.pool, $kind, current_tenant_id(&user)?, params).await;
            if result.is_ok() && invalidates_authorization($kind) {
                crate::cache::invalidate_all_current_users(&state).await;
            }
            result
        }
    };
}

macro_rules! generic_resource_handlers {
    ($kind:literal, $page:ident, $list:ident, $get:ident, $create:ident, $update:ident, $delete:ident, $delete_list:ident) => {
        generic_page_handler!($kind, $page);
        generic_list_handler!($kind, $list);
        generic_get_handler!($kind, $get);
        generic_create_handler!($kind, $create);
        generic_update_handler!($kind, $update);
        generic_delete_handler!($kind, $delete);
        generic_delete_list_handler!($kind, $delete_list);
    };
}

generic_list_handler!("dept", generic_list_dept);
generic_get_handler!("menu", generic_get_menu);
generic_create_handler!("menu", generic_create_menu);
generic_update_handler!("menu", generic_update_menu);
generic_delete_handler!("menu", generic_delete_menu);
generic_delete_list_handler!("menu", generic_delete_list_menu);
generic_get_handler!("dept", generic_get_dept);
generic_create_handler!("dept", generic_create_dept);
generic_update_handler!("dept", generic_update_dept);
generic_delete_handler!("dept", generic_delete_dept);
generic_delete_list_handler!("dept", generic_delete_list_dept);

generic_page_handler!("menu", generic_page_menu);
generic_page_handler!("dept", generic_page_dept);

generic_resource_handlers!(
    "post",
    generic_page_post,
    generic_list_post,
    generic_get_post,
    generic_create_post,
    generic_update_post,
    generic_delete_post,
    generic_delete_list_post
);
generic_resource_handlers!(
    "dict_type",
    generic_page_dict_type,
    generic_list_dict_type,
    generic_get_dict_type,
    generic_create_dict_type,
    generic_update_dict_type,
    generic_delete_dict_type,
    generic_delete_list_dict_type
);
generic_resource_handlers!(
    "dict_data",
    generic_page_dict_data,
    generic_list_dict_data,
    generic_get_dict_data,
    generic_create_dict_data,
    generic_update_dict_data,
    generic_delete_dict_data,
    generic_delete_list_dict_data
);
generic_resource_handlers!(
    "tenant_package",
    generic_page_tenant_package,
    generic_list_tenant_package,
    generic_get_tenant_package,
    generic_create_tenant_package,
    generic_update_tenant_package,
    generic_delete_tenant_package,
    generic_delete_list_tenant_package
);

generic_resource_handlers!(
    "notify_template",
    generic_page_notify_template,
    generic_list_notify_template,
    generic_get_notify_template,
    generic_create_notify_template,
    generic_update_notify_template,
    generic_delete_notify_template,
    generic_delete_list_notify_template
);
generic_resource_handlers!(
    "mail_account",
    generic_page_mail_account,
    generic_list_mail_account,
    generic_get_mail_account,
    generic_create_mail_account,
    generic_update_mail_account,
    generic_delete_mail_account,
    generic_delete_list_mail_account
);
generic_resource_handlers!(
    "mail_template",
    generic_page_mail_template,
    generic_list_mail_template,
    generic_get_mail_template,
    generic_create_mail_template,
    generic_update_mail_template,
    generic_delete_mail_template,
    generic_delete_list_mail_template
);
generic_resource_handlers!(
    "sms_channel",
    generic_page_sms_channel,
    generic_list_sms_channel,
    generic_get_sms_channel,
    generic_create_sms_channel,
    generic_update_sms_channel,
    generic_delete_sms_channel,
    generic_delete_list_sms_channel
);
generic_resource_handlers!(
    "sms_template",
    generic_page_sms_template,
    generic_list_sms_template,
    generic_get_sms_template,
    generic_create_sms_template,
    generic_update_sms_template,
    generic_delete_sms_template,
    generic_delete_list_sms_template
);

generic_page_handler!("tenant", generic_page_tenant);
generic_get_handler!("tenant", generic_get_tenant);
generic_update_handler!("tenant", generic_update_tenant);

/// 删除租户（专用）：级联软删本租户的用户（含引导管理员）、部门、角色、
/// 角色菜单与用户角色绑定——引导管理员只随租户删除（用户删除接口拒删）。
async fn generic_delete_tenant(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require_resource(&user, "tenant", "delete")?;
    let tenant_id = parse_i64_param(&params, "id")?;
    delete_tenants_cascade(&state, &user.username, &[tenant_id]).await
}

async fn generic_delete_list_tenant(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require_resource(&user, "tenant", "delete")?;
    let ids = split_i64_ids(&params);
    if ids.is_empty() {
        return Err(AppError::bad_request("ids are required"));
    }
    delete_tenants_cascade(&state, &user.username, &ids).await
}

/// 租户级联软删（单事务）：租户行 + 用户 + 部门 + 角色 + 角色菜单 +
/// 用户角色绑定。全部参数绑定；表名/列名为受控常量。
async fn delete_tenants_cascade(
    state: &SystemState,
    operator: &str,
    tenant_ids: &[i64],
) -> Result<Json<ApiResponse<()>>, AppError> {
    if tenant_ids.is_empty() {
        return Err(AppError::bad_request("ids are required"));
    }
    let operator_index = tenant_ids.len() + 1;
    let placeholders = expand_in_placeholders(tenant_ids, 1);
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin tenant deletion"))?;
    for (table, column) in [
        ("system_users", "tenant_id"),
        ("system_user_role", "tenant_id"),
        ("system_role", "tenant_id"),
        ("system_dept", "tenant_id"),
        ("system_tenant", "id"),
    ] {
        let sql = sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET deleted=1, updater=${operator_index}, update_time=now()
             WHERE {column} IN ({placeholders}) AND deleted=0"
        ));
        // 占位符 $1..$n = 租户 id，$n+1 = 操作人：绑定顺序必须一致。
        let mut query = sqlx::query(sql);
        for id in tenant_ids {
            query = query.bind(*id);
        }
        query
            .bind(operator)
            .execute(&mut *tx)
            .await
            .map_err(|_| AppError::internal("failed to cascade delete tenant data"))?;
    }
    // 角色菜单按角色删：建租户授权的 role_menu 行 tenant_id 落 0（历史
    // 写入不带租户），按租户删会漏成孤儿。子查询不带 deleted 过滤——本
    // 事务里角色行已先被软删，按 id 找齐即可。
    let role_menu_sql = sqlx::AssertSqlSafe(format!(
        "UPDATE system_role_menu SET deleted=1, updater=${operator_index}, update_time=now()
         WHERE deleted=0 AND role_id IN (
             SELECT id FROM system_role WHERE tenant_id IN ({placeholders})
         )"
    ));
    let mut query = sqlx::query(role_menu_sql);
    for id in tenant_ids {
        query = query.bind(*id);
    }
    query
        .bind(operator)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to cascade delete tenant role menus"))?;
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to commit tenant deletion"))?;
    Ok(Json(ApiResponse::new(())))
}

/// 租户创建（专用）：除建租户行外，还按表单的「账号/密码」开通租户管理员——
/// 建 tenant_admin 内置角色（data_scope=1），按所选套餐授予菜单，建管理员
/// 账号并绑定角色。整体单事务，任一步失败全部回滚。
async fn generic_create_tenant(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(mut payload): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    require_resource(&user, "tenant", "create")?;
    normalize_epoch_time_fields(&mut payload);
    let admin_username = payload["username"].as_str().unwrap_or("").trim().to_string();
    let admin_password = payload["password"].as_str().unwrap_or("").to_string();
    let package_id = i64_field(&payload, "packageId", 0);
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to create tenant"))?;
    let tenant_id: i64 = sqlx::query_scalar(
        "INSERT INTO system_tenant
         (id, name, contact_name, contact_mobile, status, websites, package_id, expire_time, account_count)
         VALUES (nextval('system_tenant_seq'),$1,$2,$3,$4,$5,$6,$7::timestamp,$8)
         RETURNING id",
    )
    .bind(str_field(&payload, "name"))
    .bind(str_field(&payload, "contactName"))
    .bind(opt_str_field(&payload, "contactMobile"))
    .bind(i16_field(&payload, "status", 0))
    .bind(csv_list_field(&payload, "websites"))
    .bind(package_id)
    .bind(str_field_default(&payload, "expireTime", "2099-12-31 23:59:59"))
    .bind(i32_field(&payload, "accountCount", 100))
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| AppError::bad_request("failed to create tenant"))?;

    // 顶级部门：以租户名命名（随租户归属），管理员直接绑上去——
    // 租户管理员是普通用户，出现在本租户用户管理的部门树中。
    let root_dept_id: i64 = sqlx::query_scalar(
        "INSERT INTO system_dept
             (id, name, parent_id, sort, phone, email, status, creator, updater, tenant_id)
         VALUES (nextval('system_dept_seq'), $1, 0, 0, '', '', 0, $2, $2, $3)
         RETURNING id",
    )
    .bind(str_field(&payload, "name"))
    .bind(&user.username)
    .bind(tenant_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to create tenant root dept"))?;

    if !admin_username.is_empty() {
        // 租户管理员角色（内置，租户内全部数据权限）
        let role_id: i64 = sqlx::query_scalar(
            "INSERT INTO system_role
             (id, name, code, sort, data_scope, data_scope_dept_ids, status, type, remark, creator, updater, tenant_id)
             VALUES (nextval('system_role_seq'), '租户管理员', 'tenant_admin', 0, 1, '', 0, 1,
                     '租户开通自动生成', $1, $1, $2)
             RETURNING id",
        )
        .bind(&user.username)
        .bind(tenant_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|_| AppError::internal("failed to create tenant admin role"))?;
        // 套餐菜单授予（package_id=0 视为不授菜单，后续由超管补授）
        if package_id != 0 {
            let package_menus: Option<String> = sqlx::query_scalar(
                "SELECT menu_ids FROM system_tenant_package
                 WHERE id = $1 AND deleted = 0 AND status = 0",
            )
            .bind(package_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|_| AppError::internal("failed to read tenant package"))?;
            let menu_ids: Vec<i64> = package_menus
                .and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok())
                .map(|items| {
                    items.iter().filter_map(Value::as_i64).collect::<Vec<_>>()
                })
                .unwrap_or_default();
            for menu_id in menu_ids {
                sqlx::query(
                    "INSERT INTO system_role_menu (id, role_id, menu_id, deleted)
                     VALUES (nextval('system_role_menu_seq'), $1, $2, 0)",
                )
                .bind(role_id)
                .bind(menu_id)
                .execute(&mut *transaction)
                .await
                .map_err(|_| AppError::bad_request("failed to grant package menus"))?;
            }
        }
        // 管理员账号
        let password = if admin_password.is_empty() {
            "Admin#123456"
        } else {
            admin_password.as_str()
        };
        let password_hash = state
            .passwords
            .hash(password)
            .map_err(|error| AppError::bad_request(format!("管理员密码：{error}")))?;
        let admin_user_id: i64 = sqlx::query_scalar(
            "INSERT INTO system_users
             (id, username, password, nickname, remark, dept_id, email, mobile, sex, avatar,
              status, creator, create_time, updater, update_time, deleted, tenant_id)
             VALUES (nextval('system_users_seq'), $1, $2, $1, '', $5, '', '', 1, '',
                     0, $3, now(), $3, now(), 0, $4)
             RETURNING id",
        )
        .bind(&admin_username)
        .bind(password_hash)
        .bind(&user.username)
        .bind(tenant_id)
        .bind(root_dept_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|_| AppError::bad_request("管理员账号已存在"))?;
        sqlx::query("UPDATE system_users SET identity_uuid = $2 WHERE id = $1")
            .bind(admin_user_id)
            .bind(crate::infrastructure::identity_uuid_for(admin_user_id))
            .execute(&mut *transaction)
            .await
            .map_err(|_| AppError::internal("failed to assign admin identity"))?;
        sqlx::query(
            "INSERT INTO system_user_role
             (id, user_id, role_id, creator, create_time, updater, update_time, deleted, tenant_id)
             VALUES (nextval('system_user_role_seq'), $1, $2, $3, now(), $3, now(), 0, $4)",
        )
        .bind(admin_user_id)
        .bind(role_id)
        .bind(&user.username)
        .bind(tenant_id)
        .execute(&mut *transaction)
        .await
        .map_err(|_| AppError::internal("failed to assign admin role"))?;
    }
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to create tenant"))?;
    Ok(Json(ApiResponse::new(tenant_id.to_string())))
}

/// 租户管理员 = 该租户下持有 tenant_admin 角色的用户（租户开通时创建）。
async fn tenant_admin_id(pool: &DbPool, tenant_id: i64) -> Result<i64, AppError> {    sqlx::query_scalar::<_, i64>(
        "SELECT u.id
         FROM system_user_role ur
         JOIN system_role r
           ON r.id = ur.role_id AND r.deleted = 0 AND r.code = 'tenant_admin'
         JOIN system_users u ON u.id = ur.user_id AND u.deleted = 0
         WHERE ur.deleted = 0 AND r.tenant_id = $1
         ORDER BY u.id
         LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .map_err(|_| AppError::internal("failed to read tenant admin"))?
    .ok_or_else(|| AppError::not_found("tenant admin not found"))
}

/// 引导管理员（租户开通时生成的 tenant_admin 最早持有人）不可经用户删除
/// 接口移除——只随租户删除级联删除（delete_tenants_cascade）。
async fn is_bootstrap_tenant_admin(
    transaction: &mut DbTransaction<'_>,
    user_id: i64,
) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (
            SELECT 1 FROM system_users u
            WHERE u.id = $1 AND u.deleted = 0
              AND u.id = (
                  SELECT MIN(u2.id) FROM system_users u2
                  JOIN system_user_role ur ON ur.user_id = u2.id AND ur.deleted = 0
                  JOIN system_role r ON r.id = ur.role_id AND r.deleted = 0
                       AND r.code = 'tenant_admin' AND r.tenant_id = u2.tenant_id
                  WHERE u2.tenant_id = u.tenant_id AND u2.deleted = 0
              )
        )",
    )
    .bind(user_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|_| AppError::internal("failed to check bootstrap tenant admin"))
}

/// 查询租户管理员账号信息。
async fn tenant_admin_user(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&user, "system:tenant:query")?;
    let tenant_id = parse_i64_param(&params, "tenantId")?;
    let admin_id = tenant_admin_id(&state.pool, tenant_id).await?;
    let row = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object(
             'id', id, 'username', username, 'nickname', nickname,
             'mobile', COALESCE(mobile, ''), 'email', COALESCE(email, ''), 'status', status
         )
         FROM system_users WHERE id = $1 AND deleted = 0",
    )
    .bind(admin_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read tenant admin"))?;
    Ok(Json(ApiResponse::new(row)))
}

/// 更新租户管理员的昵称/联系方式/状态。
async fn tenant_admin_update(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:tenant:update")?;
    let tenant_id = parse_i64_value(&payload["tenantId"])?;
    let admin_id = tenant_admin_id(&state.pool, tenant_id).await?;
    sqlx::query(
        "UPDATE system_users SET nickname=$2, mobile=$3, email=$4, status=$5, updater=$6, update_time=now()
         WHERE id=$1 AND deleted=0",
    )
    .bind(admin_id)
    .bind(str_field(&payload, "nickname"))
    .bind(str_field(&payload, "mobile"))
    .bind(str_field(&payload, "email"))
    .bind(i16_field(&payload, "status", 0))
    .bind(&user.username)
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to update tenant admin"))?;
    if let Ok(identity) = identity_uuid_for_user(&state.pool, admin_id).await {
        crate::cache::invalidate_current_user(&state, identity).await;
    }
    Ok(Json(ApiResponse::new(())))
}

/// 重置租户管理员密码。
async fn tenant_admin_reset_password(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:tenant:update-password")?;
    let tenant_id = parse_i64_value(&payload["tenantId"])?;
    let admin_id = tenant_admin_id(&state.pool, tenant_id).await?;
    let password = payload["password"].as_str().unwrap_or("");
    if password.is_empty() {
        return Err(AppError::bad_request("password is required"));
    }
    let password_hash = state
        .passwords
        .hash(password)
        .map_err(|error| AppError::bad_request(error.to_string()))?;
    sqlx::query(
        "UPDATE system_users SET password=$2, updater=$3, update_time=now()
         WHERE id=$1 AND deleted=0",
    )
    .bind(admin_id)
    .bind(password_hash)
    .bind(&user.username)
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to reset tenant admin password"))?;
    if let Ok(identity) = identity_uuid_for_user(&state.pool, admin_id).await {
        crate::cache::invalidate_current_user(&state, identity).await;
    }
    Ok(Json(ApiResponse::new(())))
}

generic_page_handler!("notice", generic_page_notice);
generic_get_handler!("notice", generic_get_notice);
generic_create_handler!("notice", generic_create_notice);
generic_update_handler!("notice", generic_update_notice);
generic_delete_handler!("notice", generic_delete_notice);
generic_delete_list_handler!("notice", generic_delete_list_notice);

generic_page_handler!("oauth2_client", generic_page_oauth2_client);
generic_get_handler!("oauth2_client", generic_get_oauth2_client);
generic_create_handler!("oauth2_client", generic_create_oauth2_client);
generic_update_handler!("oauth2_client", generic_update_oauth2_client);
generic_delete_handler!("oauth2_client", generic_delete_oauth2_client);
generic_delete_list_handler!("oauth2_client", generic_delete_list_oauth2_client);

generic_page_handler!("social_client", generic_page_social_client);
generic_get_handler!("social_client", generic_get_social_client);
generic_create_handler!("social_client", generic_create_social_client);
generic_update_handler!("social_client", generic_update_social_client);
generic_delete_handler!("social_client", generic_delete_social_client);
generic_delete_list_handler!("social_client", generic_delete_list_social_client);

generic_page_handler!("notify_message", generic_page_notify_message);
generic_page_handler!("mail_log", generic_page_mail_log);
generic_page_handler!("sms_log", generic_page_sms_log);

fn require_resource(user: &CurrentUser, kind: &str, action: &str) -> Result<(), AppError> {
    let resource = match kind {
        "dict_type" | "dict_data" => "dict",
        "tenant_package" => "tenant-package",
        "oauth2_client" => "oauth2-client",
        "oauth2_access_token" => "oauth2-token",
        "social_client" => "social-client",
        "social_user" | "social_user_bind" => "social-user",
        "notify_template" => "notify-template",
        "notify_message" => "notify-message",
        "mail_account" => "mail-account",
        "mail_template" => "mail-template",
        "mail_log" => "mail-log",
        "sms_channel" => "sms-channel",
        "sms_template" => "sms-template",
        "sms_log" => "sms-log",
        other => other,
    };
    require(user, &format!("system:{resource}:{action}"))
}

fn invalidates_authorization(kind: &str) -> bool {
    matches!(kind, "menu" | "tenant_package")
}

fn current_tenant_id(user: &CurrentUser) -> Result<i64, AppError> {
    user.tenant_id
        .as_deref()
        .and_then(|id| id.parse::<i64>().ok())
        .ok_or_else(|| AppError::forbidden("tenant is required"))
}

async fn identity_uuid_for_user(pool: &DbPool, user_id: i64) -> Result<Uuid, AppError> {
    sqlx::query_scalar("SELECT identity_uuid FROM system_users WHERE id = $1 AND deleted = 0")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(|_| AppError::internal("failed to resolve user cache key"))
}

async fn generic_page(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: QueryParams,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    if is_core_kind(kind) {
        return core_page(pool, kind, tenant_id, params).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_page(pool, spec, tenant_id, params).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

async fn generic_list(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    _params: QueryParams,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    if is_core_kind(kind) {
        return core_list(pool, kind, tenant_id).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_list(pool, spec, tenant_id).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

async fn generic_get(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    if is_core_kind(kind) {
        return core_get(pool, kind, tenant_id, params).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_get(pool, spec, tenant_id, params).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

async fn generic_create(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    mut payload: Value,
) -> Result<Json<ApiResponse<String>>, AppError> {
    normalize_epoch_time_fields(&mut payload);
    if is_core_kind(kind) {
        return core_create(pool, kind, tenant_id, payload).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_create(pool, spec, tenant_id, payload).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

/// 前端 DatePicker（valueFormat 'x'）会把时间字段发成毫秒时间戳（字符串或
/// 数字），直接绑 timestamp 列会 "date/time field value out of range"。
/// 统一把 `*Time` 字段的纯数字值（10 位=秒、13 位=毫秒）转成 timestamp 文本。
fn normalize_epoch_time_fields(payload: &mut Value) {
    let Some(object) = payload.as_object_mut() else {
        return;
    };
    for (key, value) in object.iter_mut() {
        if !key.ends_with("Time") {
            continue;
        }
        let epoch = match value {
            Value::Number(number) => number.as_i64(),
            Value::String(text)
                if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                text.parse::<i64>().ok()
            }
            _ => None,
        };
        let Some(epoch) = epoch else {
            continue;
        };
        let (seconds, nanos) = if epoch >= 10_000_000_000 {
            (epoch / 1000, (epoch % 1000) * 1_000_000)
        } else {
            (epoch, 0)
        };
        if let Some(moment) = chrono::DateTime::from_timestamp(seconds, nanos as u32) {
            *value = Value::String(
                moment
                    .naive_utc()
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string(),
            );
        }
    }
}

async fn generic_update(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    mut payload: Value,
) -> Result<Json<ApiResponse<()>>, AppError> {
    normalize_epoch_time_fields(&mut payload);
    if is_core_kind(kind) {
        return core_update(pool, kind, tenant_id, payload).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_update(pool, spec, tenant_id, payload).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

async fn generic_delete(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    if is_core_kind(kind) {
        return core_delete(pool, kind, tenant_id, params).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_delete(pool, spec, tenant_id, params).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

async fn generic_delete_list(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    if is_core_kind(kind) {
        return core_delete_list(pool, kind, tenant_id, params).await;
    }
    if let Some(spec) = yudao_spec(kind) {
        return yudao_delete_list(pool, spec, tenant_id, params).await;
    }
    Err(AppError::bad_request("unsupported record kind"))
}

#[derive(Clone, Copy)]
struct YudaoSpec {
    table: &'static str,
    seq: &'static str,
    /// 表带 tenant_id：数据按当前租户隔离（切换租户即切换数据）。
    tenant_scoped: bool,
}

fn yudao_spec(kind: &str) -> Option<YudaoSpec> {
    let table = match kind {
        "notice" => "system_notice",
        "oauth2_client" => "system_oauth2_client",
        "social_client" => "system_social_client",
        "notify_template" => "system_notify_template",
        "notify_message" => "system_notify_message",
        "mail_account" => "system_mail_account",
        "mail_template" => "system_mail_template",
        "mail_log" => "system_mail_log",
        "sms_channel" => "system_sms_channel",
        "sms_template" => "system_sms_template",
        "sms_log" => "system_sms_log",
        _ => return None,
    };
    Some(YudaoSpec {
        table,
        tenant_scoped: matches!(table, "system_notice" | "system_social_client"),
        seq: match table {
            "system_notice" => "system_notice_seq",
            "system_oauth2_client" => "system_oauth2_client_seq",
            "system_social_client" => "system_social_client_seq",
            "system_notify_template" => "system_notify_template_seq",
            "system_notify_message" => "system_notify_message_seq",
            "system_mail_account" => "system_mail_account_seq",
            "system_mail_template" => "system_mail_template_seq",
            "system_mail_log" => "system_mail_log_seq",
            "system_sms_channel" => "system_sms_channel_seq",
            "system_sms_template" => "system_sms_template_seq",
            "system_sms_log" => "system_sms_log_seq",
            _ => unreachable!(),
        },
    })
}

async fn yudao_page(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
    params: QueryParams,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    let page_no = params.page_no.unwrap_or(1).max(1);
    let page_size = params.page_size.unwrap_or(10).clamp(1, 200);
    let offset = (page_no - 1) * page_size;
    let tenant_pred = if spec.tenant_scoped {
        " AND tenant_id = $1"
    } else {
        ""
    };
    let total_sql = format!(
        "SELECT count(*) FROM {} WHERE deleted = 0{tenant_pred}",
        spec.table
    );
    let mut total_query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(total_sql));
    if spec.tenant_scoped {
        total_query = total_query.bind(tenant_id);
    }
    let total = total_query
        .fetch_one(pool)
        .await
        .map_err(|_| AppError::internal("failed to count records"))?;
    let (limit_index, offset_index) = if spec.tenant_scoped {
        (2, 3)
    } else {
        (1, 2)
    };
    let list_sql = format!(
        "SELECT to_jsonb(t) FROM {} t WHERE deleted = 0{tenant_pred} ORDER BY id DESC LIMIT ${limit_index} OFFSET ${offset_index}",
        spec.table
    );
    let mut list_query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(list_sql));
    if spec.tenant_scoped {
        list_query = list_query.bind(tenant_id);
    }
    let rows = list_query
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to list records"))?;
    Ok(Json(ApiResponse::new(Page {
        list: rows.into_iter().map(yudao_value).collect(),
        total,
    })))
}

async fn yudao_list(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let tenant_pred = if spec.tenant_scoped {
        " AND tenant_id = $1"
    } else {
        ""
    };
    let sql = format!(
        "SELECT to_jsonb(t) FROM {} t WHERE deleted = 0{tenant_pred} ORDER BY id DESC",
        spec.table
    );
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql));
    if spec.tenant_scoped {
        query = query.bind(tenant_id);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to list records"))?;
    Ok(Json(ApiResponse::new(
        rows.into_iter().map(yudao_value).collect(),
    )))
}

async fn yudao_get(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let id = parse_i64_param(&params, "id")?;
    let tenant_pred = if spec.tenant_scoped {
        " AND tenant_id = $2"
    } else {
        ""
    };
    let sql = format!(
        "SELECT to_jsonb(t) FROM {} t WHERE id = $1 AND deleted = 0{tenant_pred}",
        spec.table
    );
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql)).bind(id);
    if spec.tenant_scoped {
        query = query.bind(tenant_id);
    }
    let row = query
        .fetch_optional(pool)
        .await
        .map_err(|_| AppError::internal("failed to get record"))?
        .ok_or_else(|| AppError::not_found("record not found"))?;
    Ok(Json(ApiResponse::new(yudao_value(row))))
}

async fn yudao_create(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
    payload: Value,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let db_payload = seal_sensitive_payload(spec.table, camel_payload_to_snake(payload), false);
    let columns = writable_columns(pool, spec.table, &db_payload, false).await?;
    if columns.is_empty() {
        return Err(AppError::bad_request("no writable fields"));
    }
    let column_sql = columns.join(", ");
    let record_sql = columns
        .iter()
        .map(|column| format!("r.{column}"))
        .collect::<Vec<_>>()
        .join(", ");
    let (tenant_column, tenant_select) = if spec.tenant_scoped {
        (", tenant_id", ", $2")
    } else {
        ("", "")
    };
    let sql = format!(
        "INSERT INTO {} (id, {}{tenant_column}) SELECT nextval('{}'), {}{tenant_select} FROM jsonb_populate_record(NULL::{}, $1) AS r RETURNING id",
        spec.table, column_sql, spec.seq, record_sql, spec.table
    );
    let mut query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql)).bind(db_payload);
    if spec.tenant_scoped {
        query = query.bind(tenant_id);
    }
    let id = query
        .fetch_one(pool)
        .await
        .map_err(|_| AppError::internal("failed to create record"))?;
    Ok(Json(ApiResponse::new(id.to_string())))
}

async fn yudao_update(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
    payload: Value,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let id = parse_i64_value(&payload["id"])?;
    let db_payload = seal_sensitive_payload(spec.table, camel_payload_to_snake(payload), true);
    let columns = writable_columns(pool, spec.table, &db_payload, true).await?;
    if columns.is_empty() {
        return Ok(Json(ApiResponse::new(())));
    }
    let set_sql = columns
        .iter()
        .map(|column| format!("{column}=r.{column}"))
        .collect::<Vec<_>>()
        .join(", ");
    let tenant_pred = if spec.tenant_scoped {
        " AND t.tenant_id = $3"
    } else {
        ""
    };
    let sql = format!(
        "UPDATE {} t SET {}, update_time = now() FROM jsonb_populate_record(NULL::{}, $2) AS r WHERE t.id = $1 AND t.deleted = 0{tenant_pred}",
        spec.table, set_sql, spec.table
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(id).bind(db_payload);
    if spec.tenant_scoped {
        query = query.bind(tenant_id);
    }
    let result = query
        .execute(pool)
        .await
        .map_err(|_| AppError::internal("failed to update record"))?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("record not found"));
    }
    Ok(Json(ApiResponse::new(())))
}

async fn yudao_delete(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let id = parse_i64_param(&params, "id")?;
    let tenant_pred = if spec.tenant_scoped {
        " AND tenant_id = $2"
    } else {
        ""
    };
    let sql = format!(
        "UPDATE {} SET deleted = 1, update_time = now() WHERE id = $1{tenant_pred}",
        spec.table
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(id);
    if spec.tenant_scoped {
        query = query.bind(tenant_id);
    }
    query
        .execute(pool)
        .await
        .map_err(|_| AppError::internal("failed to delete record"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn yudao_delete_list(
    pool: &DbPool,
    spec: YudaoSpec,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    for id in split_i64_ids(&params) {
        let tenant_pred = if spec.tenant_scoped {
            " AND tenant_id = $2"
        } else {
            ""
        };
        let sql = format!(
            "UPDATE {} SET deleted = 1, update_time = now() WHERE id = $1{tenant_pred}",
            spec.table
        );
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(id);
        if spec.tenant_scoped {
            query = query.bind(tenant_id);
        }
        query
            .execute(pool)
            .await
            .map_err(|_| AppError::internal("failed to delete record"))?;
    }
    Ok(Json(ApiResponse::new(())))
}

async fn writable_columns(
    pool: &DbPool,
    table: &str,
    payload: &Value,
    include_id: bool,
) -> Result<Vec<String>, AppError> {
    let Some(object) = payload.as_object() else {
        return Ok(vec![]);
    };
    let columns = sqlx::query_scalar::<_, String>(
        "SELECT column_name FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to inspect table"))?;
    Ok(object
        .keys()
        .filter(|key| {
            (include_id || key.as_str() != "id")
                && !matches!(
                    key.as_str(),
                    "creator" | "create_time" | "updater" | "update_time" | "deleted"
                )
                && columns.iter().any(|column| column == *key)
        })
        .cloned()
        .collect())
}

fn yudao_value(value: Value) -> Value {
    let Value::Object(object) = value else {
        return value;
    };
    let mut mapped = serde_json::Map::new();
    for (key, value) in object {
        if key == "deleted" {
            continue;
        }
        let value = if is_sensitive_column(&key) {
            mask_secret_value(value)
        } else {
            parse_jsonish_value(value)
        };
        mapped.insert(snake_to_camel(&key), value);
    }
    Value::Object(mapped)
}

fn camel_payload_to_snake(value: Value) -> Value {
    let Value::Object(object) = value else {
        return json!({});
    };
    let mut mapped = serde_json::Map::new();
    for (key, value) in object {
        if matches!(key.as_str(), "createTime" | "updateTime") {
            continue;
        }
        mapped.insert(camel_to_snake(&key), value);
    }
    Value::Object(mapped)
}

fn seal_sensitive_payload(table: &str, value: Value, skip_masked: bool) -> Value {
    let Value::Object(mut object) = value else {
        return json!({});
    };
    let fields: &[&str] = match table {
        "system_mail_account" => &["password"],
        "system_sms_channel" => &["api_key", "api_secret"],
        "system_oauth2_client" => &["secret"],
        "system_social_client" => &["client_secret"],
        _ => &[],
    };
    for field in fields {
        let Some(current) = object.get(*field).and_then(Value::as_str) else {
            continue;
        };
        if current.is_empty() || (skip_masked && current == "******") {
            object.remove(*field);
            continue;
        }
        object.insert((*field).to_owned(), Value::String(seal_secret(current)));
    }
    Value::Object(object)
}

fn is_sensitive_column(column: &str) -> bool {
    matches!(
        column,
        "password" | "secret" | "client_secret" | "api_key" | "api_secret"
    )
}

fn mask_secret_value(value: Value) -> Value {
    match value {
        Value::Null => Value::String(String::new()),
        Value::String(value) if value.is_empty() => Value::String(String::new()),
        _ => Value::String("******".to_owned()),
    }
}

fn seal_secret(value: &str) -> String {
    // 统一密码服务入口（信创方案 §4.4.2）：主密钥文件存在时写 v3 认证
    // 密文，否则保持 v2；已密封值与空值不重复加密。
    match rustset_framework_gm::secrets::SealingSecrets::from_env() {
        Ok(provider) => provider.seal(value),
        Err(_) => value.to_owned(),
    }
}

fn snake_to_camel(value: &str) -> String {
    let mut output = String::new();
    let mut uppercase = false;
    for character in value.chars() {
        if character == '_' {
            uppercase = true;
        } else if uppercase {
            output.push(character.to_ascii_uppercase());
            uppercase = false;
        } else {
            output.push(character);
        }
    }
    output
}

fn camel_to_snake(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        if character.is_ascii_uppercase() {
            output.push('_');
            output.push(character.to_ascii_lowercase());
        } else {
            output.push(character);
        }
    }
    output
}

fn parse_jsonish_value(value: Value) -> Value {
    let Value::String(text) = &value else {
        return value;
    };
    if !(text.starts_with('{') || text.starts_with('[')) {
        return value;
    }
    serde_json::from_str(text).unwrap_or(value)
}

fn is_core_kind(kind: &str) -> bool {
    matches!(
        kind,
        "menu" | "dept" | "post" | "dict_type" | "dict_data" | "tenant" | "tenant_package"
    )
}

/// 租户隔离的 core 资源（表带 tenant_id，数据按当前租户过滤/落库）；
/// menu/dict/tenant/tenant_package 为平台级共享数据，不隔离。
fn core_tenant_scoped(kind: &str) -> bool {
    matches!(kind, "dept" | "post")
}

/// core_page 过滤谓词的绑定值：文本走 UPPER LIKE（含 % 包裹），数值走等值。
#[derive(Debug, PartialEq)]
enum CorePageFilter {
    Text(String),
    Int(i16),
}

/// core_page 的按 kind 白名单过滤谓词，返回 (SQL 片段, 顺序绑定值)。
/// 占位符编号从 `base` 起（租户隔离资源 tenant_id 占 $1，过滤从 $2 起）。
/// 文本列统一 UPPER(col) LIKE UPPER($n)（信创便携子集，禁 ILIKE），
/// 全部参数绑定；仅 dict 两列表接入（其余 kind 维持原不过滤行为）。
fn core_page_filters(
    kind: &str,
    params: &QueryParams,
    base: usize,
) -> (String, Vec<CorePageFilter>) {
    fn push_like(
        sql: &mut String,
        binds: &mut Vec<CorePageFilter>,
        column: &str,
        raw: Option<&str>,
        base: usize,
    ) {
        let value = raw.unwrap_or("").trim();
        if value.is_empty() {
            return;
        }
        let index = base + binds.len();
        binds.push(CorePageFilter::Text(format!("%{value}%")));
        sql.push_str(&format!(" AND UPPER({column}) LIKE UPPER(${index})"));
    }
    fn push_eq_int(
        sql: &mut String,
        binds: &mut Vec<CorePageFilter>,
        column: &str,
        raw: Option<i16>,
        base: usize,
    ) {
        if let Some(value) = raw {
            let index = base + binds.len();
            binds.push(CorePageFilter::Int(value));
            sql.push_str(&format!(" AND {column} = ${index}"));
        }
    }
    let mut sql = String::new();
    let mut binds = Vec::new();
    match kind {
        "dict_type" => {
            push_like(&mut sql, &mut binds, "name", params.name.as_deref(), base);
            push_like(&mut sql, &mut binds, "type", params.r#type.as_deref(), base);
            push_eq_int(&mut sql, &mut binds, "status", params.status, base);
        }
        "dict_data" => {
            push_like(&mut sql, &mut binds, "label", params.label.as_deref(), base);
            let dict_type = params.dict_type.as_deref().unwrap_or("").trim();
            if !dict_type.is_empty() {
                let index = base + binds.len();
                binds.push(CorePageFilter::Text(dict_type.to_string()));
                sql.push_str(&format!(" AND dict_type = ${index}"));
            }
            push_eq_int(&mut sql, &mut binds, "status", params.status, base);
        }
        _ => {}
    }
    (sql, binds)
}

async fn core_page(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: QueryParams,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    let page_no = params.page_no.unwrap_or(1).max(1);
    let page_size = params.page_size.unwrap_or(10).clamp(1, 200);
    let offset = (page_no - 1) * page_size;
    let scoped = core_tenant_scoped(kind);
    let filter_base = if scoped { 2 } else { 1 };
    let (filter_pred, filter_binds) = core_page_filters(kind, &params, filter_base);
    let count_sql = format!(
        "{}{}{}",
        core_count_sql(kind)?,
        if scoped { " AND tenant_id = $1" } else { "" },
        filter_pred
    );
    let mut total_query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count_sql));
    if scoped {
        total_query = total_query.bind(tenant_id);
    }
    for bind in &filter_binds {
        total_query = match bind {
            CorePageFilter::Text(value) => total_query.bind(value.clone()),
            CorePageFilter::Int(value) => total_query.bind(*value),
        };
    }
    let total = total_query
        .fetch_one(pool)
        .await
        .map_err(|_| AppError::internal("failed to count records"))?;
    let select_sql = core_select_sql(kind, true, &filter_pred, filter_binds.len())?;
    let mut list_query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(select_sql));
    if scoped {
        list_query = list_query.bind(tenant_id);
    }
    for bind in &filter_binds {
        list_query = match bind {
            CorePageFilter::Text(value) => list_query.bind(value.clone()),
            CorePageFilter::Int(value) => list_query.bind(*value),
        };
    }
    let rows = list_query
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to list records"))?;
    Ok(Json(ApiResponse::new(Page { list: rows, total })))
}

async fn core_list(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    let scoped = core_tenant_scoped(kind);
    let select_sql = core_select_sql(kind, false, "", 0)?;
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(select_sql));
    if scoped {
        query = query.bind(tenant_id);
    }
    let rows = query
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to list records"))?;
    Ok(Json(ApiResponse::new(rows)))
}

async fn core_get(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let id = parse_i64_param(&params, "id")?;
    let scoped = core_tenant_scoped(kind);
    let sql = format!(
        "{}{}",
        core_get_sql(kind)?,
        if scoped { " AND tenant_id = $2" } else { "" }
    );
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql)).bind(id);
    if scoped {
        query = query.bind(tenant_id);
    }
    let row = query
        .fetch_optional(pool)
        .await
        .map_err(|_| AppError::internal("failed to get record"))?
        .ok_or_else(|| AppError::not_found("record not found"))?;
    Ok(Json(ApiResponse::new(row)))
}

async fn core_create(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    payload: Value,
) -> Result<Json<ApiResponse<String>>, AppError> {
    let id = match kind {
        "menu" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_menu (id, name, permission, type, sort, parent_id, path, icon, component, component_name, active_menu_id, status, visible, keep_alive, always_show)
             VALUES (nextval('system_menu_seq'),$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id",
        )
        .bind(str_field(&payload, "name"))
        .bind(str_field_default(&payload, "permission", ""))
        .bind(i16_field(&payload, "type", 2))
        .bind(i32_field(&payload, "sort", 0))
        .bind(i64_field(&payload, "parentId", 0))
        .bind(str_field_default(&payload, "path", ""))
        .bind(str_field_default(&payload, "icon", "#"))
        .bind(opt_str_field(&payload, "component"))
        .bind(opt_str_field(&payload, "componentName"))
        .bind(opt_i64_field(&payload, "activeMenuId"))
        .bind(i16_field(&payload, "status", 0))
        .bind(bool_field(&payload, "visible", true))
        .bind(bool_field(&payload, "keepAlive", true))
        .bind(bool_field(&payload, "alwaysShow", true))
        .fetch_one(pool)
        .await,
        "dept" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_dept (id, name, parent_id, sort, phone, email, status, tenant_id)
             VALUES (nextval('system_dept_seq'),$1,$2,$3,$4,$5,$6,$7) RETURNING id",
        )
        .bind(str_field(&payload, "name"))
        .bind(i64_field(&payload, "parentId", 0))
        .bind(i32_field(&payload, "sort", 0))
        .bind(opt_str_field(&payload, "phone"))
        .bind(opt_str_field(&payload, "email"))
        .bind(i16_field(&payload, "status", 0))
        .bind(tenant_id)
        .fetch_one(pool)
        .await,
        "post" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_post (id, code, name, sort, status, remark, tenant_id)
             VALUES (nextval('system_post_seq'),$1,$2,$3,$4,$5,$6) RETURNING id",
        )
        .bind(str_field(&payload, "code"))
        .bind(str_field(&payload, "name"))
        .bind(i32_field(&payload, "sort", 0))
        .bind(i16_field(&payload, "status", 0))
        .bind(opt_str_field(&payload, "remark"))
        .bind(tenant_id)
        .fetch_one(pool)
        .await,
        "dict_type" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_dict_type (id, name, type, status, remark)
             VALUES (nextval('system_dict_type_seq'),$1,$2,$3,$4) RETURNING id",
        )
        .bind(str_field(&payload, "name"))
        .bind(str_field(&payload, "type"))
        .bind(i16_field(&payload, "status", 0))
        .bind(opt_str_field(&payload, "remark"))
        .fetch_one(pool)
        .await,
        "dict_data" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_dict_data (id, sort, label, value, dict_type, status, color_type, css_class, remark)
             VALUES (nextval('system_dict_data_seq'),$1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
        )
        .bind(i32_field(&payload, "sort", 0))
        .bind(str_field(&payload, "label"))
        .bind(str_field(&payload, "value"))
        .bind(str_field(&payload, "dictType"))
        .bind(i16_field(&payload, "status", 0))
        .bind(str_field_default(&payload, "colorType", ""))
        .bind(str_field_default(&payload, "cssClass", ""))
        .bind(opt_str_field(&payload, "remark"))
        .fetch_one(pool)
        .await,
        "tenant_package" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_tenant_package (id, name, status, remark, menu_ids)
             VALUES (nextval('system_tenant_package_seq'),$1,$2,$3,$4) RETURNING id",
        )
        .bind(str_field(&payload, "name"))
        .bind(i16_field(&payload, "status", 0))
        .bind(str_field_default(&payload, "remark", ""))
        .bind(payload.get("menuIds").cloned().unwrap_or_else(|| json!([])).to_string())
        .fetch_one(pool)
        .await,
        "tenant" => sqlx::query_scalar::<_, i64>(
            "INSERT INTO system_tenant (id, name, contact_name, contact_mobile, status, websites, package_id, expire_time, account_count)
             VALUES (nextval('system_tenant_seq'),$1,$2,$3,$4,$5,$6,$7::timestamp,$8) RETURNING id",
        )
        .bind(str_field(&payload, "name"))
        .bind(str_field(&payload, "contactName"))
        .bind(opt_str_field(&payload, "contactMobile"))
        .bind(i16_field(&payload, "status", 0))
        .bind(csv_list_field(&payload, "websites"))
        .bind(i64_field(&payload, "packageId", 0))
        .bind(str_field_default(&payload, "expireTime", "2099-12-31 23:59:59"))
        .bind(i32_field(&payload, "accountCount", 100))
        .fetch_one(pool)
        .await,
        _ => return Err(AppError::bad_request("unsupported record kind")),
    }
    .map_err(|_| AppError::internal("failed to create record"))?;
    Ok(Json(ApiResponse::new(id.to_string())))
}

async fn core_update(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    payload: Value,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let id = parse_i64_value(&payload["id"])?;
    let result = match kind {
        "menu" => sqlx::query(
            "UPDATE system_menu SET name=$2, permission=$3, type=$4, sort=$5, parent_id=$6, path=$7, icon=$8, component=$9, component_name=$10, active_menu_id=$11, status=$12, visible=$13, keep_alive=$14, always_show=$15, update_time=now() WHERE id=$1 AND deleted=0",
        )
        .bind(id)
        .bind(str_field(&payload, "name"))
        .bind(str_field_default(&payload, "permission", ""))
        .bind(i16_field(&payload, "type", 2))
        .bind(i32_field(&payload, "sort", 0))
        .bind(i64_field(&payload, "parentId", 0))
        .bind(str_field_default(&payload, "path", ""))
        .bind(str_field_default(&payload, "icon", "#"))
        .bind(opt_str_field(&payload, "component"))
        .bind(opt_str_field(&payload, "componentName"))
        .bind(opt_i64_field(&payload, "activeMenuId"))
        .bind(i16_field(&payload, "status", 0))
        .bind(bool_field(&payload, "visible", true))
        .bind(bool_field(&payload, "keepAlive", true))
        .bind(bool_field(&payload, "alwaysShow", true))
        .execute(pool)
        .await,
        "dept" => sqlx::query("UPDATE system_dept SET name=$2, parent_id=$3, sort=$4, phone=$5, email=$6, status=$7, update_time=now() WHERE id=$1 AND deleted=0 AND tenant_id=$8")
            .bind(id).bind(str_field(&payload, "name")).bind(i64_field(&payload, "parentId", 0)).bind(i32_field(&payload, "sort", 0)).bind(opt_str_field(&payload, "phone")).bind(opt_str_field(&payload, "email")).bind(i16_field(&payload, "status", 0)).bind(tenant_id).execute(pool).await,
        "post" => sqlx::query("UPDATE system_post SET code=$2, name=$3, sort=$4, status=$5, remark=$6, update_time=now() WHERE id=$1 AND deleted=0 AND tenant_id=$7")
            .bind(id).bind(str_field(&payload, "code")).bind(str_field(&payload, "name")).bind(i32_field(&payload, "sort", 0)).bind(i16_field(&payload, "status", 0)).bind(opt_str_field(&payload, "remark")).bind(tenant_id).execute(pool).await,
        "dict_type" => sqlx::query("UPDATE system_dict_type SET name=$2, type=$3, status=$4, remark=$5, update_time=now() WHERE id=$1 AND deleted=0")
            .bind(id).bind(str_field(&payload, "name")).bind(str_field(&payload, "type")).bind(i16_field(&payload, "status", 0)).bind(opt_str_field(&payload, "remark")).execute(pool).await,
        "dict_data" => sqlx::query("UPDATE system_dict_data SET sort=$2, label=$3, value=$4, dict_type=$5, status=$6, color_type=$7, css_class=$8, remark=$9, update_time=now() WHERE id=$1 AND deleted=0")
            .bind(id).bind(i32_field(&payload, "sort", 0)).bind(str_field(&payload, "label")).bind(str_field(&payload, "value")).bind(str_field(&payload, "dictType")).bind(i16_field(&payload, "status", 0)).bind(str_field_default(&payload, "colorType", "")).bind(str_field_default(&payload, "cssClass", "")).bind(opt_str_field(&payload, "remark")).execute(pool).await,
        "tenant_package" => sqlx::query("UPDATE system_tenant_package SET name=$2, status=$3, remark=$4, menu_ids=$5, update_time=now() WHERE id=$1 AND deleted=0")
            .bind(id).bind(str_field(&payload, "name")).bind(i16_field(&payload, "status", 0)).bind(str_field_default(&payload, "remark", "")).bind(payload.get("menuIds").cloned().unwrap_or_else(|| json!([])).to_string()).execute(pool).await,
        "tenant" => sqlx::query("UPDATE system_tenant SET name=$2, contact_name=$3, contact_mobile=$4, status=$5, websites=$6, package_id=$7, expire_time=$8::timestamp, account_count=$9, update_time=now() WHERE id=$1 AND deleted=0")
            .bind(id).bind(str_field(&payload, "name")).bind(str_field(&payload, "contactName")).bind(opt_str_field(&payload, "contactMobile")).bind(i16_field(&payload, "status", 0)).bind(csv_list_field(&payload, "websites")).bind(i64_field(&payload, "packageId", 0)).bind(str_field_default(&payload, "expireTime", "2099-12-31 23:59:59")).bind(i32_field(&payload, "accountCount", 100)).execute(pool).await,
        _ => return Err(AppError::bad_request("unsupported record kind")),
    }
    .map_err(|_| AppError::internal("failed to update record"))?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("record not found"));
    }
    Ok(Json(ApiResponse::new(())))
}

async fn core_delete(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let id = parse_i64_param(&params, "id")?;
    let scoped = core_tenant_scoped(kind);
    let sql = format!(
        "{}{}",
        core_delete_sql(kind)?,
        if scoped { " AND tenant_id = $2" } else { "" }
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(id);
    if scoped {
        query = query.bind(tenant_id);
    }
    query
        .execute(pool)
        .await
        .map_err(|_| AppError::internal("failed to delete record"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn core_delete_list(
    pool: &DbPool,
    kind: &str,
    tenant_id: i64,
    params: HashMap<String, String>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let scoped = core_tenant_scoped(kind);
    let sql = format!(
        "{}{}",
        core_delete_sql(kind)?,
        if scoped { " AND tenant_id = $2" } else { "" }
    );
    for id in split_i64_ids(&params) {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.clone())).bind(id);
        if scoped {
            query = query.bind(tenant_id);
        }
        query
            .execute(pool)
            .await
            .map_err(|_| AppError::internal("failed to delete record"))?;
    }
    Ok(Json(ApiResponse::new(())))
}

fn core_count_sql(kind: &str) -> Result<&'static str, AppError> {
    Ok(match kind {
        "menu" => "SELECT count(*) FROM system_menu WHERE deleted = 0",
        "dept" => "SELECT count(*) FROM system_dept WHERE deleted = 0",
        "post" => "SELECT count(*) FROM system_post WHERE deleted = 0",
        "dict_type" => "SELECT count(*) FROM system_dict_type WHERE deleted = 0",
        "dict_data" => "SELECT count(*) FROM system_dict_data WHERE deleted = 0",
        "tenant" => "SELECT count(*) FROM system_tenant WHERE deleted = 0",
        "tenant_package" => "SELECT count(*) FROM system_tenant_package WHERE deleted = 0",
        _ => return Err(AppError::bad_request("unsupported record kind")),
    })
}

fn core_select_sql(
    kind: &str,
    paged: bool,
    filter_pred: &str,
    filter_count: usize,
) -> Result<String, AppError> {
    // 租户隔离资源：tenant 谓词占首个占位符，过滤谓词顺延，LIMIT/OFFSET 再顺延。
    let scoped = core_tenant_scoped(kind);
    let limit_index = if scoped { 2 } else { 1 } + filter_count;
    let suffix = match (scoped, paged) {
        (true, true) => format!(" LIMIT ${limit_index} OFFSET ${}", limit_index + 1),
        (true, false) => String::new(),
        (false, true) => format!(" LIMIT ${limit_index} OFFSET ${}", limit_index + 1),
        (false, false) => String::new(),
    };
    let tenant_pred = if scoped { " AND tenant_id = $1" } else { "" };
    let sql = match kind {
        "menu" => format!(
            "SELECT jsonb_build_object('id', menu.id, 'name', menu.name, 'permission', menu.permission, 'type', menu.type, 'sort', menu.sort, 'parentId', menu.parent_id, 'path', menu.path, 'icon', menu.icon, 'component', menu.component, 'componentName', menu.component_name, 'activeMenuId', menu.active_menu_id, 'activeMenuName', active.name, 'status', menu.status, 'visible', menu.visible, 'keepAlive', menu.keep_alive, 'alwaysShow', menu.always_show, 'createTime', menu.create_time) FROM system_menu menu LEFT JOIN system_menu active ON active.id=menu.active_menu_id AND active.deleted=0 WHERE menu.deleted=0 ORDER BY menu.sort, menu.id{suffix}"
        ),
        "dept" => format!(
            "SELECT jsonb_build_object('id', id, 'name', name, 'parentId', parent_id, 'sort', sort, 'leaderUserId', leader_user_id, 'phone', phone, 'email', email, 'status', status, 'createTime', create_time) FROM system_dept WHERE deleted=0{tenant_pred}{filter_pred} ORDER BY sort, id{suffix}"
        ),
        "post" => format!(
            "SELECT jsonb_build_object('id', id, 'code', code, 'name', name, 'sort', sort, 'status', status, 'remark', remark, 'createTime', create_time) FROM system_post WHERE deleted=0{tenant_pred}{filter_pred} ORDER BY sort, id{suffix}"
        ),
        "dict_type" => format!(
            "SELECT jsonb_build_object('id', id, 'name', name, 'type', type, 'status', status, 'remark', remark, 'createTime', create_time) FROM system_dict_type WHERE deleted=0{filter_pred} ORDER BY id DESC{suffix}"
        ),
        "dict_data" => format!(
            "SELECT jsonb_build_object('id', id, 'sort', sort, 'label', label, 'value', value, 'dictType', dict_type, 'status', status, 'colorType', color_type, 'cssClass', css_class, 'remark', remark, 'createTime', create_time) FROM system_dict_data WHERE deleted=0{filter_pred} ORDER BY sort, id{suffix}"
        ),
        "tenant" => format!(
            "SELECT jsonb_build_object('id', id, 'name', name, 'contactUserId', contact_user_id, 'contactName', contact_name, 'contactMobile', contact_mobile, 'status', status, 'websites', string_to_array(websites, ','), 'packageId', package_id, 'expireTime', expire_time, 'accountCount', account_count, 'createTime', create_time) FROM system_tenant WHERE deleted=0{filter_pred} ORDER BY id{suffix}"
        ),
        "tenant_package" => format!(
            "SELECT jsonb_build_object('id', id, 'name', name, 'status', status, 'remark', remark, 'menuIds', menu_ids::jsonb, 'createTime', create_time) FROM system_tenant_package WHERE deleted=0{filter_pred} ORDER BY id{suffix}"
        ),
        _ => return Err(AppError::bad_request("unsupported record kind")),
    };
    Ok(sql)
}

fn core_get_sql(kind: &str) -> Result<&'static str, AppError> {
    Ok(match kind {
        "menu" => {
            "SELECT jsonb_build_object('id', menu.id, 'name', menu.name, 'permission', menu.permission, 'type', menu.type, 'sort', menu.sort, 'parentId', menu.parent_id, 'path', menu.path, 'icon', menu.icon, 'component', menu.component, 'componentName', menu.component_name, 'activeMenuId', menu.active_menu_id, 'activeMenuName', active.name, 'status', menu.status, 'visible', menu.visible, 'keepAlive', menu.keep_alive, 'alwaysShow', menu.always_show, 'createTime', menu.create_time) FROM system_menu menu LEFT JOIN system_menu active ON active.id=menu.active_menu_id AND active.deleted=0 WHERE menu.id=$1 AND menu.deleted=0"
        }
        "dept" => {
            "SELECT jsonb_build_object('id', id, 'name', name, 'parentId', parent_id, 'sort', sort, 'leaderUserId', leader_user_id, 'phone', phone, 'email', email, 'status', status, 'createTime', create_time) FROM system_dept WHERE id=$1 AND deleted=0"
        }
        "post" => {
            "SELECT jsonb_build_object('id', id, 'code', code, 'name', name, 'sort', sort, 'status', status, 'remark', remark, 'createTime', create_time) FROM system_post WHERE id=$1 AND deleted=0"
        }
        "dict_type" => {
            "SELECT jsonb_build_object('id', id, 'name', name, 'type', type, 'status', status, 'remark', remark, 'createTime', create_time) FROM system_dict_type WHERE id=$1 AND deleted=0"
        }
        "dict_data" => {
            "SELECT jsonb_build_object('id', id, 'sort', sort, 'label', label, 'value', value, 'dictType', dict_type, 'status', status, 'colorType', color_type, 'cssClass', css_class, 'remark', remark, 'createTime', create_time) FROM system_dict_data WHERE id=$1 AND deleted=0"
        }
        "tenant" => {
            "SELECT jsonb_build_object('id', id, 'name', name, 'contactUserId', contact_user_id, 'contactName', contact_name, 'contactMobile', contact_mobile, 'status', status, 'websites', string_to_array(websites, ','), 'packageId', package_id, 'expireTime', expire_time, 'accountCount', account_count, 'createTime', create_time) FROM system_tenant WHERE id=$1 AND deleted=0"
        }
        "tenant_package" => {
            "SELECT jsonb_build_object('id', id, 'name', name, 'status', status, 'remark', remark, 'menuIds', menu_ids::jsonb, 'createTime', create_time) FROM system_tenant_package WHERE id=$1 AND deleted=0"
        }
        _ => return Err(AppError::bad_request("unsupported record kind")),
    })
}

fn core_delete_sql(kind: &str) -> Result<&'static str, AppError> {
    Ok(match kind {
        "menu" => "UPDATE system_menu SET deleted=1, update_time=now() WHERE id=$1",
        "dept" => "UPDATE system_dept SET deleted=1, update_time=now() WHERE id=$1",
        "post" => "UPDATE system_post SET deleted=1, update_time=now() WHERE id=$1",
        "dict_type" => "UPDATE system_dict_type SET deleted=1, update_time=now() WHERE id=$1",
        "dict_data" => "UPDATE system_dict_data SET deleted=1, update_time=now() WHERE id=$1",
        "tenant" => "UPDATE system_tenant SET deleted=1, update_time=now() WHERE id=$1",
        "tenant_package" => {
            "UPDATE system_tenant_package SET deleted=1, update_time=now() WHERE id=$1"
        }
        _ => return Err(AppError::bad_request("unsupported record kind")),
    })
}

async fn ok_bool() -> Json<ApiResponse<bool>> {
    Json(ApiResponse::new(true))
}

async fn oauth2_authorize_get(user: CurrentUser) -> Json<ApiResponse<Value>> {
    Json(ApiResponse::new(json!({
        "client": null,
        "scopes": [],
        "user": {
            "id": user.user_id,
            "username": user.username
        }
    })))
}

async fn oauth2_authorize_post() -> Json<ApiResponse<String>> {
    Json(ApiResponse::new(String::new()))
}

async fn area_tree() -> Json<ApiResponse<Vec<Value>>> {
    Json(ApiResponse::new(vec![json!({
        "id": "0",
        "name": "中国",
        "code": "CN",
        "parentId": null,
        "sort": 0,
        "status": 0,
        "children": []
    })]))
}

async fn area_by_ip() -> Json<ApiResponse<String>> {
    Json(ApiResponse::new("未知".into()))
}

async fn oauth2_token_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:oauth2-token:page")?;
    yudao_page(
        &state.pool,
        YudaoSpec {
            table: "system_oauth2_access_token",
            seq: "system_oauth2_access_token_seq",
            tenant_scoped: false,
        },
        current_tenant_id(&user)?,
        params,
    )
    .await
}

async fn oauth2_token_delete(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:oauth2-token:delete")?;
    yudao_delete(
        &state.pool,
        YudaoSpec {
            table: "system_oauth2_access_token",
            seq: "system_oauth2_access_token_seq",
            tenant_scoped: false,
        },
        current_tenant_id(&user)?,
        params,
    )
    .await
}

async fn social_user_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:social-user:query")?;
    yudao_page(
        &state.pool,
        YudaoSpec {
            table: "system_social_user",
            seq: "system_social_user_seq",
            tenant_scoped: true,
        },
        current_tenant_id(&user)?,
        params,
    )
    .await
}

async fn social_user_get(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&user, "system:social-user:query")?;
    yudao_get(
        &state.pool,
        YudaoSpec {
            table: "system_social_user",
            seq: "system_social_user_seq",
            tenant_scoped: true,
        },
        current_tenant_id(&user)?,
        params,
    )
    .await
}

async fn social_user_list(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&user, "system:social-user:query")?;
    yudao_list(
        &state.pool,
        YudaoSpec {
            table: "system_social_user",
            seq: "system_social_user_seq",
            tenant_scoped: true,
        },
        current_tenant_id(&user)?,
    )
    .await
}

async fn social_user_bind_list(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&user, "system:social-user:query")?;
    yudao_list(
        &state.pool,
        YudaoSpec {
            table: "system_social_user_bind",
            seq: "system_social_user_bind_seq",
            tenant_scoped: true,
        },
        current_tenant_id(&user)?,
    )
    .await
}

async fn user_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:user:query")?;
    let tenant_id = current_tenant_id(&user)?;
    let mut users =
        super::data_scope::visible_user_values(&state.pool, &user, tenant_id).await?;
    // deptId：左侧部门树过滤（含子部门）。树按 parent_id 向下递归取子孙集合
    // （限定当前租户），再对内存用户集过滤（同 keyword 的做法）。
    if let Some(dept_id) = params.dept_id.filter(|id| *id > 0) {
        let subtree = dept_subtree_ids(&state.pool, dept_id, tenant_id).await?;
        users.retain(|value| {
            value
                .get("deptId")
                .and_then(Value::as_i64)
                .is_some_and(|id| subtree.contains(&id))
        });
    }
    // keyword：username/nickname 大小写不敏感包含。数据来自
    // visible_user_values 的内存集合，内存过滤最省事（免动数据范围 SQL）。
    if let Some(keyword) = params.keyword.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        let keyword = keyword.to_uppercase();
        let hit = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(|s| s.to_uppercase().contains(&keyword))
                .unwrap_or(false)
        };
        users.retain(|value| hit(value, "username") || hit(value, "nickname"));
    }
    // userIds：select-modal 传的精确 id 集合（逗号分隔）。空/无参数不过滤；
    // 两个参数可空并存（同时给按时取交集）。
    if let Some(raw) = params.user_ids.as_deref() {
        let ids: Vec<i64> = raw
            .split(',')
            .filter_map(|id| id.trim().parse().ok())
            .collect();
        if !ids.is_empty() {
            users.retain(|value| {
                value
                    .get("id")
                    .and_then(Value::as_i64)
                    .is_some_and(|id| ids.contains(&id))
            });
        }
    }
    Ok(Json(ApiResponse::new(paginate(users, params))))
}

/// 部门子树 id 集合（含自身）：user_page 左侧部门树过滤用。
/// 递归深度上限防异常成环（正常 ≤3 级）。限定当前租户。
async fn dept_subtree_ids(
    pool: &sqlx::PgPool,
    dept_id: i64,
    tenant_id: i64,
) -> Result<std::collections::HashSet<i64>, AppError> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "WITH RECURSIVE subtree AS (
             SELECT d.id, 0 AS depth FROM system_dept d
             WHERE d.id=$1 AND d.deleted=0 AND d.tenant_id=$2
             UNION ALL
             SELECT d.id, s.depth+1 FROM system_dept d
             JOIN subtree s ON d.parent_id=s.id
             WHERE d.deleted=0 AND d.tenant_id=$2 AND s.depth < 8
         )
         SELECT id FROM subtree",
    )
    .bind(dept_id)
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read dept subtree"))?;
    Ok(ids.into_iter().collect())
}

async fn user_list(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&user, "system:user:list")?;
    Ok(Json(ApiResponse::new(
        super::data_scope::visible_user_values(&state.pool, &user, current_tenant_id(&user)?)
            .await?,
    )))
}

async fn user_simple_list(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&user, "system:user:list")?;
    Ok(Json(ApiResponse::new(
        super::data_scope::visible_user_values(&state.pool, &user, current_tenant_id(&user)?)
            .await?,
    )))
}

async fn user_get(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&user, "system:user:query")?;
    let id = params
        .get("id")
        .and_then(|id| id.parse::<i64>().ok())
        .ok_or_else(|| AppError::bad_request("id is required"))?;
    let value =
        super::data_scope::visible_user_values(&state.pool, &user, current_tenant_id(&user)?)
            .await?
            .into_iter()
            .find(|value| value["id"] == id)
            .ok_or_else(|| AppError::not_found("user not found"))?;
    Ok(Json(ApiResponse::new(value)))
}

async fn user_create(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    require(&user, "system:user:create")?;
    let username = payload["username"].as_str().unwrap_or("").trim();
    let nickname = payload["nickname"]
        .as_str()
        .or_else(|| payload["displayName"].as_str())
        .unwrap_or(username);
    let password = payload["password"].as_str().unwrap_or("Admin#123456");
    let password_hash = state
        .passwords
        .hash(password)
        .map_err(|error| AppError::bad_request(error.to_string()))?;
    let post_ids = i64_vec_field(&payload, "postIds");
    let role_ids = i64_vec_field(&payload, "roleIds");
    let tenant_id = user
        .tenant_id
        .as_deref()
        .and_then(|id| id.parse::<i64>().ok())
        .unwrap_or(0);
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin user creation"))?;
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO system_users
         (id, username, password, nickname, remark, dept_id, email, mobile, sex, avatar,
          status, creator, create_time, updater, update_time, deleted, tenant_id)
         VALUES (nextval('system_users_seq'), $1, $2, $3, $4, $5, $6, $7, $8, $9,
                 $10, $11, now(), $11, now(), 0, $12)
         RETURNING id",
    )
    .bind(username)
    .bind(password_hash)
    .bind(nickname)
    .bind(str_field(&payload, "remark"))
    .bind(opt_i64_field(&payload, "deptId"))
    .bind(str_field(&payload, "email"))
    .bind(str_field(&payload, "mobile"))
    .bind(i16_field(&payload, "sex", 1))
    .bind(str_field(&payload, "avatar"))
    .bind(i16_field(&payload, "status", 0))
    .bind(&user.username)
    .bind(tenant_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to create user"))?;
    sqlx::query("UPDATE system_users SET identity_uuid = $2 WHERE id = $1")
        .bind(id)
        .bind(crate::infrastructure::identity_uuid_for(id))
        .execute(&mut *transaction)
        .await
        .map_err(|_| AppError::internal("failed to assign user identity"))?;
    super::user_relations::replace_posts(
        &mut transaction,
        id,
        &post_ids,
        &user.username,
        tenant_id,
    )
    .await
    .map_err(|_| AppError::bad_request("post does not exist"))?;
    super::user_relations::replace_roles(
        &mut transaction,
        Some(&user),
        id,
        &role_ids,
        tenant_id,
    )
    .await
    .map_err(|error| AppError::bad_request(error.to_string()))?;
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit user creation"))?;
    Ok(Json(ApiResponse::new(id.to_string())))
}

async fn user_update(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:user:update")?;
    let id = parse_i64_value(&payload["id"])?;
    let nickname = payload["nickname"]
        .as_str()
        .or_else(|| payload["displayName"].as_str())
        .unwrap_or("");
    let tenant_id = current_tenant_id(&user)?;
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin user update"))?;
    let previous_dept: Option<i64> = sqlx::query_scalar(
        "SELECT dept_id FROM system_users WHERE id=$1 AND deleted=0 AND tenant_id=$2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to read user"))?
    .flatten();
    let next_dept = opt_i64_field(&payload, "deptId");
    sqlx::query(
        "UPDATE system_users SET nickname=$2, remark=$3, dept_id=$4, email=$5, mobile=$6,
         sex=$7, avatar=$8, status=$9, updater=$10, update_time=now()
         WHERE id=$1 AND deleted=0 AND tenant_id=$11",
    )
    .bind(id)
    .bind(nickname)
    .bind(str_field(&payload, "remark"))
    .bind(opt_i64_field(&payload, "deptId"))
    .bind(str_field(&payload, "email"))
    .bind(str_field(&payload, "mobile"))
    .bind(i16_field(&payload, "sex", 1))
    .bind(str_field(&payload, "avatar"))
    .bind(i16_field(&payload, "status", 0))
    .bind(&user.username)
    .bind(tenant_id)
    .execute(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to update user"))?;
    let tenant_id = sqlx::query_scalar::<_, i64>(
        "SELECT tenant_id FROM system_users WHERE id=$1 AND tenant_id=$2",
    )
    .bind(id)
    .bind(tenant_id)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| AppError::not_found("user not found"))?;
    if payload.get("postIds").is_some() {
        super::user_relations::replace_posts(
            &mut transaction,
            id,
            &i64_vec_field(&payload, "postIds"),
            &user.username,
            tenant_id,
        )
        .await
        .map_err(|_| AppError::bad_request("post does not exist"))?;
    }
    if payload.get("roleIds").is_some() {
        super::user_relations::replace_roles(
            &mut transaction,
            Some(&user),
            id,
            &i64_vec_field(&payload, "roleIds"),
            tenant_id,
        )
        .await
        .map_err(|error| AppError::bad_request(error.to_string()))?;
    } else if next_dept != previous_dept {
        // 调动部门但未同时重配角色：现有挂载角色必须仍覆盖新部门。
        super::role_binding::ensure_roles_cover_dept(
            &mut *transaction,
            id,
            next_dept,
            tenant_id,
        )
        .await?;
    }
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit user update"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn user_update_status(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:user:update")?;
    let id = parse_i64_value(&payload["id"])?;
    let tenant_id = current_tenant_id(&user)?;
    let status = i16_field(&payload, "status", 0);
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin user status update"))?;
    let updated = sqlx::query(
        "UPDATE system_users SET status = $2, update_time = now()
         WHERE id = $1 AND tenant_id = $3 AND deleted = 0",
    )
    .bind(id)
    .bind(status)
    .bind(tenant_id)
    .execute(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to update user status"))?;
    if updated.rows_affected() != 1 {
        return Err(AppError::not_found("user not found"));
    }
    if status != 0 {
        crate::oauth2_token::revoke_user_tokens(&mut transaction, id)
            .await
            .map_err(|_| AppError::internal("failed to revoke disabled user tokens"))?;
    }
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit user status update"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn user_update_password(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:user:update-password")?;
    let id = parse_i64_value(&payload["id"])?;
    let tenant_id = current_tenant_id(&user)?;
    let password = payload["password"]
        .as_str()
        .or_else(|| payload["newPassword"].as_str())
        .ok_or_else(|| AppError::bad_request("password is required"))?;
    let password_hash = state
        .passwords
        .hash(password)
        .map_err(|error| AppError::bad_request(error.to_string()))?;
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin password update"))?;
    let updated = sqlx::query(
        "UPDATE system_users SET password = $2, update_time = now()
         WHERE id = $1 AND tenant_id = $3 AND deleted = 0",
    )
    .bind(id)
    .bind(password_hash)
    .bind(tenant_id)
    .execute(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to update password"))?;
    if updated.rows_affected() != 1 {
        return Err(AppError::not_found("user not found"));
    }
    crate::oauth2_token::revoke_user_tokens(&mut transaction, id)
        .await
        .map_err(|_| AppError::internal("failed to revoke user tokens"))?;
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit password update"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn user_delete(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:user:delete")?;
    let id = parse_i64_param(&params, "id")?;
    let tenant_id = current_tenant_id(&user)?;
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin user deletion"))?;
    if is_bootstrap_tenant_admin(&mut transaction, id).await? {
        return Err(AppError::bad_request(
            "租户引导管理员不可删除；账号随租户删除一并移除",
        ));
    }
    let deleted = sqlx::query(
        "UPDATE system_users SET deleted=1, update_time=now()
         WHERE id = $1 AND tenant_id = $2 AND deleted = 0",
    )
    .bind(id)
    .bind(tenant_id)
    .execute(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to delete user"))?;
    if deleted.rows_affected() != 1 {
        return Err(AppError::not_found("user not found"));
    }
    crate::oauth2_token::revoke_user_tokens(&mut transaction, id)
        .await
        .map_err(|_| AppError::internal("failed to revoke deleted user tokens"))?;
    super::user_relations::delete_all(&mut transaction, id, &user.username)
        .await
        .map_err(|_| AppError::internal("failed to delete user relations"))?;
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit user deletion"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn user_delete_list(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:user:delete")?;
    let tenant_id = current_tenant_id(&user)?;
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin user deletion"))?;
    for id in split_i64_ids(&params) {
        if is_bootstrap_tenant_admin(&mut transaction, id).await? {
            return Err(AppError::bad_request(
                "租户引导管理员不可删除；账号随租户删除一并移除",
            ));
        }
        let deleted = sqlx::query(
            "UPDATE system_users SET deleted=1, updater=$2, update_time=now()
             WHERE id = $1 AND tenant_id = $3 AND deleted = 0",
        )
        .bind(id)
        .bind(&user.username)
        .bind(tenant_id)
        .execute(&mut *transaction)
        .await
        .map_err(|_| AppError::internal("failed to delete user"))?;
        if deleted.rows_affected() != 1 {
            return Err(AppError::not_found("user not found"));
        }
        crate::oauth2_token::revoke_user_tokens(&mut transaction, id)
            .await
            .map_err(|_| AppError::internal("failed to revoke deleted user tokens"))?;
        super::user_relations::delete_all(&mut transaction, id, &user.username)
            .await
            .map_err(|_| AppError::internal("failed to delete user relations"))?;
    }
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit user deletion"))?;
    Ok(Json(ApiResponse::new(())))
}

async fn role_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:role:query")?;
    let tenant_id = current_tenant_id(&user)?;
    let mut values = role_values(&state.pool, tenant_id).await?;
    // 左侧部门树过滤：挂载在该部门（含子树）的角色；全局角色（dept_id=0）
    // 不受部门限制，任何部门视角下都显示，否则存量全局角色会被树“藏掉”。
    if let Some(dept_id) = params.dept_id.filter(|id| *id != 0) {
        let subtree = dept_subtree_ids(&state.pool, dept_id, tenant_id).await?;
        values.retain(|value| {
            value["deptId"].as_i64().is_none_or(|mount| {
                mount == 0 || subtree.contains(&mount)
            })
        });
    }
    Ok(Json(ApiResponse::new(paginate(values, params))))
}

async fn role_list(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&user, "system:role:query")?;
    let tenant_id = current_tenant_id(&user)?;
    let mut values = role_values(&state.pool, tenant_id).await?;
    // assignableDeptId：只返回可分配给该部门的角色（挂载规则双侧过滤），
    // includeUserHeld：并集该用户已持有的角色（编辑视图不出现幽灵 id）。
    if let Some(dept_raw) = params.get("assignableDeptId") {
        if let Ok(dept_id) = dept_raw.trim().parse::<i64>() {
            let held_user_id = params
                .get("includeUserHeld")
                .and_then(|raw| raw.trim().parse::<i64>().ok());
            let mut conn = state
                .pool
                .acquire()
                .await
                .map_err(|_| AppError::internal("failed to read roles"))?;
            let allowed = super::role_binding::assignable_role_ids(
                &mut conn,
                &user,
                (dept_id != 0).then_some(dept_id),
                held_user_id,
                tenant_id,
            )
            .await?;
            values.retain(|value| {
                value["id"]
                    .as_i64()
                    .is_some_and(|id| allowed.contains(&id))
            });
        }
    }
    Ok(Json(ApiResponse::new(values)))
}

async fn role_get(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    require(&user, "system:role:query")?;
    let id = parse_i64_param(&params, "id")?;
    let value = role_values(&state.pool, current_tenant_id(&user)?)
        .await?
        .into_iter()
        .find(|value| value["id"] == id)
        .ok_or_else(|| AppError::not_found("role not found"))?;
    Ok(Json(ApiResponse::new(value)))
}

async fn role_create(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<String>>, AppError> {
    require(&user, "system:role:create")?;
    let tenant_id = current_tenant_id(&user)?;
    let data_scope_dept_ids = string_list_field(&payload, "dataScopeDeptIds");
    let dept_id = opt_i64_field(&payload, "deptId").unwrap_or(0);
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|_| AppError::internal("failed to read dept"))?;
    super::role_binding::validate_role_mount(&mut conn, Some(&user), dept_id, tenant_id).await?;
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO system_role
         (id, code, name, sort, data_scope, data_scope_dept_ids, status, type, remark, creator, updater, tenant_id, dept_id)
         VALUES (nextval('system_role_seq'), $1, $2, $3, $4, $5, $6, 2, $7, $8, $8, $9, $10)
         RETURNING id",
    )
    .bind(payload["code"].as_str().unwrap_or(""))
    .bind(payload["name"].as_str().unwrap_or(""))
    .bind(i32_field(&payload, "sort", 0))
    .bind(i16_field(&payload, "dataScope", 1))
    .bind(data_scope_dept_ids)
    .bind(i16_field(&payload, "status", 0))
    .bind(opt_str_field(&payload, "remark"))
    .bind(&user.username)
    .bind(tenant_id)
    .bind(dept_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|_| AppError::bad_request("role code already exists"))?;
    Ok(Json(ApiResponse::new(id.to_string())))
}

async fn role_update(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:role:update")?;
    role_update_unchecked(&state, Some(&user), payload, current_tenant_id(&user)?).await
}

async fn role_update_unchecked(
    state: &SystemState,
    operator: Option<&CurrentUser>,
    payload: Value,
    tenant_id: i64,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let id = parse_i64_value(&payload["id"])?;
    let data_scope_dept_ids = string_list_field(&payload, "dataScopeDeptIds");
    let dept_id = opt_i64_field(&payload, "deptId").unwrap_or(0);
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|_| AppError::internal("failed to read dept"))?;
    super::role_binding::validate_role_mount(&mut conn, operator, dept_id, tenant_id).await?;
    if dept_id != 0 {
        let previous_dept: i64 = sqlx::query_scalar(
            "SELECT dept_id FROM system_role WHERE id=$1 AND deleted=0 AND tenant_id=$2",
        )
        .bind(id)
        .bind(tenant_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| AppError::internal("failed to read role"))?
        .unwrap_or(0);
        if dept_id != previous_dept {
            // 改挂载点：现有分配者的部门必须都落在新子树内，不产生孤儿分配。
            super::role_binding::ensure_holders_within_mount(&mut conn, id, dept_id, tenant_id)
                .await?;
        }
    }
    let updated = sqlx::query("UPDATE system_role SET name=$2, code=$3, sort=$4, data_scope=$5, status=$6, remark=$7, data_scope_dept_ids=$8, dept_id=$9, update_time=now() WHERE id=$1 AND deleted=0 AND tenant_id=$10")
        .bind(id)
        .bind(payload["name"].as_str().unwrap_or(""))
        .bind(payload["code"].as_str().unwrap_or(""))
        .bind(i32_field(&payload, "sort", 0))
        .bind(i16_field(&payload, "dataScope", 1))
        .bind(i16_field(&payload, "status", 0))
        .bind(opt_str_field(&payload, "remark"))
        .bind(data_scope_dept_ids)
        .bind(dept_id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("failed to update role"))?;
    if updated.rows_affected() != 1 {
        return Err(AppError::not_found("role not found"));
    }
    crate::cache::invalidate_all_current_users(state).await;
    Ok(Json(ApiResponse::new(())))
}

async fn role_delete(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:role:delete")?;
    let id = parse_i64_param(&params, "id")?;
    sqlx::query("UPDATE system_role SET deleted=1, update_time=now() WHERE id = $1 AND type <> 1 AND tenant_id=$2")
        .bind(id)
        .bind(current_tenant_id(&user)?)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("failed to delete role"))?;
    crate::cache::invalidate_all_current_users(&state).await;
    Ok(Json(ApiResponse::new(())))
}

async fn role_delete_list(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:role:delete")?;
    let tenant_id = current_tenant_id(&user)?;
    for id in split_i64_ids(&params) {
        let _ = sqlx::query(
            "UPDATE system_role SET deleted=1, update_time=now() WHERE id = $1 AND type <> 1 AND tenant_id=$2",
        )
        .bind(id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await;
    }
    crate::cache::invalidate_all_current_users(&state).await;
    Ok(Json(ApiResponse::new(())))
}

async fn role_values(pool: &DbPool, tenant_id: i64) -> Result<Vec<Value>, AppError> {
    sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object(
            'id', system_role.id,
            'name', system_role.name,
            'code', system_role.code,
            'sort', system_role.sort,
            'status', system_role.status,
            'type', system_role.type,
            'remark', system_role.remark,
            'dataScope', system_role.data_scope,
            'dataScopeDeptIds', COALESCE(NULLIF(system_role.data_scope_dept_ids, ''), '[]')::jsonb,
            'deptId', system_role.dept_id,
            'deptName', COALESCE(dept.name, ''),
            'createTime', system_role.create_time
         )
         FROM system_role
         LEFT JOIN system_dept dept
           ON dept.id = system_role.dept_id AND dept.deleted = 0
         WHERE system_role.deleted = 0 AND system_role.tenant_id = $1
         ORDER BY system_role.type, system_role.sort, system_role.id",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to list roles"))
}

async fn permission_user_roles(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<String>>>, AppError> {
    require(&user, "system:permission:assign-user-role")?;
    let user_id = params
        .get("userId")
        .and_then(|id| id.parse::<i64>().ok())
        .ok_or_else(|| AppError::bad_request("userId is required"))?;
    let ids = sqlx::query_scalar::<_, i64>(
        "SELECT role_id FROM system_user_role WHERE user_id = $1 AND deleted = 0",
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list user roles"))?;
    Ok(Json(ApiResponse::new(
        ids.into_iter().map(|id| id.to_string()).collect(),
    )))
}

async fn permission_assign_user_roles(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:permission:assign-user-role")?;
    let user_id = parse_i64_value(&payload["userId"])?;
    let role_ids = i64_vec_field(&payload, "roleIds");
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to assign roles"))?;
    let tenant_id = sqlx::query_scalar::<_, i64>(
        "SELECT tenant_id FROM system_users WHERE id = $1 AND deleted = 0",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| AppError::not_found("user not found"))?;
    super::user_relations::replace_roles(&mut tx, Some(&user), user_id, &role_ids, tenant_id)
        .await
        .map_err(|error| AppError::bad_request(error.to_string()))?;
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to assign roles"))?;
    if let Ok(cache_user_id) = identity_uuid_for_user(&state.pool, user_id).await {
        crate::cache::invalidate_current_user(&state, cache_user_id).await;
    }
    Ok(Json(ApiResponse::new(())))
}

/// 按部门批量分配角色（合并语义：只增不减，不动用户已有的其他角色）。
/// deptId 指部门，includeChildren=true 时覆盖整个子树；对目标用户的现有
/// 角色并集 roleIds，挂载规则逐用户校验（replace_roles 内），任一用户失败
/// 则整体回滚并指明用户与原因。
async fn permission_assign_dept_roles(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<i64>>, AppError> {
    require(&user, "system:permission:assign-user-role")?;
    let dept_id = parse_i64_value(&payload["deptId"])?;
    let include_children = payload["includeChildren"].as_bool().unwrap_or(false);
    let role_ids = i64_vec_field(&payload, "roleIds");
    if role_ids.is_empty() {
        return Err(AppError::bad_request("roleIds is required"));
    }
    let tenant_id = current_tenant_id(&user)?;
    // 目标部门集合：仅本部门，或含子树。
    let target_depts: Vec<i64> = if include_children {
        let mut ids: Vec<i64> =
            dept_subtree_ids(&state.pool, dept_id, tenant_id).await?.into_iter().collect();
        ids.sort_unstable();
        ids
    } else {
        vec![dept_id]
    };
    if target_depts.is_empty() {
        return Err(AppError::bad_request("部门不存在"));
    }
    let placeholders = expand_in_placeholders(&target_depts, 2);
    // 占位符展开的动态 SQL（受控输入：仅占位符计数）。
    let user_ids: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM system_users
         WHERE deleted = 0 AND tenant_id = $1 AND dept_id IN ({placeholders})"
    )))
    .bind(tenant_id)
    .bind_in(&target_depts)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list dept users"))?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to assign dept roles"))?;
    let mut affected: i64 = 0;
    for target_user_id in &user_ids {
        let existing: Vec<i64> = sqlx::query_scalar(
            "SELECT role_id FROM system_user_role WHERE user_id = $1 AND deleted = 0",
        )
        .bind(target_user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to read user roles"))?;
        let mut merged = existing.clone();
        for role_id in &role_ids {
            if !merged.contains(role_id) {
                merged.push(*role_id);
            }
        }
        if merged == existing {
            continue; // 该用户已持有全部所选角色
        }
        super::user_relations::replace_roles(
            &mut tx,
            Some(&user),
            *target_user_id,
            &merged,
            tenant_id,
        )
        .await
        .map_err(|error| {
            AppError::bad_request(format!("用户 #{target_user_id}: {error}"))
        })?;
        affected += 1;
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to assign dept roles"))?;
    if affected > 0 {
        crate::cache::invalidate_all_current_users(&state).await;
    }
    Ok(Json(ApiResponse::new(affected)))
}

async fn permission_role_menus(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Vec<i64>>>, AppError> {
    require(&user, "system:permission:assign-role-menu")?;
    let role_id = params
        .get("roleId")
        .and_then(|id| id.parse::<i64>().ok())
        .ok_or_else(|| AppError::bad_request("roleId is required"))?;
    // tenant_admin 的菜单授权即套餐（单一数据源）：读回返回套餐集合，
    // 而非可能滞后的 role_menu 快照。
    let role: Option<(String, i64)> = sqlx::query_as(
        "SELECT code, tenant_id FROM system_role WHERE id=$1 AND deleted=0",
    )
    .bind(role_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read role"))?;
    if let Some((code, role_tenant_id)) = &role {
        if code == "tenant_admin" {
            if let Some(allowed) =
                active_tenant_package_menu_ids(&state.pool, *role_tenant_id).await?
            {
                let mut ids: Vec<i64> = allowed.into_iter().collect();
                ids.sort_unstable();
                return Ok(Json(ApiResponse::new(ids)));
            }
        }
    }
    let ids = sqlx::query_scalar::<_, i64>(
        "SELECT menu_id FROM system_role_menu WHERE role_id = $1 AND deleted=0 ORDER BY menu_id",
    )
    .bind(role_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list role menus"))?;
    Ok(Json(ApiResponse::new(ids)))
}

async fn permission_assign_role_menus(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:permission:assign-role-menu")?;
    let role_id = parse_i64_value(&payload["roleId"])?;
    let menu_ids = payload["menuIds"].as_array().cloned().unwrap_or_default();
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to assign role menus"))?;
    // 角色（标识 + 归属租户）：
    // - tenant_admin 的菜单由套餐推导（单一数据源），不可单独分配；
    // - 其他角色的外卖单必须落在其归属租户的套餐内（护栏：授权表不再
    //   积累套餐外快照）；同时 INSERT 补写 tenant_id（历史缺失导致孤儿）。
    let Some((role_code, role_tenant_id)): Option<(String, i64)> = sqlx::query_as(
        "SELECT code, tenant_id FROM system_role WHERE id=$1 AND deleted=0",
    )
    .bind(role_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| AppError::internal("failed to read role"))?
    else {
        return Err(AppError::not_found("role not found"));
    };
    if role_code == "tenant_admin" {
        return Err(AppError::bad_request(
            "租户管理员菜单由套餐决定，不可单独分配（在租户套餐中调整）",
        ));
    }
    if let Some(allowed) =
        active_tenant_package_menu_ids(&state.pool, role_tenant_id).await?
    {
        let offending: Vec<i64> = menu_ids
            .iter()
            .filter_map(|value| {
                value
                    .as_i64()
                    .or_else(|| value.as_str().and_then(|id| id.parse::<i64>().ok()))
            })
            .filter(|id| !allowed.contains(id))
            .collect();
        if !offending.is_empty() {
            return Err(AppError::bad_request(format!(
                "菜单不在租户套餐内，请先在套餐中勾选：{offending:?}"
            )));
        }
    }
    // 解析提交的菜单 id（数字或数字字符串）。
    let submitted: Vec<i64> = menu_ids
        .iter()
        .filter_map(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|id| id.parse::<i64>().ok()))
        })
        .collect();
    // 祖先闭包：目录是菜单树载体，授权只含页面时侧边栏同样挂不上树，
    // 保存前向上补齐缺失目录（结构性写入，不扩大可访问页面范围）。
    let mut written: std::collections::HashSet<i64> =
        submitted.iter().copied().collect();
    if !submitted.is_empty() {
        let edges: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT id, parent_id FROM system_menu WHERE deleted = 0",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to read menu tree"))?;
        let parent_of: std::collections::HashMap<i64, i64> = edges.into_iter().collect();
        for id in &submitted {
            let mut cursor = *id;
            for _ in 0..16 {
                let Some(parent) = parent_of.get(&cursor).copied() else {
                    break;
                };
                if parent == 0 || !written.insert(parent) {
                    break;
                }
                cursor = parent;
            }
        }
    }
    sqlx::query("UPDATE system_role_menu SET deleted=1, update_time=now() WHERE role_id = $1")
        .bind(role_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| AppError::internal("failed to assign role menus"))?;
    for menu_id in written {
        sqlx::query("INSERT INTO system_role_menu (id, role_id, menu_id, deleted, tenant_id) VALUES (nextval('system_role_menu_seq'), $1, $2, 0, $3)")
            .bind(role_id)
            .bind(menu_id)
            .bind(role_tenant_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| AppError::bad_request("menu does not exist"))?;
    }
    tx.commit()
        .await
        .map_err(|_| AppError::internal("failed to assign role menus"))?;
    crate::cache::invalidate_all_current_users(&state).await;
    Ok(Json(ApiResponse::new(())))
}

async fn role_update_data_scope(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    require(&user, "system:permission:assign-role-data-scope")?;
    let id = payload
        .get("roleId")
        .or_else(|| payload.get("id"))
        .ok_or_else(|| AppError::bad_request("roleId is required"))
        .and_then(parse_i64_value)?;
    let updated = sqlx::query(
        "UPDATE system_role
         SET data_scope=$2, data_scope_dept_ids=$3, update_time=now()
         WHERE id=$1 AND deleted=0 AND tenant_id=$4",
    )
    .bind(id)
    .bind(i16_field(&payload, "dataScope", 1))
    .bind(string_list_field(&payload, "dataScopeDeptIds"))
    .bind(current_tenant_id(&user)?)
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to update role data scope"))?;
    if updated.rows_affected() != 1 {
        return Err(AppError::not_found("role not found"));
    }
    crate::cache::invalidate_all_current_users(&state).await;
    Ok(Json(ApiResponse::new(())))
}

async fn menu_list(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Vec<Value>>>, AppError> {
    require(&user, "system:menu:query")?;
    let tenant_id = current_tenant_id(&user)?;
    let Json(response) = core_list(&state.pool, "menu", tenant_id).await?;
    let Some(allowed) = active_tenant_package_menu_ids(&state.pool, tenant_id).await? else {
        return Ok(Json(response));
    };
    let mut response = response;
    response
        .data
        .retain(|row| row.get("id").and_then(Value::as_i64).is_some_and(|id| allowed.contains(&id)));
    Ok(Json(response))
}

/// 活跃租户的套餐菜单范围（单一数据源）：套餐缺失（package_id=0，平台）
/// 或套餐行不存在/停用时返回 None——不限制；否则返回「套餐 menu_ids +
/// 全部祖先目录」的闭包。祖先补齐是必须的：套餐可能只勾页面不勾目录，
/// 目录是菜单树的载体（无 permission、纯结构），精确过滤会把目录滤掉、
/// 子菜单成孤儿，树渲染散架。菜单管理页与角色授权树共用本范围。
async fn active_tenant_package_menu_ids(
    pool: &DbPool,
    tenant_id: i64,
) -> Result<Option<std::collections::HashSet<i64>>, AppError> {
    let row: Option<(i64, Option<String>)> = sqlx::query_as(
        "SELECT t.package_id, p.menu_ids
         FROM system_tenant t
         LEFT JOIN system_tenant_package p
           ON p.id = t.package_id AND p.deleted = 0 AND p.status = 0
         WHERE t.id = $1 AND t.deleted = 0",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .map_err(|_| AppError::internal("failed to read tenant package"))?;
    let Some((package_id, menu_ids)) = row else {
        return Ok(None);
    };
    if package_id == 0 {
        return Ok(None);
    }
    let Some(raw) = menu_ids else {
        return Ok(None);
    };
    let selected: std::collections::HashSet<i64> =
        serde_json::from_str::<Vec<Value>>(&raw)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|value| value.as_i64())
            .collect();
    // 祖先闭包：全菜单 (id, parent_id) 映射，逐个向上补目录（深度上限防环）。
    let edges: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id, parent_id FROM system_menu WHERE deleted = 0",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read menu tree"))?;
    let parent_of: std::collections::HashMap<i64, i64> = edges.into_iter().collect();
    let mut scope = selected.clone();
    for id in &selected {
        let mut cursor = *id;
        for _ in 0..16 {
            let Some(parent) = parent_of.get(&cursor).copied() else {
                break;
            };
            if parent == 0 || !scope.insert(parent) {
                break; // 到根，或祖先已在集合中（其祖先必然已补）
            }
            cursor = parent;
        }
    }
    Ok(Some(scope))
}

/// 菜单分页：同 menu_list 的套餐过滤（租户语境只看套餐内菜单）。
async fn menu_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:menu:query")?;
    let tenant_id = current_tenant_id(&user)?;
    let Json(response) = core_page(&state.pool, "menu", tenant_id, params).await?;
    let Some(allowed) = active_tenant_package_menu_ids(&state.pool, tenant_id).await? else {
        return Ok(Json(response));
    };
    let mut response = response;
    response
        .data
        .list
        .retain(|row| row.get("id").and_then(Value::as_i64).is_some_and(|id| allowed.contains(&id)));
    response.data.total = response.data.list.len() as i64;
    Ok(Json(response))
}

async fn operate_log_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:operate-log:query")?;
    let rows = sqlx::query_as::<_, AuditCompatRow>(
        "SELECT logs.id,
                NULLIF(logs.user_id, 0) AS actor_user_id,
                users.username AS actor_username,
                logs.sub_type AS action,
                logs.type AS target_type,
                NULLIF(logs.biz_id, 0)::text AS target_id,
                CASE WHEN logs.action ~ '^\\s*[\\[{]'
                     THEN logs.action::jsonb ELSE to_jsonb(logs.action) END AS detail,
                logs.create_time AT TIME ZONE 'UTC' AS created_at
         FROM system_operate_log logs
         LEFT JOIN system_users users ON users.id = logs.user_id AND users.deleted = 0
         WHERE logs.deleted = 0 AND logs.tenant_id = $1
         ORDER BY logs.create_time DESC",
    )
    .bind(current_tenant_id(&user)?)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list operate logs"))?;
    let values = rows.into_iter().map(audit_value).collect();
    Ok(Json(ApiResponse::new(paginate(values, params))))
}

async fn login_log_page(
    user: CurrentUser,
    State(state): State<SystemState>,
    Query(params): Query<QueryParams>,
) -> Result<Json<ApiResponse<Page<Value>>>, AppError> {
    require(&user, "system:login-log:query")?;
    let rows = sqlx::query_as::<_, LoginLogCompatRow>(
        "SELECT id, log_type, trace_id, NULLIF(user_id, 0) AS user_id, user_type,
                username, result, user_ip, user_agent, tenant_id,
                create_time AT TIME ZONE 'UTC' AS create_time
         FROM system_login_log
         WHERE deleted = 0 AND tenant_id = $1
         ORDER BY create_time DESC",
    )
    .bind(current_tenant_id(&user)?)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to list login logs"))?;
    let values = rows.into_iter().map(login_log_value).collect();
    Ok(Json(ApiResponse::new(paginate(values, params))))
}

#[derive(FromRow)]
struct LoginLogCompatRow {
    id: i64,
    log_type: i64,
    trace_id: String,
    user_id: Option<i64>,
    user_type: i16,
    username: String,
    result: i16,
    user_ip: String,
    user_agent: String,
    tenant_id: i64,
    create_time: DateTime<Utc>,
}

fn login_log_value(row: LoginLogCompatRow) -> Value {
    json!({
        "id": row.id,
        "logType": row.log_type,
        "traceId": row.trace_id,
        "userId": row.user_id,
        "userType": row.user_type,
        "username": row.username,
        "result": row.result,
        "userIp": row.user_ip,
        "userAgent": row.user_agent,
        "tenantId": row.tenant_id,
        "createTime": row.create_time.to_rfc3339(),
    })
}

#[derive(FromRow)]
struct AuditCompatRow {
    id: i64,
    actor_user_id: Option<i64>,
    actor_username: Option<String>,
    action: String,
    target_type: String,
    target_id: Option<String>,
    detail: Value,
    created_at: DateTime<Utc>,
}

fn audit_value(row: AuditCompatRow) -> Value {
    json!({
        "id": row.id.to_string(),
        "traceId": row.id.to_string(),
        "userType": 2,
        "userId": row.actor_user_id.map(|id| id.to_string()),
        "userName": row.actor_username.clone().unwrap_or_else(|| "system".into()),
        "username": row.actor_username.unwrap_or_else(|| "system".into()),
        "type": row.target_type,
        "subType": row.action,
        "bizId": row.target_id,
        "action": row.detail,
        "extra": "",
        "requestMethod": "",
        "requestUrl": "",
        "userIp": "",
        "userAgent": "",
        "creator": "system",
        "creatorName": "system",
        "result": 0,
        "status": 0,
        "createTime": row.created_at.to_rfc3339()
    })
}

async fn profile_get(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Json<ApiResponse<Value>>, AppError> {
    let mut value =
        super::data_scope::visible_user_values(&state.pool, &user, current_tenant_id(&user)?)
            .await?
            .into_iter()
            .find(|value| value["username"] == user.username)
            .ok_or_else(|| AppError::not_found("user not found"))?;
    let dept = value["deptId"].as_i64().map(|id| {
        json!({
            "id": id,
            "name": value["deptName"].as_str().unwrap_or_default(),
        })
    });
    let posts = if let Some(user_id) = value["id"].as_i64() {
        sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', post.id, 'name', post.name, 'code', post.code)
             FROM system_user_post relation
             JOIN system_post post ON post.id = relation.post_id AND post.deleted = 0
             WHERE relation.user_id = $1 AND relation.deleted = 0
             ORDER BY post.sort, post.id",
        )
        .bind(user_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|_| AppError::internal("failed to list user posts"))?
    } else {
        Vec::new()
    };
    value["dept"] = dept.map_or(Value::Null, Value::from);
    value["posts"] = json!(posts);
    value["roles"] = json!(user.role_codes);
    value["socialUsers"] = json!([]);
    Ok(Json(ApiResponse::new(value)))
}

async fn profile_update(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    sqlx::query(
        "UPDATE system_users
         SET nickname = coalesce($2, nickname),
             email = coalesce($3, email),
             mobile = coalesce($4, mobile),
             sex = coalesce($5, sex),
             avatar = coalesce($6, avatar),
             update_time = now()
         WHERE username = $1 AND deleted = 0",
    )
    .bind(&user.username)
    .bind(opt_str_field(&payload, "nickname"))
    .bind(opt_str_field(&payload, "email"))
    .bind(opt_str_field(&payload, "mobile"))
    .bind(opt_i16_field(&payload, "sex"))
    .bind(opt_str_field(&payload, "avatar"))
    .execute(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to update profile"))?;

    if let Ok(id) = parse_id(&user.user_id) {
        crate::cache::invalidate_current_user(&state, id).await;
    }
    Ok(Json(ApiResponse::new(())))
}

async fn profile_password(
    user: CurrentUser,
    State(state): State<SystemState>,
    Json(payload): Json<Value>,
) -> Result<Json<ApiResponse<()>>, AppError> {
    let password = payload["newPassword"]
        .as_str()
        .or_else(|| payload["password"].as_str())
        .ok_or_else(|| AppError::bad_request("password is required"))?;
    let password_hash = state
        .passwords
        .hash(password)
        .map_err(|error| AppError::bad_request(error.to_string()))?;
    let mut transaction = state
        .pool
        .begin()
        .await
        .map_err(|_| AppError::internal("failed to begin password update"))?;
    let user_id = sqlx::query_scalar::<_, i64>(
        "UPDATE system_users SET password = $2, update_time = now()
         WHERE username = $1 AND deleted = 0
         RETURNING id",
    )
    .bind(&user.username)
    .bind(password_hash)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| AppError::internal("failed to update password"))?;
    crate::oauth2_token::revoke_user_tokens(&mut transaction, user_id)
        .await
        .map_err(|_| AppError::internal("failed to revoke user tokens"))?;
    transaction
        .commit()
        .await
        .map_err(|_| AppError::internal("failed to commit password update"))?;
    if let Ok(id) = parse_id(&user.user_id) {
        crate::cache::invalidate_current_user(&state, id).await;
    }
    Ok(Json(ApiResponse::new(())))
}

fn paginate(values: Vec<Value>, params: QueryParams) -> Page<Value> {
    let total = values.len() as i64;
    let page_no = params.page_no.unwrap_or(1).max(1) as usize;
    let page_size = params.page_size.unwrap_or(10).clamp(1, 200) as usize;
    let start = (page_no - 1) * page_size;
    Page {
        list: values.into_iter().skip(start).take(page_size).collect(),
        total,
    }
}

fn parse_i64_param(params: &HashMap<String, String>, key: &str) -> Result<i64, AppError> {
    params
        .get(key)
        .ok_or_else(|| AppError::bad_request(format!("{key} is required")))
        .and_then(|value| {
            value
                .parse::<i64>()
                .map_err(|_| AppError::bad_request(format!("{key} is invalid")))
        })
}

fn parse_i64_value(value: &Value) -> Result<i64, AppError> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|value| value.parse::<i64>().ok()))
        .ok_or_else(|| AppError::bad_request("id is required"))
}

fn split_i64_ids(params: &HashMap<String, String>) -> Vec<i64> {
    params
        .get("ids")
        .into_iter()
        .flat_map(|ids| ids.split(','))
        .filter_map(|id| id.parse::<i64>().ok())
        .collect()
}

fn str_field(value: &Value, key: &str) -> String {
    str_field_default(value, key, "")
}

fn str_field_default(value: &Value, key: &str, default: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(default)
        .to_string()
}

fn opt_str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn i16_field(value: &Value, key: &str, default: i16) -> i16 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .and_then(|value| i16::try_from(value).ok())
        .unwrap_or(default)
}

fn opt_i16_field(value: &Value, key: &str) -> Option<i16> {
    value
        .get(key)
        .and_then(Value::as_i64)
        .and_then(|value| i16::try_from(value).ok())
}

fn i32_field(value: &Value, key: &str, default: i32) -> i32 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .unwrap_or(default)
}

fn i64_field(value: &Value, key: &str, default: i64) -> i64 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .or_else(|| {
            value
                .get(key)
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<i64>().ok())
        })
        .unwrap_or(default)
}

fn opt_i64_field(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_str().and_then(|value| value.parse::<i64>().ok()))
    })
}

fn i64_vec_field(value: &Value, key: &str) -> Vec<i64> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|value| value.parse::<i64>().ok()))
        })
        .collect()
}

fn string_list_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|values| Value::Array(values.clone()).to_string())
        .or_else(|| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(|value| json!([value]).to_string())
        })
        .unwrap_or_else(|| json!([]).to_string())
}

fn csv_list_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(",")
        })
        .or_else(|| value.get(key).and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default()
}

fn bool_field(value: &Value, key: &str, default: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(default)
}

#[cfg(test)]
mod compat_page_filter_tests {
    use super::*;

    fn params() -> QueryParams {
        QueryParams {
            page_no: None,
            page_size: None,
            keyword: None,
            user_ids: None,
            dept_id: None,
            name: None,
            r#type: None,
            label: None,
            dict_type: None,
            status: None,
        }
    }

    #[test]
    fn dict_type_filters_bind_in_order_with_upper_like() {
        let mut p = params();
        p.name = Some("资产IP".into());
        p.r#type = Some("infra_resource_ip".into());
        p.status = Some(0);
        let (sql, binds) = core_page_filters("dict_type", &p, 1);
        assert_eq!(
            sql,
            " AND UPPER(name) LIKE UPPER($1) AND UPPER(type) LIKE UPPER($2) AND status = $3"
        );
        assert_eq!(
            binds,
            vec![
                CorePageFilter::Text("%资产IP%".into()),
                CorePageFilter::Text("%infra_resource_ip%".into()),
                CorePageFilter::Int(0),
            ]
        );
    }

    #[test]
    fn dict_data_dict_type_is_exact_match_not_like() {
        let mut p = params();
        p.dict_type = Some("infra_resource_ip_type".into());
        p.label = Some("  NAT  ".into());
        let (sql, binds) = core_page_filters("dict_data", &p, 1);
        assert_eq!(sql, " AND UPPER(label) LIKE UPPER($1) AND dict_type = $2");
        assert_eq!(
            binds,
            vec![
                CorePageFilter::Text("%NAT%".into()),
                CorePageFilter::Text("infra_resource_ip_type".into()),
            ]
        );
    }

    #[test]
    fn blank_values_and_absent_filters_produce_no_predicates() {
        let mut p = params();
        p.name = Some("   ".into());
        p.status = Some(0);
        let (sql, binds) = core_page_filters("dict_type", &p, 1);
        assert_eq!(sql, " AND status = $1");
        assert_eq!(binds, vec![CorePageFilter::Int(0)]);

        let (empty_sql, empty_binds) = core_page_filters("dict_data", &params(), 1);
        assert!(empty_sql.is_empty());
        assert!(empty_binds.is_empty());
    }

    #[test]
    fn other_kinds_keep_legacy_no_filter_behavior() {
        let mut p = params();
        p.name = Some("whatever".into());
        p.status = Some(1);
        let (sql, binds) = core_page_filters("menu", &p, 1);
        assert!(sql.is_empty());
        assert!(binds.is_empty());
    }

    #[test]
    fn placeholder_indexes_shift_with_scoped_base() {
        let mut p = params();
        p.status = Some(1);
        let (sql, binds) = core_page_filters("dict_type", &p, 2);
        assert_eq!(sql, " AND status = $2");
        assert_eq!(binds, vec![CorePageFilter::Int(1)]);
    }

    #[test]
    fn select_sql_places_predicates_before_limit() {
        let sql = core_select_sql("dict_type", true, " AND status = $1", 1).expect("dict_type sql");
        assert!(sql.contains("WHERE deleted=0 AND status = $1 ORDER BY id DESC LIMIT $2 OFFSET $3"));
        let unscoped_list = core_select_sql("dict_data", false, "", 0).expect("dict_data sql");
        assert!(!unscoped_list.contains("LIMIT"));
    }
}
