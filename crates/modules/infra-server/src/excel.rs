use std::collections::HashMap;

use axum::{
    extract::{Multipart, State},
    response::Response,
    Json,
};
use calamine::{Data, Reader, open_workbook_auto_from_rs};
use rustset_framework_common::ApiResponse;
use rustset_framework_common::excel::{
    ExportSpec, snake_object_to_camel, workbook_response,
};
use rustset_framework_security::CurrentUser;
use rustset_framework_tenant::TenantContext;
use rustset_framework_web::AppError;
use serde_json::{Value, json};

use crate::InfraState;

macro_rules! export_handler {
    ($name:ident, $kind:literal) => {
        pub async fn $name(State(state): State<InfraState>) -> Result<Response, AppError> {
            export_kind(state, $kind).await
        }
    };
}

export_handler!(config_export, "config");
export_handler!(job_export, "job");
export_handler!(job_log_export, "job_log");
export_handler!(api_access_log_export, "api_access_log");
export_handler!(api_error_log_export, "api_error_log");

async fn export_kind(state: InfraState, kind: &str) -> Result<Response, AppError> {
    let spec = export_spec(kind).ok_or_else(|| AppError::bad_request("unsupported export kind"))?;
    let rows = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(format!(
        "SELECT to_jsonb(t) FROM {} t WHERE deleted=0 ORDER BY id DESC LIMIT 10000",
        spec.table
    )))
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to export records"))?;
    let rows = rows
        .into_iter()
        .map(snake_object_to_camel)
        .collect::<Vec<_>>();
    workbook_response(spec.filename, spec.sheet_name, spec.columns, &rows)
        .map_err(AppError::internal)
}

fn export_spec(kind: &str) -> Option<ExportSpec> {
    let spec = match kind {
        "config" => ExportSpec {
            permission: None,
            table: "infra_config",
            tenant_scoped: false,
            filename: "infra-config.xlsx",
            sheet_name: "参数配置",
            columns: &[
                ("id", "编号"),
                ("category", "分类"),
                ("type", "类型"),
                ("name", "参数名称"),
                ("configKey", "参数键名"),
                ("value", "参数键值"),
                ("visible", "是否可见"),
                ("remark", "备注"),
                ("createTime", "创建时间"),
            ],
        },
        "job" => ExportSpec {
            permission: None,
            table: "infra_job",
            tenant_scoped: false,
            filename: "infra-job.xlsx",
            sheet_name: "定时任务",
            columns: &[
                ("id", "编号"),
                ("name", "任务名称"),
                ("status", "状态"),
                ("handlerName", "处理器"),
                ("handlerParam", "处理参数"),
                ("cronExpression", "Cron 表达式"),
                ("retryCount", "重试次数"),
                ("retryInterval", "重试间隔"),
                ("monitorTimeout", "监控超时"),
                ("createTime", "创建时间"),
            ],
        },
        "job_log" => ExportSpec {
            permission: None,
            table: "infra_job_log",
            tenant_scoped: false,
            filename: "infra-job-log.xlsx",
            sheet_name: "任务日志",
            columns: &[
                ("id", "编号"),
                ("jobId", "任务编号"),
                ("handlerName", "处理器"),
                ("handlerParam", "处理参数"),
                ("executeIndex", "执行次数"),
                ("beginTime", "开始时间"),
                ("endTime", "结束时间"),
                ("duration", "执行时长"),
                ("status", "状态"),
                ("result", "结果"),
                ("createTime", "创建时间"),
            ],
        },
        "api_access_log" => ExportSpec {
            permission: None,
            table: "infra_api_access_log",
            tenant_scoped: false,
            filename: "infra-api-access-log.xlsx",
            sheet_name: "API 访问日志",
            columns: &[
                ("id", "编号"),
                ("traceId", "链路编号"),
                ("userId", "用户编号"),
                ("applicationName", "应用名"),
                ("requestMethod", "请求方法"),
                ("requestUrl", "请求地址"),
                ("userIp", "用户 IP"),
                ("operateModule", "操作模块"),
                ("operateName", "操作名"),
                ("duration", "耗时"),
                ("resultCode", "结果码"),
                ("resultMsg", "结果消息"),
                ("createTime", "创建时间"),
            ],
        },
        "api_error_log" => ExportSpec {
            permission: None,
            table: "infra_api_error_log",
            tenant_scoped: false,
            filename: "infra-api-error-log.xlsx",
            sheet_name: "API 错误日志",
            columns: &[
                ("id", "编号"),
                ("traceId", "链路编号"),
                ("userId", "用户编号"),
                ("applicationName", "应用名"),
                ("requestMethod", "请求方法"),
                ("requestUrl", "请求地址"),
                ("userIp", "用户 IP"),
                ("exceptionTime", "异常时间"),
                ("exceptionName", "异常名"),
                ("exceptionMessage", "异常消息"),
                ("processStatus", "处理状态"),
                ("processTime", "处理时间"),
                ("createTime", "创建时间"),
            ],
        },
        _ => return None,
    };
    Some(spec)
}

// ==================== 资产台账导入导出（云/物理/终端/业务应用，0087） ====================
//
// 导出：租户隔离，部门路径/机房/负责人等关联信息 join 或 Rust 侧拼装，
// 「部门路径」列与导入闭环（路径同 Linux 绝对路径语义，见部门导入）。
// 导入语义：
//   终端   —— 按 MAC upsert（分配 IP 与 VLAN 地址池绑定，导入不触碰）；
//   云/物理 —— 仅新增（无自然唯一键，同名行报错回执，不静默覆盖）；
//   业务应用 —— 按名称 upsert（名称是工单/台账的既有关联键）。
// 部门解析：部门路径唯一命中才绑定（重名/未命中该行失败回执，不猜）。

type ImportResult = Json<ApiResponse<Value>>;

async fn read_import_file(mut multipart: Multipart) -> Result<Vec<u8>, AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| AppError::bad_request("invalid multipart form"))?
    {
        if field.name().unwrap_or_default() == "file" {
            return Ok(field
                .bytes()
                .await
                .map_err(|_| AppError::bad_request("failed to read upload file"))?
                .to_vec());
        }
    }
    Err(AppError::bad_request("file is required"))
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

/// 读导入表：首个工作表、跳过表头，全部单元格转字符串。
fn read_import_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, AppError> {
    let cursor = std::io::Cursor::new(bytes.to_vec());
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
        .map(|row| row.iter().map(|cell| cell_string(Some(cell))).collect::<Vec<_>>())
        .collect())
}

async fn dept_edges(
    pool: &sqlx::PgPool,
    tenant_id: i64,
) -> Result<HashMap<i64, (String, i64)>, AppError> {
    let rows: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT id, name, parent_id FROM system_dept
         WHERE deleted = 0 AND tenant_id IN ($1, 0)",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("failed to read departments"))?;
    Ok(rows.into_iter().map(|(id, name, parent)| (id, (name, parent))).collect())
}

/// dept_id → 绝对路径（根段在前）；未绑定为空串。
async fn dept_path_for(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    dept_id: Option<i64>,
) -> Result<String, AppError> {
    let Some(id) = dept_id else {
        return Ok(String::new());
    };
    let map = dept_edges(pool, tenant_id).await?;
    let mut segments: Vec<&str> = Vec::new();
    let mut cursor = id;
    for _ in 0..16 {
        let Some((name, parent)) = map.get(&cursor) else {
            break;
        };
        segments.push(name.as_str());
        if *parent == 0 {
            break;
        }
        cursor = *parent;
    }
    segments.reverse();
    Ok(segments.join("/"))
}

/// 部门路径 → 叶子部门 id：逐段唯一命中；重名/未命中返回 None（该行失败
/// 回执，不猜）。
async fn resolve_dept_path_id(
    pool: &sqlx::PgPool,
    tenant_id: i64,
    path: &str,
) -> Result<Option<i64>, AppError> {
    let mut parent_id = 0i64;
    for segment in path.split(['/', '／', '\\']).map(str::trim).filter(|s| !s.is_empty()) {
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT id FROM system_dept
             WHERE name=$1 AND parent_id=$2 AND tenant_id IN ($3, 0) AND deleted=0 ORDER BY id",
        )
        .bind(segment)
        .bind(parent_id)
        .bind(tenant_id)
        .fetch_all(pool)
        .await
        .map_err(|_| AppError::internal("failed to resolve dept path"))?;
        match rows.as_slice() {
            [id] => parent_id = *id,
            _ => return Ok(None),
        }
    }
    Ok(Some(parent_id))
}


// ==================== 资产四表导入导出（云/物理/终端/业务应用） ====================
//
// 导出列含「部门路径」（dept_id 逐级拼路径，与部门导入导出闭环）。
// 导入语义：
//   终端     —— 按 MAC upsert；分配 IP 与 VLAN 地址池绑定，导入不触碰；
//   云/物理  —— 仅新增（无自然唯一键，同名行失败回执，不静默覆盖）；
//   业务应用 —— 按名称 upsert（名称是工单/台账既有关联键）。
// 部门解析：路径唯一命中才绑定；重名/未命中该行失败回执，不猜。

const CLOUD_EXPORT_COLUMNS: &[(&str, &str)] = &[
    ("ecsName", "名称"),
    ("ecsStatus", "状态"),
    ("platformName", "云平台"),
    ("cloudRegion", "区域"),
    ("ecsType", "实例规格"),
    ("ecsOs", "操作系统"),
    ("cpuCores", "CPU核数"),
    ("memoryGb", "内存GB"),
    ("ipAddress", "IP地址"),
    ("customerName", "客户"),
    ("applicationName", "归属应用"),
    ("projectName", "业务项目"),
    ("contractName", "合同编号"),
    ("expireAt", "到期日"),
    ("deptPath", "部门路径"),
];
const CLOUD_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("ecsName", "名称*"),
    ("platformName", "云平台"),
    ("cloudRegion", "区域"),
    ("ecsType", "实例规格"),
    ("ecsOs", "操作系统"),
    ("cpuCores", "CPU核数"),
    ("memoryGb", "内存GB"),
    ("ipAddress", "IP地址"),
    ("customerName", "客户"),
    ("applicationName", "归属应用"),
    ("projectName", "业务项目"),
    ("contractName", "合同编号"),
    ("expireAt", "到期日(YYYY-MM-DD)"),
    ("deptPath", "部门路径"),
];
const PHYSICAL_EXPORT_COLUMNS: &[(&str, &str)] = &[
    ("ecsName", "名称"),
    ("ecsStatus", "状态"),
    ("managementIp", "管理IP"),
    ("machineRoomName", "机房"),
    ("serialNumber", "SN序列号"),
    ("hardwareModel", "硬件型号"),
    ("cpuCores", "CPU核数"),
    ("memoryGb", "内存GB"),
    ("customerName", "使用人"),
    ("contractName", "合同编号"),
    ("projectName", "业务项目"),
    ("expireAt", "到期日"),
    ("deptPath", "部门路径"),
];
const PHYSICAL_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("ecsName", "名称*"),
    ("managementIp", "管理IP*"),
    ("machineRoomName", "机房"),
    ("serialNumber", "SN序列号"),
    ("hardwareModel", "硬件型号"),
    ("cpuCores", "CPU核数"),
    ("memoryGb", "内存GB"),
    ("customerName", "使用人"),
    ("contractName", "合同编号"),
    ("projectName", "业务项目"),
    ("expireAt", "到期日(YYYY-MM-DD)"),
    ("deptPath", "部门路径"),
];
const TERMINAL_EXPORT_COLUMNS: &[(&str, &str)] = &[
    ("macAddress", "MAC地址"),
    ("hostname", "主机名"),
    ("deviceType", "设备类型"),
    ("ipAddress", "分配IP(导入不修改)"),
    ("networkZone", "接入区域"),
    ("accessPeriod", "使用期限"),
    ("applicantName", "使用人"),
    ("deptPath", "部门路径"),
    ("employeeId", "工号"),
    ("phone", "联系电话"),
    ("status", "状态"),
    ("reason", "用途"),
];
const TERMINAL_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("macAddress", "MAC地址*"),
    ("hostname", "主机名"),
    ("deviceType", "设备类型"),
    ("networkZone", "接入区域"),
    ("accessPeriod", "使用期限"),
    ("applicantName", "使用人"),
    ("deptPath", "部门路径"),
    ("employeeId", "工号"),
    ("phone", "联系电话"),
    ("status", "状态(在用/已退役)"),
    ("reason", "用途"),
];
const APP_EXPORT_COLUMNS: &[(&str, &str)] = &[
    ("name", "名称"),
    ("description", "描述"),
    ("ownerUsername", "负责人账号"),
    ("deptPath", "部门路径"),
    ("status", "状态"),
];
const APP_IMPORT_COLUMNS: &[(&str, &str)] = &[
    ("name", "名称*"),
    ("description", "描述"),
    ("ownerUsername", "负责人账号"),
    ("deptPath", "部门路径"),
    ("status", "状态(开启/关闭)"),
];

fn asset_template_handler(
    filename: &'static str,
    sheet: &'static str,
    columns: &'static [(&'static str, &'static str)],
) -> Result<Response, AppError> {
    workbook_response(filename, sheet, columns, &[]).map_err(AppError::internal)
}

pub async fn cloud_resource_import_template() -> Result<Response, AppError> {
    asset_template_handler(
        "infra-cloud-resource-import-template.xlsx",
        "云资源导入",
        CLOUD_IMPORT_COLUMNS,
    )
}
pub async fn physical_resource_import_template() -> Result<Response, AppError> {
    asset_template_handler(
        "infra-physical-resource-import-template.xlsx",
        "物理资源导入",
        PHYSICAL_IMPORT_COLUMNS,
    )
}
pub async fn terminal_import_template() -> Result<Response, AppError> {
    asset_template_handler(
        "infra-terminal-import-template.xlsx",
        "终端设备导入",
        TERMINAL_IMPORT_COLUMNS,
    )
}
pub async fn business_application_import_template() -> Result<Response, AppError> {
    asset_template_handler(
        "infra-business-application-import-template.xlsx",
        "业务应用导入",
        APP_IMPORT_COLUMNS,
    )
}


/// 注入部门路径列：dept_id 逐级拼绝对路径（与部门导入导出闭环）。
fn inject_dept_path(
    rows: Vec<Value>,
    map: &HashMap<i64, (String, i64)>,
) -> Vec<Value> {
    rows.into_iter()
        .map(|row| {
            let Value::Object(mut object) = row else {
                return Value::Null;
            };
            let mut segments: Vec<&str> = Vec::new();
            if let Some(mut cursor) = object.get("deptId").and_then(Value::as_i64) {
                for _ in 0..16 {
                    let Some((dept_name, parent)) = map.get(&cursor) else {
                        break;
                    };
                    segments.push(dept_name.as_str());
                    if *parent == 0 {
                        break;
                    }
                    cursor = *parent;
                }
            }
            segments.reverse();
            object.insert("deptPath".into(), Value::String(segments.join("/")));
            Value::Object(object)
        })
        .collect()
}

pub async fn cloud_resource_export(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Response, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT to_jsonb(t) FROM infra_cloud_resource t
         WHERE t.deleted=0 AND t.tenant_id=$1 ORDER BY t.id DESC LIMIT 10000",
    )
    .bind(tenant.id())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to export records"))?;
    let map = dept_edges(&state.pool, tenant.id()).await?;
    workbook_response(
        "infra-cloud-resource.xlsx",
        "云资源",
        CLOUD_EXPORT_COLUMNS,
        &inject_dept_path(rows, &map),
    )
    .map_err(AppError::internal)
}

pub async fn physical_resource_export(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Response, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT to_jsonb(t) || jsonb_build_object('machineRoomName', room.room_name)
         FROM infra_physical_resource t
         LEFT JOIN infra_machine_room room ON room.id = t.machine_room_id AND room.deleted = 0
         WHERE t.deleted=0 AND t.tenant_id=$1 ORDER BY t.id DESC LIMIT 10000",
    )
    .bind(tenant.id())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to export records"))?;
    let map = dept_edges(&state.pool, tenant.id()).await?;
    workbook_response(
        "infra-physical-resource.xlsx",
        "物理资源",
        PHYSICAL_EXPORT_COLUMNS,
        &inject_dept_path(rows, &map),
    )
    .map_err(AppError::internal)
}

pub async fn terminal_export(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Response, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT to_jsonb(t) FROM infra_terminal t
         WHERE t.deleted=0 AND t.tenant_id=$1 ORDER BY t.id DESC LIMIT 10000",
    )
    .bind(tenant.id())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to export records"))?;
    let map = dept_edges(&state.pool, tenant.id()).await?;
    let rows = inject_dept_path(rows, &map);
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let Value::Object(mut object) = row else {
                return Value::Null;
            };
            if let Some(status) = object.get("status").and_then(Value::as_str) {
                let label = match status {
                    "active" => "在用",
                    "retired" => "已退役",
                    other => other,
                };
                object.insert("status".into(), Value::String(label.into()));
            }
            Value::Object(object)
        })
        .collect();
    workbook_response(
        "infra-terminal.xlsx",
        "终端设备",
        TERMINAL_EXPORT_COLUMNS,
        &rows,
    )
    .map_err(AppError::internal)
}

pub async fn business_application_export(
    State(state): State<InfraState>,
    user: CurrentUser,
) -> Result<Response, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let rows = sqlx::query_scalar::<_, Value>(
        "SELECT to_jsonb(a) || jsonb_build_object('ownerUsername', u.username)
         FROM infra_business_application a
         LEFT JOIN system_users u ON u.id = a.owner_user_id AND u.deleted = 0
         WHERE a.deleted=0 AND a.tenant_id=$1 ORDER BY a.id DESC LIMIT 10000",
    )
    .bind(tenant.id())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| AppError::internal("failed to export records"))?;
    let map = dept_edges(&state.pool, tenant.id()).await?;
    let rows = inject_dept_path(rows, &map);
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let Value::Object(mut object) = row else {
                return Value::Null;
            };
            if let Some(status) = object.get("status").and_then(Value::as_i64) {
                let label = if status == 0 { "开启" } else { "关闭" };
                object.insert("status".into(), Value::String(label.into()));
            }
            Value::Object(object)
        })
        .collect();
    workbook_response(
        "infra-business-application.xlsx",
        "业务应用",
        APP_EXPORT_COLUMNS,
        &rows,
    )
    .map_err(AppError::internal)
}

/// 通用导入外壳：读文件 → 逐行处理 → 回执（created/updated/failed）。
struct ImportOutcome {
    created: Vec<String>,
    failed: serde_json::Map<String, Value>,
    updated: Vec<String>,
}

impl ImportOutcome {
    fn new() -> Self {
        Self {
            created: Vec::new(),
            failed: serde_json::Map::new(),
            updated: Vec::new(),
        }
    }
    fn into_value(self) -> Value {
        json!({
            "created": self.created,
            "failed": self.failed,
            "updated": self.updated,
        })
    }
}

/// 云资源导入：仅新增，同名失败回执；部门路径绑定；平台/应用按名关联。
pub async fn cloud_resource_import(
    State(state): State<InfraState>,
    user: CurrentUser,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let file = read_import_file(multipart).await?;
    let rows = read_import_rows(&file)?;
    let mut outcome = ImportOutcome::new();
    for row in rows {
        let name = row.first().cloned().unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        match import_one_cloud_resource(&state, &user, tenant.id(), &row).await {
            Ok(true) => outcome.created.push(name.clone()),
            Ok(false) => outcome.updated.push(name.clone()),
            Err(error) => {
                outcome.failed.insert(name, json!(error));
            }
        }
    }
    Ok(Json(ApiResponse::new(outcome.into_value())))
}

/// 单行云资源导入：返回 created(true)/updated(false)。
async fn import_one_cloud_resource(
    state: &InfraState,
    user: &CurrentUser,
    tenant_id: i64,
    row: &[String],
) -> Result<bool, String> {
    let field = |index: usize| row.get(index).cloned().unwrap_or_default();
    let name = field(0);
    let platform_name = field(1);
    let cloud_region = field(2);
    let ecs_type = field(3);
    let ecs_os = field(4);
    let cpu_cores = field(5).parse::<i32>().unwrap_or(0);
    let memory_gb = field(6).parse::<i32>().unwrap_or(0);
    let ip_address = field(7);
    let customer_name = field(8);
    let application_name = field(9);
    let project_name = field(10);
    let contract_name = field(11);
    let expire_at = field(12);
    let dept_path = field(13);
    let dup: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM infra_cloud_resource WHERE tenant_id=$1 AND ecs_name=$2 AND deleted=0 LIMIT 1",
    )
    .bind(tenant_id)
    .bind(&name)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| "查询资源失败".to_owned())?;
    if dup.is_some() {
        return Err("资源已存在（仅支持新增，同名请先删除）".to_owned());
    }
    let dept_id = if dept_path.trim().is_empty() {
        None
    } else {
        Some(
            resolve_dept_path_id(&state.pool, tenant_id, &dept_path)
                .await
                .map_err(|e| e.message().to_string())?
                .ok_or_else(|| format!("部门路径不存在或有歧义：{dept_path}"))?,
        )
    };
    // 平台/应用按名关联（仅查找，不创建）。
    let cloud_platform_id: Option<i64> = if platform_name.is_empty() {
        None
    } else {
        sqlx::query_scalar(
            "SELECT id FROM infra_cloud_platform
             WHERE tenant_id=$1 AND platform_name=$2 AND deleted=0 LIMIT 1",
        )
        .bind(tenant_id)
        .bind(&platform_name)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| "查询云平台失败".to_owned())?
    };
    let application_id: Option<i64> = if application_name.is_empty() {
        None
    } else {
        sqlx::query_scalar(
            "SELECT id FROM infra_business_application
             WHERE tenant_id=$1 AND name=$2 AND deleted=0 LIMIT 1",
        )
        .bind(tenant_id)
        .bind(&application_name)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| "查询业务应用失败".to_owned())?
    };
    sqlx::query(
        "INSERT INTO infra_cloud_resource
             (id, ecs_name, ecs_status, cloud_region, cloud_platform_id, platform_name,
              ecs_type, ecs_os, cpu_cores, memory_gb, ip_address, customer_name,
              application_name, application_id, project_name, contract_name, expire_at,
              dept_id, application_status, delivery_status, creator, updater, tenant_id)
         VALUES (nextval('infra_cloud_resource_seq'), $1, '运行中', $2, $3, $4,
                 $5, $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15,
                 $16, '已批准', '已交付', $17, $17, $18)",
    )
    .bind(&name)
    .bind(&cloud_region)
    .bind(cloud_platform_id)
    .bind(&platform_name)
    .bind(&ecs_type)
    .bind(&ecs_os)
    .bind(cpu_cores)
    .bind(memory_gb)
    .bind(&ip_address)
    .bind(&customer_name)
    .bind(&application_name)
    .bind(application_id)
    .bind(&project_name)
    .bind(&contract_name)
    .bind(&expire_at)
    .bind(dept_id)
    .bind(&user.username)
    .bind(tenant_id)
    .execute(&state.pool)
    .await
    .map_err(|_| "创建云资源失败".to_owned())?;
    Ok(true)
}

/// 物理资源导入：仅新增，同名失败回执；机房按名关联；部门路径绑定。
pub async fn physical_resource_import(
    State(state): State<InfraState>,
    user: CurrentUser,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let file = read_import_file(multipart).await?;
    let rows = read_import_rows(&file)?;
    let mut outcome = ImportOutcome::new();
    for row in rows {
        let name = row.first().cloned().unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        match import_one_physical_resource(&state, &user, tenant.id(), &row).await {
            Ok(()) => outcome.created.push(name.clone()),
            Err(error) => {
                outcome.failed.insert(name, json!(error));
            }
        }
    }
    Ok(Json(ApiResponse::new(outcome.into_value())))
}

async fn import_one_physical_resource(
    state: &InfraState,
    user: &CurrentUser,
    tenant_id: i64,
    row: &[String],
) -> Result<(), String> {
    let field = |index: usize| row.get(index).cloned().unwrap_or_default();
    let name = field(0);
    let management_ip = field(1);
    if management_ip.is_empty() {
        return Err("管理IP为必填项".to_owned());
    }
    let machine_room_name = field(2);
    let serial_number = field(3);
    let hardware_model = field(4);
    let cpu_cores = field(5).parse::<i32>().unwrap_or(0);
    let memory_gb = field(6).parse::<i32>().unwrap_or(0);
    let customer_name = field(7);
    let contract_name = field(8);
    let project_name = field(9);
    let expire_at = field(10);
    let dept_path = field(11);
    let dup: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM infra_physical_resource WHERE tenant_id=$1 AND ecs_name=$2 AND deleted=0 LIMIT 1",
    )
    .bind(tenant_id)
    .bind(&name)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| "查询资源失败".to_owned())?;
    if dup.is_some() {
        return Err("资源已存在（仅支持新增，同名请先删除）".to_owned());
    }
    let dept_id = if dept_path.trim().is_empty() {
        None
    } else {
        Some(
            resolve_dept_path_id(&state.pool, tenant_id, &dept_path)
                .await
                .map_err(|e| e.message().to_string())?
                .ok_or_else(|| format!("部门路径不存在或有歧义：{dept_path}"))?,
        )
    };
    let machine_room_id: Option<i64> = if machine_room_name.is_empty() {
        None
    } else {
        sqlx::query_scalar(
            "SELECT id FROM infra_machine_room
             WHERE tenant_id=$1 AND room_name=$2 AND deleted=0 LIMIT 1",
        )
        .bind(tenant_id)
        .bind(&machine_room_name)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| "查询机房失败".to_owned())?
    };
    sqlx::query(
        "INSERT INTO infra_physical_resource
             (id, ecs_name, ecs_status, management_ip, machine_room_id, serial_number,
              hardware_model, cpu_cores, memory_gb, customer_name, contract_name,
              project_name, expire_at, dept_id, deployment_type,
              application_status, delivery_status, creator, updater, tenant_id)
         VALUES (nextval('infra_physical_resource_seq'), $1, 'available', $2, $3, $4,
                 $5, $6, $7, $8, $9,
                 $10, $11, $12, 'standalone',
                 '已批准', '已交付', $13, $13, $14)",
    )
    .bind(&name)
    .bind(&management_ip)
    .bind(machine_room_id)
    .bind(&serial_number)
    .bind(&hardware_model)
    .bind(cpu_cores)
    .bind(memory_gb)
    .bind(&customer_name)
    .bind(&contract_name)
    .bind(&project_name)
    .bind(&expire_at)
    .bind(dept_id)
    .bind(&user.username)
    .bind(tenant_id)
    .execute(&state.pool)
    .await
    .map_err(|_| "创建物理资源失败".to_owned())?;
    Ok(())
}

/// 终端导入：按 MAC upsert。分配 IP 与 VLAN 地址池绑定，导入不触碰；
/// 留空字段保留原值（更新分支）；部门路径唯一命中才绑定。
pub async fn terminal_import(
    State(state): State<InfraState>,
    user: CurrentUser,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let file = read_import_file(multipart).await?;
    let rows = read_import_rows(&file)?;
    let mut outcome = ImportOutcome::new();
    for row in rows {
        let mac = row.first().cloned().unwrap_or_default().to_uppercase();
        if mac.is_empty() {
            continue;
        }
        match import_one_terminal(&state, &user, tenant.id(), &mac, &row).await {
            Ok(true) => outcome.created.push(mac.clone()),
            Ok(false) => outcome.updated.push(mac.clone()),
            Err(error) => {
                outcome.failed.insert(mac, json!(error));
            }
        }
    }
    Ok(Json(ApiResponse::new(outcome.into_value())))
}

async fn import_one_terminal(
    state: &InfraState,
    user: &CurrentUser,
    tenant_id: i64,
    mac: &str,
    row: &[String],
) -> Result<bool, String> {
    let field = |index: usize| row.get(index).cloned().unwrap_or_default();
    let hostname = field(1);
    let device_type = field(2);
    let network_zone = field(3);
    let access_period = field(4);
    let applicant_name = field(5);
    let dept_path = field(6);
    let employee_id = field(7);
    let phone = field(8);
    let status_raw = field(9);
    let reason = field(10);
    let status = match status_raw.trim() {
        "" => None,
        "在用" | "active" => Some("active"),
        "已退役" | "retired" => Some("retired"),
        other => return Err(format!("状态无效：{other}（仅 在用/已退役）")),
    };
    let dept_id = if dept_path.trim().is_empty() {
        None
    } else {
        Some(
            resolve_dept_path_id(&state.pool, tenant_id, &dept_path)
                .await
                .map_err(|e| e.message().to_string())?
                .ok_or_else(|| format!("部门路径不存在或有歧义：{dept_path}"))?,
        )
    };
    let existing: Option<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT id, dept_id FROM infra_terminal
         WHERE tenant_id=$1 AND mac_address=$2 AND deleted=0 LIMIT 1",
    )
    .bind(tenant_id)
    .bind(mac)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| "查询终端失败".to_owned())?;
    if let Some((id, existing_dept)) = existing {
        sqlx::query(
            "UPDATE infra_terminal
             SET hostname=COALESCE(NULLIF($3,''), hostname),
                 device_type=COALESCE(NULLIF($4,''), device_type),
                 network_zone=COALESCE(NULLIF($5,''), network_zone),
                 access_period=COALESCE(NULLIF($6,''), access_period),
                 applicant_name=COALESCE(NULLIF($7,''), applicant_name),
                 dept_id=COALESCE($8, dept_id),
                 employee_id=COALESCE(NULLIF($9,''), employee_id),
                 phone=COALESCE(NULLIF($10,''), phone),
                 status=COALESCE($11, status),
                 reason=COALESCE(NULLIF($12,''), reason),
                 updater=$13, update_time=now()
             WHERE id=$1 AND tenant_id=$14 AND deleted=0",
        )
        .bind(id)
        .bind(tenant_id)
        .bind(&hostname)
        .bind(&device_type)
        .bind(&network_zone)
        .bind(&access_period)
        .bind(&applicant_name)
        .bind(dept_id)
        .bind(&employee_id)
        .bind(&phone)
        .bind(status)
        .bind(&reason)
        .bind(&user.username)
        .execute(&state.pool)
        .await
        .map_err(|_| "更新终端失败".to_owned())?;
        Ok(false)
    } else {
        sqlx::query(
            "INSERT INTO infra_terminal
                 (id, mac_address, hostname, device_type, ip_address, network_zone,
                  access_period, applicant_name, dept_id, employee_id, phone, status,
                  reason, creator, tenant_id)
             VALUES (nextval('infra_terminal_seq'), $1, $2, $3, '', $4,
                     $5, $6, $7, $8, $9, COALESCE($10, 'active'),
                     $11, $12, $13)",
        )
        .bind(mac)
        .bind(&hostname)
        .bind(&device_type)
        .bind(&network_zone)
        .bind(&access_period)
        .bind(&applicant_name)
        .bind(dept_id)
        .bind(&employee_id)
        .bind(&phone)
        .bind(status)
        .bind(&reason)
        .bind(&user.username)
        .bind(tenant_id)
        .execute(&state.pool)
        .await
        .map_err(|_| "创建终端失败".to_owned())?;
        Ok(true)
    }
}

/// 业务应用导入：按名称 upsert（名称是工单/台账既有关联键）。
/// 负责人账号解析归属用户；部门路径显式优先，否则取负责人部门。
pub async fn business_application_import(
    State(state): State<InfraState>,
    user: CurrentUser,
    multipart: Multipart,
) -> Result<ImportResult, AppError> {
    let tenant = TenantContext::from_user(&user)?;
    let file = read_import_file(multipart).await?;
    let rows = read_import_rows(&file)?;
    let mut outcome = ImportOutcome::new();
    for row in rows {
        let name = row.first().cloned().unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        match import_one_business_application(&state, &user, tenant.id(), &row).await {
            Ok(true) => outcome.created.push(name.clone()),
            Ok(false) => outcome.updated.push(name.clone()),
            Err(error) => {
                outcome.failed.insert(name, json!(error));
            }
        }
    }
    Ok(Json(ApiResponse::new(outcome.into_value())))
}

async fn import_one_business_application(
    state: &InfraState,
    user: &CurrentUser,
    tenant_id: i64,
    row: &[String],
) -> Result<bool, String> {
    let field = |index: usize| row.get(index).cloned().unwrap_or_default();
    let name = field(0);
    let description = field(1);
    let owner_username = field(2);
    let dept_path = field(3);
    let status_raw = field(4);
    let status = match status_raw.trim() {
        "" => None,
        "开启" | "0" => Some(0i16),
        "关闭" | "1" => Some(1i16),
        other => return Err(format!("状态无效：{other}（仅 开启/关闭）")),
    };
    // 负责人：账号租户优先解析（用户名跨租户不唯一）。
    let owner: Option<(i64, Option<i64>)> = if owner_username.trim().is_empty() {
        None
    } else {
        sqlx::query_as(
            "SELECT id, dept_id FROM system_users
             WHERE username=$1 AND deleted=0
             ORDER BY (tenant_id=$2) DESC, id LIMIT 1",
        )
        .bind(owner_username.trim())
        .bind(tenant_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| "查询负责人失败".to_owned())?
    };
    // 部门：显式路径优先（唯一命中），否则负责人部门。
    let dept_id = if dept_path.trim().is_empty() {
        owner.as_ref().and_then(|(_, dept)| *dept)
    } else {
        Some(
            resolve_dept_path_id(&state.pool, tenant_id, &dept_path)
                .await
                .map_err(|e| e.message().to_string())?
                .ok_or_else(|| format!("部门路径不存在或有歧义：{dept_path}"))?,
        )
    };
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM infra_business_application
         WHERE tenant_id=$1 AND name=$2 AND deleted=0 LIMIT 1",
    )
    .bind(tenant_id)
    .bind(&name)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| "查询业务应用失败".to_owned())?;
    if let Some(id) = existing {
        sqlx::query(
            "UPDATE infra_business_application
             SET description=COALESCE(NULLIF($3,''), description),
                 owner_user_id=COALESCE($4, owner_user_id),
                 dept_id=COALESCE($5, dept_id),
                 status=COALESCE($6, status),
                 updater=$7, update_time=now()
             WHERE id=$1 AND tenant_id=$2 AND deleted=0",
        )
        .bind(id)
        .bind(tenant_id)
        .bind(&description)
        .bind(owner.as_ref().map(|(owner_id, _)| *owner_id))
        .bind(dept_id)
        .bind(status)
        .bind(&user.username)
        .execute(&state.pool)
        .await
        .map_err(|_| "更新业务应用失败".to_owned())?;
        Ok(false)
    } else {
        sqlx::query(
            "INSERT INTO infra_business_application
                 (id, name, description, owner_user_id, dept_id, creator, updater, tenant_id)
             VALUES (nextval('infra_business_application_seq'), $1, $2, $3, $4, $5, $5, $6)",
        )
        .bind(&name)
        .bind(&description)
        .bind(owner.as_ref().map(|(owner_id, _)| *owner_id))
        .bind(dept_id)
        .bind(&user.username)
        .bind(tenant_id)
        .execute(&state.pool)
        .await
        .map_err(|_| "创建业务应用失败".to_owned())?;
        Ok(true)
    }
}
