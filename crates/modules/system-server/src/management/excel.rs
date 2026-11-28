use std::io::Cursor;

use axum::{
    Json,
    extract::{Multipart, State},
    response::Response,
};
use calamine::{Data, Reader, open_workbook_auto_from_rs};
use rustset_framework_common::ApiResponse;
use rustset_framework_common::excel::{
    ExportSpec, snake_object_to_camel, workbook_response,
};
use rustset_framework_security::CurrentUser;
use rustset_framework_web::AppError;
use serde_json::{Value, json};
use sqlx::Row;

use crate::{SystemState, management::shared::require};

type ImportResult = Json<ApiResponse<Value>>;

const USER_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("username", "用户名"),
    ("nickname", "用户昵称"),
    ("password", "密码"),
    ("deptPath", "部门路径，如 深圳总公司/研发部门"),
    ("email", "邮箱"),
    ("mobile", "手机号"),
    ("sex", "性别"),
    ("postIds", "岗位编号，逗号分隔"),
    ("roleCodes", "角色标识，逗号分隔"),
    ("status", "状态"),
    ("remark", "备注"),
];

/// 部门导入：按「部门路径」定位（同 Linux 绝对路径语义：同一路径唯一），
/// 路径中缺失的上级自动创建（mkdir -p），末段为部门名称。
const DEPT_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("path", "部门路径"),
    ("sort", "排序"),
    ("phone", "手机号"),
    ("email", "邮箱"),
    ("status", "状态"),
];

/// 角色导入：按「角色标识」定位（租户内唯一键，同工单 code 语义）。
/// 部门列均为路径（与部门导出闭环）：挂载部门路径 → dept_id（0084 挂载），
/// 数据权限部门路径（逗号分隔）→ data_scope_dept_ids，且 dataScope 留空
/// 时提供路径自动置 2（自定义部门）。
const ROLE_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("name", "角色名称"),
    ("code", "角色标识"),
    ("mountDeptPath", "挂载部门路径"),
    ("dataScope", "数据范围 1-5"),
    ("dataScopeDeptPaths", "数据权限部门路径，逗号分隔"),
    ("sort", "排序"),
    ("status", "状态"),
    ("remark", "备注"),
];

pub async fn user_export(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Response, AppError> {
    require(&user, "system:user:export")?;
    let tenant_id = current_tenant_id(&user)?;
    let rows = super::data_scope::visible_user_values(&state.pool, &user, tenant_id).await?;
    workbook_response(
        "system-user.xlsx",
        "用户",
        &[
            ("id", "编号"),
            ("username", "用户名"),
            ("nickname", "昵称"),
            ("deptId", "部门编号"),
            ("deptName", "部门"),
            ("email", "邮箱"),
            ("mobile", "手机号"),
            ("sex", "性别"),
            ("status", "状态"),
            ("remark", "备注"),
            ("createTime", "创建时间"),
        ],
        &rows,
    )
    .map_err(AppError::internal)
}

pub async fn user_import_template() -> Result<Response, AppError> {
    workbook_response(
        "system-user-import-template.xlsx",
        "用户导入",
        USER_IMPORT_COLUMNS,
        &[],
    )
    .map_err(AppError::internal)
}

pub async fn dept_import_template() -> Result<Response, AppError> {
    workbook_response(
        "system-dept-import-template.xlsx",
        "部门导入",
        DEPT_IMPORT_COLUMNS,
        &[],
    )
    .map_err(AppError::internal)
}

/// 部门导出：前五列与导入模板同序（部门路径/排序/手机号/邮箱/状态），
/// 导出的文件改完可以直接再导入；编号/名称/上级/负责人/创建时间列附后，
/// 导入解析按列序读取，多出的尾列被忽略。
pub async fn dept_export(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Response, AppError> {
    require(&user, "system:dept:export")?;
    // 只导本租户 + 租户 0（页面新建的历史行），与导入的定位范围对称；
    // 导出其他租户的部门再导入会被当成缺失而重复创建。
    let rows = sqlx::query(
        "SELECT d.id, d.name, d.parent_id, d.sort, d.phone, d.email, d.status, d.create_time,
                u.nickname AS leader
         FROM system_dept d
         LEFT JOIN system_users u ON u.id = d.leader_user_id AND u.deleted = 0
         WHERE d.deleted = 0 AND d.tenant_id IN ($1, 0)
         ORDER BY d.sort, d.id",
    )
    .bind(current_tenant_id(&user)?)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read departments"))?;
    // id -> (name, parent_id)，用于拼绝对路径。
    let mut by_id = std::collections::HashMap::new();
    for row in &rows {
        by_id.insert(
            row.get::<i64, _>("id"),
            (row.get::<String, _>("name"), row.get::<i64, _>("parent_id")),
        );
    }
    let rows: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "path": dept_path(&by_id, row.get::<i64, _>("id")),
                "sort": row.get::<i32, _>("sort"),
                "phone": row.get::<Option<String>, _>("phone").unwrap_or_default(),
                "email": row.get::<Option<String>, _>("email").unwrap_or_default(),
                "status": row.get::<i16, _>("status"),
                "id": row.get::<i64, _>("id"),
                "name": row.get::<String, _>("name"),
                "parentId": row.get::<i64, _>("parent_id"),
                "leader": row.get::<Option<String>, _>("leader").unwrap_or_default(),
                "createTime": row
                    .get::<chrono::NaiveDateTime, _>("create_time")
                    .to_string(),
            })
        })
        .collect();
    workbook_response(
        "system-dept.xlsx",
        "部门",
        &[
            ("path", "部门路径"),
            ("sort", "排序"),
            ("phone", "手机号"),
            ("email", "邮箱"),
            ("status", "状态"),
            ("id", "部门编号"),
            ("name", "部门名称"),
            ("parentId", "上级编号"),
            ("leader", "负责人"),
            ("createTime", "创建时间"),
        ],
        &rows,
    )
    .map_err(AppError::internal)
}

/// 拼部门绝对路径（根段在前，如 深圳总公司/研发部门）；深度上限防异常成环。
fn dept_path(by_id: &std::collections::HashMap<i64, (String, i64)>, id: i64) -> String {
    let mut segments: Vec<&str> = Vec::new();
    let mut cursor = id;
    for _ in 0..16 {
        let Some((name, parent)) = by_id.get(&cursor) else {
            break;
        };
        segments.push(name.as_str());
        if *parent == 0 {
            break;
        }
        cursor = *parent;
    }
    segments.reverse();
    segments.join("/")
}

/// 角色导出（专用）：部门以路径列表达——挂载部门 + 数据权限部门，
/// 与部门导出/导入闭环（编号是内部值，路径才可迁移）。
pub async fn role_export(
    user: CurrentUser,
    State(state): State<SystemState>,
) -> Result<Response, AppError> {
    require(&user, "system:role:export")?;
    let tenant_id = current_tenant_id(&user)?;
    let rows: Vec<(i64, String, String, Option<i64>, i16, Option<String>, i32, i16, Option<String>)> =
        sqlx::query_as(
            "SELECT id, name, code, dept_id, data_scope, data_scope_dept_ids, sort, status, remark
             FROM system_role WHERE deleted = 0 AND tenant_id = $1 ORDER BY sort, id",
        )
        .bind(tenant_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|_| AppError::internal("failed to export roles"))?;
    let by_id: std::collections::HashMap<i64, (String, i64)> = sqlx::query_as(
        "SELECT id, name, parent_id FROM system_dept WHERE deleted = 0",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to read departments"))?
    .into_iter()
    .collect();
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, code, dept_id, data_scope, scope_ids, sort, status, remark)| {
            let scope_paths: Vec<String> = scope_ids
                .and_then(|raw| serde_json::from_str::<Vec<i64>>(&raw).ok())
                .unwrap_or_default()
                .into_iter()
                .map(|dept| dept_path(&by_id, dept))
                .collect();
            json!({
                "id": id,
                "name": name,
                "code": code,
                "mountDeptPath": dept_path(&by_id, dept_id.unwrap_or(0)),
                "dataScope": data_scope,
                "dataScopeDeptPaths": scope_paths.join("，"),
                "sort": sort,
                "status": status,
                "remark": remark.unwrap_or_default(),
            })
        })
        .collect();
    workbook_response(
        "system-role.xlsx",
        "角色",
        &[
            ("id", "编号"),
            ("name", "角色名称"),
            ("code", "角色标识"),
            ("mountDeptPath", "挂载部门路径"),
            ("dataScope", "数据范围"),
            ("dataScopeDeptPaths", "数据权限部门路径"),
            ("sort", "排序"),
            ("status", "状态"),
            ("remark", "备注"),
        ],
        &rows,
    )
    .map_err(AppError::internal)
}

pub async fn role_import_template() -> Result<Response, AppError> {
    workbook_response(
        "system-role-import-template.xlsx",
        "角色导入",
        ROLE_IMPORT_COLUMNS,
        &[],
    )
    .map_err(AppError::internal)
}

/// 导入上传体：Excel 文件 + 是否覆盖已存在行（三个导入端点共用）。
struct ImportUpload {
    file: Option<Vec<u8>>,
    update_support: bool,
}

async fn read_import_upload(mut multipart: Multipart) -> Result<ImportUpload, AppError> {
    let mut upload = ImportUpload {
        file: None,
        update_support: false,
    };
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| AppError::bad_request("invalid multipart form"))?
    {
        match field.name().unwrap_or_default() {
            "file" => {
                upload.file = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|_| AppError::bad_request("failed to read upload file"))?
                        .to_vec(),
                );
            }
            "updateSupport" => {
                let value = field.text().await.unwrap_or_default();
                upload.update_support = value == "true" || value == "1";
            }
            _ => {}
        }
    }
    Ok(upload)
}

pub async fn user_import(
    user: CurrentUser,
    State(state): State<SystemState>,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    require(&user, "system:user:import")?;
    let tenant_id = current_tenant_id(&user)?;
    let upload = read_import_upload(multipart).await?;
    let file = upload
        .file
        .ok_or_else(|| AppError::bad_request("file is required"))?;
    let records = read_user_import_rows(&file)?;
    let mut create_usernames = Vec::new();
    let mut update_usernames = Vec::new();
    let mut failure_usernames = serde_json::Map::new();

    for record in records {
        let username = record.username.trim();
        if username.is_empty() {
            continue;
        }
        match import_one_user(
            &state,
            &user,
            tenant_id,
            &record,
            upload.update_support,
        )
        .await
        {
            Ok(ImportAction::Created) => create_usernames.push(username.to_owned()),
            Ok(ImportAction::Updated) => update_usernames.push(username.to_owned()),
            Err(error) => {
                failure_usernames.insert(username.to_owned(), json!(error));
            }
        }
    }

    Ok(Json(ApiResponse::new(json!({
        "createUsernames": create_usernames,
        "updateUsernames": update_usernames,
        "failureUsernames": failure_usernames
    }))))
}

// ==================== 部门导入（按路径定位，mkdir -p） ====================

#[derive(Debug)]
struct DeptImportRecord {
    path: String,
    sort: i32,
    phone: String,
    email: String,
    status: i16,
}

/// 拆分部门路径为段（支持半角/全角斜杠）；空段剔除，段两端去空白。
fn split_dept_path(path: &str) -> Vec<String> {
    path.split(['/', '＼', '\\', '／'])
        .map(|segment| segment.trim().to_owned())
        .filter(|segment| !segment.is_empty())
        .collect()
}

pub async fn dept_import(
    user: CurrentUser,
    State(state): State<SystemState>,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    require(&user, "system:dept:import")?;
    let tenant_id = current_tenant_id(&user)?;
    let upload = read_import_upload(multipart).await?;
    let file = upload
        .file
        .ok_or_else(|| AppError::bad_request("file is required"))?;
    let records = read_dept_import_rows(&file)?;
    let mut created_paths = Vec::new();
    let mut updated_paths = Vec::new();
    let mut failure_paths = serde_json::Map::new();

    for record in records {
        let path = record.path.trim().to_owned();
        if path.is_empty() {
            continue;
        }
        match import_one_dept(&state, &user, tenant_id, &record, upload.update_support).await {
            Ok(DeptImportAction::Created) => created_paths.push(path.clone()),
            Ok(DeptImportAction::Updated) => updated_paths.push(path.clone()),
            Err(error) => {
                failure_paths.insert(path.clone(), json!(error));
            }
        }
    }

    Ok(Json(ApiResponse::new(json!({
        "createdPaths": created_paths,
        "updatedPaths": updated_paths,
        "failurePaths": failure_paths
    }))))
}

enum DeptImportAction {
    Created,
    Updated,
}

/// 单行部门导入：路径逐段定位，缺失即建（含中间级），末段已存在按
/// updateSupport 更新或报「部门已存在」。同父级同名出现多行（路径歧义）
/// 时报错，不猜。返回该行是否落库创建了新部门。
async fn import_one_dept(
    state: &SystemState,
    user: &CurrentUser,
    tenant_id: i64,
    record: &DeptImportRecord,
    update_support: bool,
) -> Result<DeptImportAction, String> {
    let segments = split_dept_path(&record.path);
    if segments.is_empty() {
        return Err("部门路径为空".to_owned());
    }
    for segment in &segments {
        if segment.chars().count() > 30 {
            return Err(format!("路径段「{segment}」超长（部门名 ≤30 字）"));
        }
    }
    if !matches!(record.status, 0 | 1) {
        return Err("状态必须是 0（正常）或 1（停用）".to_owned());
    }

    let mut parent_id = 0i64;
    let last = segments.len() - 1;
    for (index, segment) in segments.iter().enumerate() {
        // 同父同名可能有多行（历史数据无唯一约束）：超过一行即视为歧义。
        // 定位范围 = 本租户 + 租户 0（页面新建的历史行 tenant_id 为 0），
        // 与导出的范围对称，回环导入不重复建。
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM system_dept
             WHERE name=$1 AND parent_id=$2 AND tenant_id IN ($3, 0) AND deleted=0 ORDER BY id",
        )
        .bind(segment)
        .bind(parent_id)
        .bind(tenant_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|_| "查询部门失败".to_owned())?;
        match rows.as_slice() {
            [id] => {
                parent_id = *id;
                if index == last {
                    // 叶子已存在：覆盖更新或报错（行可能属租户 0，按 id 更新）。
                    if !update_support {
                        return Err("部门已存在".to_owned());
                    }
                    sqlx::query(
                        "UPDATE system_dept
                         SET sort=$2, phone=$3, email=$4, status=$5, updater=$6, update_time=now()
                         WHERE id=$1 AND deleted=0",
                    )
                    .bind(id)
                    .bind(record.sort)
                    .bind(record.phone.trim())
                    .bind(record.email.trim())
                    .bind(record.status)
                    .bind(&user.username)
                    .execute(&state.pool)
                    .await
                    .map_err(|_| "更新部门失败".to_owned())?;
                    return Ok(DeptImportAction::Updated);
                }
            }
            [] => {
                // 缺失段：mkdir -p 语义，中间级与叶子同样创建（叶子用行内
                // 排序/联系方式，中间级用默认值），创建结果回执 createdPaths。
                let id = sqlx::query_scalar::<_, i64>(
                    "INSERT INTO system_dept
                         (id, name, parent_id, sort, phone, email, status, creator, updater, tenant_id)
                     VALUES (nextval('system_dept_seq'),$1,$2,$3,$4,$5,$6,$7,$7,$8) RETURNING id",
                )
                .bind(segment)
                .bind(parent_id)
                .bind(if index == last { record.sort } else { 0 })
                .bind(if index == last { record.phone.trim() } else { "" })
                .bind(if index == last { record.email.trim() } else { "" })
                .bind(if index == last { record.status } else { 0 })
                .bind(&user.username)
                .bind(tenant_id)
                .fetch_one(&state.pool)
                .await
                .map_err(|_| "创建部门失败".to_owned())?;
                parent_id = id;
                if index == last {
                    return Ok(DeptImportAction::Created);
                }
            }
            _ => return Err("部门路径存在歧义（同父级下同名多个）".to_owned()),
        }
    }
    unreachable!("路径至少一段，循环内必返回")
}

// ==================== 角色导入（按 code 定位） ====================

#[derive(Debug)]
struct RoleImportRecord {
    name: String,
    code: String,
    mount_dept_path: String,
    data_scope: Option<i16>,
    data_scope_paths: Vec<String>,
    sort: i32,
    status: i16,
    remark: String,
}

pub async fn role_import(
    user: CurrentUser,
    State(state): State<SystemState>,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    require(&user, "system:role:import")?;
    let tenant_id = current_tenant_id(&user)?;
    let upload = read_import_upload(multipart).await?;
    let file = upload
        .file
        .ok_or_else(|| AppError::bad_request("file is required"))?;
    let records = read_role_import_rows(&file)?;
    let mut create_codes = Vec::new();
    let mut update_codes = Vec::new();
    let mut failure_codes = serde_json::Map::new();

    for record in records {
        let code = record.code.trim().to_owned();
        if code.is_empty() {
            continue;
        }
        match import_one_role(&state, &user, tenant_id, &record, upload.update_support).await {
            Ok(ImportAction::Created) => create_codes.push(code),
            Ok(ImportAction::Updated) => update_codes.push(code),
            Err(error) => {
                failure_codes.insert(code, json!(error));
            }
        }
    }

    Ok(Json(ApiResponse::new(json!({
        "createCodes": create_codes,
        "updateCodes": update_codes,
        "failureCodes": failure_codes
    }))))
}

/// 单行角色导入：按 (租户, code) 定位；type 固定 2（自定义角色），系统
/// 内置角色（type=1，如 super_admin）可被更新名称/状态，但不会被误建。
async fn import_one_role(
    state: &SystemState,
    user: &CurrentUser,
    tenant_id: i64,
    record: &RoleImportRecord,
    update_support: bool,
) -> Result<ImportAction, String> {
    let name = record.name.trim();
    let code = record.code.trim();
    if name.is_empty() || name.chars().count() > 30 {
        return Err("角色名称需要 1-30 个字符".to_owned());
    }
    if code.chars().count() > 100 {
        return Err("角色标识超长（≤100 字符）".to_owned());
    }
    if !matches!(record.status, 0 | 1) {
        return Err("状态必须是 0（开启）或 1（关闭）".to_owned());
    }
    // 部门均以路径表达（与部门导出闭环）：挂载部门 → dept_id（0084 挂载）；
    // 数据权限部门路径 → data_scope_dept_ids，dataScope 留空时提供路径自动置 2。
    let dept_id = if record.mount_dept_path.trim().is_empty() {
        None
    } else {
        Some(
            resolve_dept_path_id(&state.pool, tenant_id, &record.mount_dept_path)
                .await?,
        )
    };
    let data_scope = match record.data_scope {
        Some(value) => {
            if !(1..=5).contains(&value) {
                return Err("数据范围必须是 1-5".to_owned());
            }
            value
        }
        None if !record.data_scope_paths.is_empty() => 2,
        None => 1,
    };
    let data_scope_dept_ids = if record.data_scope_paths.is_empty() {
        "[]".to_owned()
    } else {
        let mut ids = Vec::with_capacity(record.data_scope_paths.len());
        for path in &record.data_scope_paths {
            ids.push(resolve_dept_path_id(&state.pool, tenant_id, path).await?);
        }
        json!(ids).to_string()
    };
    let existing: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM system_role WHERE code=$1 AND tenant_id=$2 AND deleted=0 ORDER BY id",
    )
    .bind(code)
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| "查询角色失败".to_owned())?;
    match existing.as_slice() {
        [id] => {
            if !update_support {
                return Err("角色已存在".to_owned());
            }
            sqlx::query(
                "UPDATE system_role
                 SET name=$2, sort=$3, data_scope=$4, data_scope_dept_ids=$5,
                     dept_id=$6, status=$7, remark=$8, updater=$9, update_time=now()
                 WHERE id=$1 AND tenant_id=$10 AND deleted=0",
            )
            .bind(id)
            .bind(name)
            .bind(record.sort)
            .bind(data_scope)
            .bind(&data_scope_dept_ids)
            .bind(dept_id)
            .bind(record.status)
            .bind(record.remark.trim())
            .bind(&user.username)
            .bind(tenant_id)
            .execute(&state.pool)
            .await
            .map_err(|_| "更新角色失败".to_owned())?;
            Ok(ImportAction::Updated)
        }
        [] => {
            sqlx::query(
                "INSERT INTO system_role
                     (id, name, code, sort, data_scope, data_scope_dept_ids, dept_id,
                      status, type, remark, creator, updater, tenant_id)
                 VALUES (nextval('system_role_seq'),$1,$2,$3,$4,$5,$6,$7,2,$8,$9,$9,$10)",
            )
            .bind(name)
            .bind(code)
            .bind(record.sort)
            .bind(data_scope)
            .bind(&data_scope_dept_ids)
            .bind(dept_id)
            .bind(record.status)
            .bind(record.remark.trim())
            .bind(&user.username)
            .bind(tenant_id)
            .execute(&state.pool)
            .await
            .map_err(|_| "创建角色失败".to_owned())?;
            Ok(ImportAction::Created)
        }
        _ => Err("角色标识重复，无法唯一定位".to_owned()),
    }
}

macro_rules! export_handler {
    ($name:ident, $kind:literal) => {
        pub async fn $name(
            user: CurrentUser,
            State(state): State<SystemState>,
        ) -> Result<Response, AppError> {
            export_kind(user, state, $kind).await
        }
    };
}

export_handler!(post_export, "post");
export_handler!(dict_type_export, "dict_type");
export_handler!(dict_data_export, "dict_data");
export_handler!(tenant_export, "tenant");
export_handler!(operate_log_export, "operate_log");
export_handler!(login_log_export, "login_log");
export_handler!(notify_template_export, "notify_template");
export_handler!(mail_log_export, "mail_log");
export_handler!(sms_channel_export, "sms_channel");
export_handler!(sms_template_export, "sms_template");
export_handler!(sms_log_export, "sms_log");

async fn export_kind(
    user: CurrentUser,
    state: SystemState,
    kind: &str,
) -> Result<Response, AppError> {
    let spec = export_spec(kind).ok_or_else(|| AppError::bad_request("unsupported export kind"))?;
    if let Some(permission) = spec.permission {
        require(&user, permission)?;
    }
    let rows = if spec.tenant_scoped {
        sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(t) FROM {} t WHERE deleted=0 AND tenant_id=$1 ORDER BY id DESC LIMIT 10000",
            spec.table
        )))
        .bind(current_tenant_id(&user)?)
        .fetch_all(&state.pool)
        .await
    } else {
        sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(t) FROM {} t WHERE deleted=0 ORDER BY id DESC LIMIT 10000",
            spec.table
        )))
        .fetch_all(&state.pool)
        .await
    }
    .map_err(|_| AppError::internal("failed to export records"))?;
    let rows: Vec<Value> = rows.into_iter().map(snake_object_to_camel).collect();
    workbook_response(spec.filename, spec.sheet_name, spec.columns, &rows)
        .map_err(AppError::internal)
}

fn export_spec(kind: &str) -> Option<ExportSpec> {
    let spec = match kind {
        // "role" 已改为专用导出（role_export）：部门以路径列表达，与导入闭环。
        "post" => ExportSpec {
            table: "system_post",
            filename: "system-post.xlsx",
            sheet_name: "岗位",
            permission: Some("system:post:export"),
            tenant_scoped: true,
            columns: &[
                ("id", "编号"),
                ("name", "岗位名称"),
                ("code", "岗位编码"),
                ("sort", "排序"),
                ("status", "状态"),
                ("remark", "备注"),
                ("createTime", "创建时间"),
            ],
        },
        "dict_type" => ExportSpec {
            table: "system_dict_type",
            filename: "system-dict-type.xlsx",
            sheet_name: "字典类型",
            permission: Some("system:dict:export"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("name", "字典名称"),
                ("type", "字典类型"),
                ("status", "状态"),
                ("remark", "备注"),
                ("createTime", "创建时间"),
            ],
        },
        "dict_data" => ExportSpec {
            table: "system_dict_data",
            filename: "system-dict-data.xlsx",
            sheet_name: "字典数据",
            permission: Some("system:dict:export"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("sort", "排序"),
                ("label", "标签"),
                ("value", "键值"),
                ("dictType", "字典类型"),
                ("status", "状态"),
                ("createTime", "创建时间"),
            ],
        },
        "tenant" => ExportSpec {
            table: "system_tenant",
            filename: "system-tenant.xlsx",
            sheet_name: "租户",
            permission: Some("system:tenant:export"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("name", "租户名"),
                ("contactName", "联系人"),
                ("contactMobile", "联系电话"),
                ("status", "状态"),
                ("packageId", "套餐"),
                ("expireTime", "过期时间"),
                ("accountCount", "账号额度"),
                ("createTime", "创建时间"),
            ],
        },
        "operate_log" => ExportSpec {
            table: "system_operate_log",
            filename: "system-operate-log.xlsx",
            sheet_name: "操作日志",
            permission: Some("system:operate-log:export"),
            tenant_scoped: true,
            columns: &[
                ("id", "编号"),
                ("traceId", "链路编号"),
                ("userId", "用户编号"),
                ("type", "类型"),
                ("subType", "子类型"),
                ("action", "操作"),
                ("success", "是否成功"),
                ("createTime", "创建时间"),
            ],
        },
        "login_log" => ExportSpec {
            table: "system_login_log",
            filename: "system-login-log.xlsx",
            sheet_name: "登录日志",
            permission: Some("system:login-log:export"),
            tenant_scoped: true,
            columns: &[
                ("id", "编号"),
                ("username", "用户名"),
                ("logType", "日志类型"),
                ("result", "结果"),
                ("userIp", "用户 IP"),
                ("userAgent", "User-Agent"),
                ("createTime", "创建时间"),
            ],
        },
        "notify_template" => ExportSpec {
            table: "system_notify_template",
            filename: "system-notify-template.xlsx",
            sheet_name: "站内信模板",
            permission: Some("system:notify-template:export"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("name", "模板名称"),
                ("code", "模板编码"),
                ("nickname", "发送人"),
                ("content", "内容"),
                ("type", "类型"),
                ("status", "状态"),
                ("createTime", "创建时间"),
            ],
        },
        "mail_log" => ExportSpec {
            table: "system_mail_log",
            filename: "system-mail-log.xlsx",
            sheet_name: "邮件日志",
            permission: Some("system:mail-log:query"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("toMails", "收件人"),
                ("templateTitle", "主题"),
                ("sendStatus", "发送状态"),
                ("createTime", "创建时间"),
            ],
        },
        "sms_channel" => ExportSpec {
            table: "system_sms_channel",
            filename: "system-sms-channel.xlsx",
            sheet_name: "短信渠道",
            permission: Some("system:sms-channel:query"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("signature", "签名"),
                ("code", "编码"),
                ("status", "状态"),
                ("createTime", "创建时间"),
            ],
        },
        "sms_template" => ExportSpec {
            table: "system_sms_template",
            filename: "system-sms-template.xlsx",
            sheet_name: "短信模板",
            permission: Some("system:sms-template:export"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("name", "模板名称"),
                ("code", "编码"),
                ("content", "内容"),
                ("status", "状态"),
                ("createTime", "创建时间"),
            ],
        },
        "sms_log" => ExportSpec {
            table: "system_sms_log",
            filename: "system-sms-log.xlsx",
            sheet_name: "短信日志",
            permission: Some("system:sms-log:export"),
            tenant_scoped: false,
            columns: &[
                ("id", "编号"),
                ("mobile", "手机号"),
                ("templateCode", "模板编码"),
                ("sendStatus", "发送状态"),
                ("createTime", "创建时间"),
            ],
        },
        _ => return None,
    };
    Some(spec)
}

#[derive(Debug, Clone)]
struct UserImportRecord {
    username: String,
    nickname: String,
    password: String,
    /// 部门路径（如 深圳总公司/研发部门）：部门的唯一定位方式——编号是
    /// 内部值、部门名会重复，路径与部门导入导出闭环。留空 = 更新时保留
    /// 原部门。
    dept_path: String,
    email: String,
    mobile: String,
    sex: i16,
    post_ids: Vec<i64>,
    /// 角色标识（逗号分隔）：留空 = 更新时保留原角色（不清洗）。
    role_codes: Vec<String>,
    status: i16,
    remark: String,
}

enum ImportAction {
    Created,
    Updated,
}

/// 只读解析部门路径为叶子部门 id（用户导入用，不建部门）。
async fn resolve_dept_path_id(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    path: &str,
) -> Result<i64, String> {
    let segments = split_dept_path(path);
    if segments.is_empty() {
        return Err("部门路径为空".to_owned());
    }
    let mut parent_id = 0i64;
    for segment in &segments {
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM system_dept
             WHERE name=$1 AND parent_id=$2 AND tenant_id IN ($3, 0) AND deleted=0 ORDER BY id",
        )
        .bind(segment)
        .bind(parent_id)
        .bind(tenant_id)
        .fetch_all(pool)
        .await
        .map_err(|_| "查询部门失败".to_owned())?;
        match rows.as_slice() {
            [id] => parent_id = *id,
            [] => return Err(format!("部门路径不存在：{path}")),
            _ => return Err(format!("部门路径存在歧义：{path}")),
        }
    }
    Ok(parent_id)
}

/// 按角色标识解析 id 列表（用户导入用）；未命中的标识整体报错。
async fn resolve_role_ids_by_codes(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    codes: &[String],
) -> Result<Vec<i64>, String> {
    let mut ids = Vec::with_capacity(codes.len());
    for code in codes {
        let id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM system_role WHERE code=$1 AND tenant_id=$2 AND deleted=0 LIMIT 1",
        )
        .bind(code)
        .bind(tenant_id)
        .fetch_optional(pool)
        .await
        .map_err(|_| "查询角色失败".to_owned())?;
        ids.push(id.ok_or_else(|| format!("角色标识不存在：{code}"))?);
    }
    Ok(ids)
}

async fn import_one_user(
    state: &SystemState,
    user: &CurrentUser,
    tenant_id: i64,
    record: &UserImportRecord,
    update_support: bool,
) -> Result<ImportAction, String> {
    // 部门定位：路径是唯一定位方式（编号是内部值，部门名会重复）。
    // 留空 = 更新时保留原部门。
    let dept_id = if record.dept_path.trim().is_empty() {
        None
    } else {
        Some(
            resolve_dept_path_id(&state.pool, tenant_id, &record.dept_path)
                .await?,
        )
    };
    // 角色定位：标识解析；留空 = 更新时保留原角色（replace_roles 空数组
    // 即清空全部角色，历史版本会误清洗）。
    let role_ids = if record.role_codes.is_empty() {
        None
    } else {
        Some(resolve_role_ids_by_codes(&state.pool, tenant_id, &record.role_codes).await?)
    };
    let existing_id = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM system_users WHERE username=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(&record.username)
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| "查询用户失败".to_owned())?;

    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| "开启事务失败".to_owned())?;
    if let Some(id) = existing_id {
        if !update_support {
            return Err("用户已存在".to_owned());
        }
        // 部门留空保留原值。
        let existing_dept: Option<i64> = sqlx::query_scalar(
            "SELECT dept_id FROM system_users WHERE id=$1 AND tenant_id=$2 AND deleted=0",
        )
        .bind(id)
        .bind(tenant_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| "查询用户失败".to_owned())?;
        sqlx::query(
            "UPDATE system_users
             SET nickname=$2, remark=$3, dept_id=$4, email=$5, mobile=$6,
                 sex=$7, status=$8, updater=$9, update_time=now()
             WHERE id=$1 AND tenant_id=$10 AND deleted=0",
        )
        .bind(id)
        .bind(&record.nickname)
        .bind(&record.remark)
        .bind(dept_id.or(existing_dept))
        .bind(&record.email)
        .bind(&record.mobile)
        .bind(record.sex)
        .bind(record.status)
        .bind(&user.username)
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "更新用户失败".to_owned())?;
        // 岗位/角色留空保留原值；提供即整组替换。
        if !record.post_ids.is_empty() {
            super::user_relations::replace_posts(
                &mut tx,
                id,
                &record.post_ids,
                &user.username,
                tenant_id,
            )
            .await
            .map_err(|_| "岗位不存在".to_owned())?;
        }
        if let Some(role_ids) = &role_ids {
            super::user_relations::replace_roles(
                &mut tx,
                Some(&user),
                id,
                role_ids,
                tenant_id,
            )
            .await
            .map_err(|error| error.to_string())?;
        }
        tx.commit().await.map_err(|_| "提交事务失败".to_owned())?;
        return Ok(ImportAction::Updated);
    }

    let password = if record.password.is_empty() {
        "Admin#123456"
    } else {
        &record.password
    };
    let password_hash = state
        .passwords
        .hash(password)
        .map_err(|_| "密码格式不合法".to_owned())?;
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO system_users
         (id, username, password, nickname, remark, dept_id, email, mobile, sex, avatar,
          status, creator, create_time, updater, update_time, deleted, tenant_id)
         VALUES (nextval('system_users_seq'), $1, $2, $3, $4, $5, $6, $7, $8, '',
                 $9, $10, now(), $10, now(), 0, $11)
         RETURNING id",
    )
    .bind(&record.username)
    .bind(password_hash)
    .bind(&record.nickname)
    .bind(&record.remark)
    .bind(dept_id)
    .bind(&record.email)
    .bind(&record.mobile)
    .bind(record.sex)
    .bind(record.status)
    .bind(&user.username)
    .bind(tenant_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| "创建用户失败".to_owned())?;
    sqlx::query("UPDATE system_users SET identity_uuid = $2 WHERE id = $1")
        .bind(id)
        .bind(crate::infrastructure::identity_uuid_for(id))
        .execute(&mut *tx)
        .await
        .map_err(|_| "分配用户标识失败".to_owned())?;
    super::user_relations::replace_posts(&mut tx, id, &record.post_ids, &user.username, tenant_id)
        .await
        .map_err(|_| "岗位不存在".to_owned())?;
    if let Some(role_ids) = &role_ids {
        super::user_relations::replace_roles(&mut tx, Some(&user), id, role_ids, tenant_id)
            .await
            .map_err(|error| error.to_string())?;
    }
    tx.commit().await.map_err(|_| "提交事务失败".to_owned())?;
    Ok(ImportAction::Created)
}

fn read_user_import_rows(bytes: &[u8]) -> Result<Vec<UserImportRecord>, AppError> {
    let cursor = Cursor::new(bytes.to_vec());
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|_| AppError::bad_request("invalid excel file"))?;
    let sheet = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| AppError::bad_request("excel has no sheets"))?;
    let range = workbook
        .worksheet_range(&sheet)
        .map_err(|_| AppError::bad_request("failed to read excel sheet"))?;
    Ok(range
        .rows()
        .skip(1)
        .map(|row| UserImportRecord {
            username: cell_string(row.first()),
            nickname: cell_string(row.get(1)),
            password: cell_string(row.get(2)),
            dept_path: cell_string(row.get(3)),
            email: cell_string(row.get(4)),
            mobile: cell_string(row.get(5)),
            sex: cell_i64(row.get(6)).unwrap_or(1) as i16,
            post_ids: split_ids(&cell_string(row.get(7))),
            role_codes: split_codes(&cell_string(row.get(8))),
            status: cell_i64(row.get(9)).unwrap_or(0) as i16,
            remark: cell_string(row.get(10)),
        })
        .collect())
}

fn read_dept_import_rows(bytes: &[u8]) -> Result<Vec<DeptImportRecord>, AppError> {
    let cursor = Cursor::new(bytes.to_vec());
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|_| AppError::bad_request("invalid excel file"))?;
    let sheet = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| AppError::bad_request("excel has no sheets"))?;
    let range = workbook
        .worksheet_range(&sheet)
        .map_err(|_| AppError::bad_request("failed to read excel sheet"))?;
    Ok(range
        .rows()
        .skip(1)
        .map(|row| DeptImportRecord {
            path: cell_string(row.first()),
            sort: cell_i64(row.get(1)).unwrap_or(0) as i32,
            phone: cell_string(row.get(2)),
            email: cell_string(row.get(3)),
            status: cell_i64(row.get(4)).unwrap_or(0) as i16,
        })
        .collect())
}

fn read_role_import_rows(bytes: &[u8]) -> Result<Vec<RoleImportRecord>, AppError> {
    let cursor = Cursor::new(bytes.to_vec());
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|_| AppError::bad_request("invalid excel file"))?;
    let sheet = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| AppError::bad_request("excel has no sheets"))?;
    let range = workbook
        .worksheet_range(&sheet)
        .map_err(|_| AppError::bad_request("failed to read excel sheet"))?;
    Ok(range
        .rows()
        .skip(1)
        .map(|row| RoleImportRecord {
            name: cell_string(row.first()),
            code: cell_string(row.get(1)),
            mount_dept_path: cell_string(row.get(2)),
            data_scope: cell_i64(row.get(3)).map(|value| value as i16),
            data_scope_paths: split_codes(&cell_string(row.get(4))),
            sort: cell_i64(row.get(5)).unwrap_or(0) as i32,
            status: cell_i64(row.get(6)).unwrap_or(0) as i16,
            remark: cell_string(row.get(7)),
        })
        .collect())
}

fn cell_string(cell: Option<&Data>) -> String {
    match cell {
        Some(Data::String(value)) => value.trim().to_owned(),
        Some(Data::Int(value)) => value.to_string(),
        Some(Data::Float(value)) if value.fract() == 0.0 => (*value as i64).to_string(),
        Some(Data::Float(value)) => value.to_string(),
        Some(Data::Bool(value)) => value.to_string(),
        Some(Data::DateTimeIso(value)) | Some(Data::DurationIso(value)) => value.clone(),
        Some(Data::DateTime(value)) => value.to_string(),
        Some(Data::Error(value)) => value.to_string(),
        Some(Data::Empty) | None => String::new(),
    }
}

fn cell_i64(cell: Option<&Data>) -> Option<i64> {
    match cell {
        Some(Data::Int(value)) => Some(*value),
        Some(Data::Float(value)) => Some(*value as i64),
        _ => cell_string(cell).parse::<i64>().ok(),
    }
}

fn split_ids(value: &str) -> Vec<i64> {
    value
        .split(',')
        .filter_map(|value| value.trim().parse::<i64>().ok())
        .collect()
}

/// 逗号（半/全角）分隔的非空字符串列表（角色标识用）。
fn split_codes(value: &str) -> Vec<String> {
    value
        .split([',', '，'])
        .map(|code| code.trim().to_owned())
        .filter(|code| !code.is_empty())
        .collect()
}

fn current_tenant_id(user: &CurrentUser) -> Result<i64, AppError> {
    user.tenant_id
        .as_deref()
        .and_then(|id| id.parse::<i64>().ok())
        .ok_or_else(|| AppError::bad_request("tenant is required"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_dept_path_handles_separators_and_blanks() {
        assert_eq!(
            split_dept_path("深圳总公司/研发部门"),
            vec!["深圳总公司".to_owned(), "研发部门".to_owned()]
        );
        // 一级部门：路径即名称。
        assert_eq!(split_dept_path("总部"), vec!["总部".to_owned()]);
        // 全角斜杠、反斜杠与多余空白/空段都容忍。
        assert_eq!(
            split_dept_path(" 深圳总公司 ／ 研发部门 // 测试一组 "),
            vec![
                "深圳总公司".to_owned(),
                "研发部门".to_owned(),
                "测试一组".to_owned()
            ]
        );
        assert!(split_dept_path("///").is_empty());
        assert!(split_dept_path("").is_empty());
    }

    #[test]
    fn split_codes_splits_both_commas_and_drops_empties() {
        assert_eq!(
            split_codes("common, admin，test"),
            vec!["common".to_owned(), "admin".to_owned(), "test".to_owned()]
        );
        assert!(split_codes("").is_empty());
        assert!(split_codes("，,").is_empty());
    }
}
