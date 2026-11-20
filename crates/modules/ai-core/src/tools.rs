//! AI 工具执行：内置工具（时间/天气/CMDB/资产/工单）与 MCP 转发。
//!
//! 从 ai-server 拆出的域逻辑；HTTP 管理面（routes/handler）仍留在 ai-server。

use rustset_framework_database::{BindIn, DbPool, expand_in_placeholders};
use rustset_framework_security::CurrentUser;
use rustset_framework_tenant::TenantContext;
use rustset_framework_web::AppError;
use serde_json::{Value, json};
use sqlx::Row;

use crate::permission::require;

pub async fn load_definitions(
    pool: &DbPool,
    ids: &[i64],
) -> Result<Vec<Value>, AppError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let placeholders = expand_in_placeholders(ids, 1);
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT name,description,input_schema FROM ai.tools WHERE id IN ({placeholders}) AND status=1",
    )))
    .bind_in(ids)
    .fetch_all(pool)
    .await
    .map_err(|_| AppError::internal("读取对话工具失败"))?;
    Ok(rows.into_iter().map(|r|json!({"type":"function","function":{"name":r.get::<String,_>("name"),"description":r.get::<String,_>("description"),"parameters":r.get::<Value,_>("input_schema")}})).collect())
}
pub async fn execute(
    pool: &DbPool,
    user: &CurrentUser,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    // 启用检查顺带取 executor：kind=mcp 的工具转发到登记的外部 MCP 服务器，
    // 其余走下方内置 match。executor->> 为 PG-family jsonb 分支。
    let executor: Option<Value> = sqlx::query_scalar::<_, Value>(
        "SELECT executor FROM ai.tools WHERE name=$1 AND status=1",
    )
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;
    let Some(executor) = executor else {
        return Err(format!("工具 {name} 未启用"));
    };
    if executor.get("kind").and_then(Value::as_str) == Some("mcp") {
        return execute_mcp(pool, name, &executor, args).await;
    }
    match name {
        "current_time" => {
            let offset = args
                .get("utcOffset")
                .and_then(Value::as_str)
                .ok_or("utcOffset 不能为空")?;
            let seconds = parse_offset(offset)?;
            let zone = chrono::FixedOffset::east_opt(seconds).ok_or("UTC 偏移无效")?;
            Ok(chrono::Utc::now().with_timezone(&zone).to_rfc3339())
        }
        "weather_query" => {
            let location = args
                .get("location")
                .and_then(Value::as_str)
                .ok_or("location 不能为空")?;
            let response = crate::http::probe()
                .get("https://wttr.in/")
                .query(&[("format", "j1"), ("q", location)])
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !response.status().is_success() {
                return Err(format!("天气服务返回 {}", response.status()));
            }
            response.text().await.map_err(|e| e.to_string())
        }
        // ---- 运维 Agent 工具集（docs/cmdb-roadmap.md）----
        "cmdb_model_list" => {
            require(user, "cmdb:model:query").map_err(|error| error.message().to_owned())?;
            let tenant =
                TenantContext::from_user(user).map_err(|error| error.message().to_owned())?;
            let rows = sqlx::query(
                "SELECT m.id, m.name, m.code, m.description,
                        (SELECT count(*) FROM cmdb_attribute a WHERE a.model_id=m.id AND a.deleted=0) AS attrs,
                        (SELECT count(*) FROM cmdb_instance i WHERE i.model_id=m.id AND i.tenant_id=$1 AND i.deleted=0) AS instances
                 FROM cmdb_model m WHERE m.deleted=0 AND m.status=0 ORDER BY m.sort, m.id",
            )
            .bind(tenant.id())
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
            let list: Vec<Value> = rows
                .iter()
                .map(|r| json!({"name": r.get::<String,_>("name"), "code": r.get::<String,_>("code"),
                                "description": r.get::<Option<String>,_>("description"),
                                "attributes": r.get::<i64,_>("attrs"), "instances": r.get::<i64,_>("instances")}))
                .collect();
            Ok(serde_json::to_string(&json!({"models": list})).unwrap())
        }
        "cmdb_instance_query" => {
            require(user, "cmdb:instance:query").map_err(|error| error.message().to_owned())?;
            let tenant =
                TenantContext::from_user(user).map_err(|error| error.message().to_owned())?;
            let model_code = args
                .get("model_code")
                .and_then(Value::as_str)
                .ok_or("model_code 不能为空")?;
            let keyword = args.get("keyword").and_then(Value::as_str).unwrap_or("");
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(10)
                .clamp(1, 20);
            let model_id: Option<i64> =
                sqlx::query_scalar("SELECT id FROM cmdb_model WHERE code=$1 AND deleted=0")
                    .bind(model_code)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            let Some(model_id) = model_id else {
                return Ok(format!("模型 {model_code:?} 不存在"));
            };
            let rows = sqlx::query(
                "SELECT attributes, update_time FROM cmdb_instance
                 WHERE model_id=$1 AND tenant_id=$4 AND deleted=0
                   AND ($2::text = '' OR UPPER(attributes::text) LIKE UPPER('%'||$2||'%'))
                 ORDER BY id DESC LIMIT $3",
            )
            .bind(model_id)
            .bind(keyword)
            .bind(limit)
            .bind(tenant.id())
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
            let list: Vec<Value> = rows
                .iter()
                .map(|r| json!({"attributes": r.get::<Value,_>("attributes"), "updateTime": r.get::<chrono::NaiveDateTime,_>("update_time").to_string()}))
                .collect();
            Ok(serde_json::to_string(&json!({"instances": list})).unwrap())
        }
        "asset_query" => {
            require(user, "infra:asset:query").map_err(|error| error.message().to_owned())?;
            let tenant =
                TenantContext::from_user(user).map_err(|error| error.message().to_owned())?;
            let keyword = args.get("keyword").and_then(Value::as_str).unwrap_or("");
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(10)
                .clamp(1, 20);
            let rows = sqlx::query(
                "SELECT name, ip, zone, device_type, os, owner, organization_name,
                        application_name, classified_protection_level, status
                 FROM infra_asset
                 WHERE tenant_id=$3 AND deleted=0 AND ($1::text = '' OR UPPER(name) LIKE UPPER('%'||$1||'%') OR UPPER(ip) LIKE UPPER('%'||$1||'%')
                                      OR UPPER(coalesce(organization_name,'')) LIKE UPPER('%'||$1||'%')
                                      OR UPPER(coalesce(application_name,'')) LIKE UPPER('%'||$1||'%'))
                 ORDER BY id DESC LIMIT $2",
            )
            .bind(keyword)
            .bind(limit)
            .bind(tenant.id())
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
            let list: Vec<Value> = rows
                .iter()
                .map(|r| json!({"name": r.get::<String,_>("name"), "ip": r.get::<String,_>("ip"),
                                "zone": r.get::<String,_>("zone"),
                                "deviceType": r.get::<Option<String>,_>("device_type"),
                                "os": r.get::<Option<String>,_>("os"),
                                "owner": r.get::<Option<String>,_>("owner"),
                                "organization": r.get::<Option<String>,_>("organization_name"),
                                "application": r.get::<Option<String>,_>("application_name"),
                                "mlpsLevel": r.get::<Option<String>,_>("classified_protection_level"),
                                "status": r.get::<i16,_>("status")}))
                .collect();
            Ok(serde_json::to_string(&json!({"assets": list})).unwrap())
        }
        "ticket_query" => {
            require(user, "infra:resource-ticket:query")
                .map_err(|error| error.message().to_owned())?;
            let tenant =
                TenantContext::from_user(user).map_err(|error| error.message().to_owned())?;
            let status = args.get("status").and_then(Value::as_str).unwrap_or("");
            let keyword = args.get("keyword").and_then(Value::as_str).unwrap_or("");
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(10)
                .clamp(1, 20);
            let rows = sqlx::query(
                "SELECT id, resource_type, ecs_name, ecs_type, cpu_cores, memory_gb, resource_count,
                        cloud_platform_name, cloud_region, ticket_status, apply_status,
                        applicant_name, create_time
                 FROM infra_resource_ticket
                 WHERE tenant_id=$4 AND deleted=0
                   AND ($1::text = '' OR ticket_status=$1)
                   AND ($2::text = '' OR UPPER(coalesce(ecs_name,'')) LIKE UPPER('%'||$2||'%')
                        OR UPPER(coalesce(application_name,'')) LIKE UPPER('%'||$2||'%'))
                 ORDER BY id DESC LIMIT $3",
            )
            .bind(status)
            .bind(keyword)
            .bind(limit)
            .bind(tenant.id())
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
            let list: Vec<Value> = rows
                .iter()
                .map(|r| json!({"id": r.get::<i64,_>("id"), "resourceType": r.get::<String,_>("resource_type"),
                                "ecsName": r.get::<String,_>("ecs_name"),
                                "ecsType": r.get::<Option<String>,_>("ecs_type"),
                                "cpuCores": r.get::<Option<i32>,_>("cpu_cores"),
                                "memoryGb": r.get::<Option<i32>,_>("memory_gb"),
                                "count": r.get::<Option<i32>,_>("resource_count"),
                                "cloudPlatform": r.get::<Option<String>,_>("cloud_platform_name"),
                                "region": r.get::<Option<String>,_>("cloud_region"),
                                "ticketStatus": r.get::<String,_>("ticket_status"),
                                "applyStatus": r.get::<String,_>("apply_status"),
                                "applicant": r.get::<Option<String>,_>("applicant_name"),
                                "createTime": r.get::<Option<chrono::NaiveDateTime>,_>("create_time").map(|t| t.to_string())}))
                .collect();
            Ok(serde_json::to_string(&json!({"tickets": list})).unwrap())
        }
        "ticket_create" => {
            require(user, "infra:resource-ticket:create")
                .map_err(|error| error.message().to_owned())?;
            let tenant =
                TenantContext::from_user(user).map_err(|error| error.message().to_owned())?;
            let ecs_name = args
                .get("ecs_name")
                .and_then(Value::as_str)
                .ok_or("ecs_name 不能为空")?;
            let cpu = args.get("cpu_cores").and_then(Value::as_i64).unwrap_or(4);
            let memory = args.get("memory_gb").and_then(Value::as_i64).unwrap_or(8);
            let count = args
                .get("resource_count")
                .and_then(Value::as_i64)
                .unwrap_or(1);
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO infra_resource_ticket
                     (resource_type, ecs_name, ecs_type, ecs_os, cloud_category, cloud_region,
                      resource_count, cpu_cores, memory_gb, application_name,
                      ticket_status, ticket_type, approval_stage, approval_total,
                      current_approval_role, delivery_status, created_by, applicant_name,
                      create_time, update_time, tenant_id)
                 VALUES ('ecs', $1, $2, $3, $4, $5, $6, $7, $8, $9,
                         'pending_approval', 'create', 1, 1, '资源管理员', '未交付', $10, $10,
                         date_trunc('second', now()), date_trunc('second', now()), $11)
                 RETURNING id",
            )
            .bind(ecs_name)
            .bind(args.get("ecs_type").and_then(Value::as_str))
            .bind(args.get("ecs_os").and_then(Value::as_str))
            .bind(args.get("cloud_category").and_then(Value::as_str))
            .bind(args.get("cloud_region").and_then(Value::as_str))
            .bind(count as i32)
            .bind(cpu as i32)
            .bind(memory as i32)
            .bind(args.get("application_name").and_then(Value::as_str))
            .bind(&user.username)
            .bind(tenant.id())
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
            let rule: Option<(String, bool)> = sqlx::query_as(
                "SELECT name, auto_provision FROM infra_approval_rule
                 WHERE deleted=0 AND status=0
                   AND (resource_type='' OR resource_type='ecs')
                   AND (max_cpu_cores IS NULL OR max_cpu_cores >= $1)
                   AND (max_memory_gb IS NULL OR max_memory_gb >= $2)
                   AND (max_resource_count IS NULL OR max_resource_count >= $3)
                 ORDER BY id LIMIT 1",
            )
            .bind(cpu as i32)
            .bind(memory as i32)
            .bind(count as i32)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
            match rule {
                Some((rule_name, _auto)) => {
                    sqlx::query(
                        "UPDATE infra_resource_ticket SET ticket_status='pending_provision',
                                approver=$2, approve_comment=$3, update_time=now()
                         WHERE id=$1 AND tenant_id=$4",
                    )
                    .bind(id)
                    .bind(format!("auto:{rule_name}"))
                    .bind(format!("Agent 建单命中自动审批规则 {rule_name}"))
                    .bind(tenant.id())
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                    Ok(format!(
                        "{{\"ticketId\": {id}, \"status\": \"pending_provision\", \"autoApprovedBy\": \"{rule_name}\"}}"
                    ))
                }
                None => Ok(format!(
                    "{{\"ticketId\": {id}, \"status\": \"pending_approval\"}}"
                )),
            }
        }
        _ => Err(format!("工具 {name} 没有已注册的 Rust 执行器")),
    }
}

/// MCP 类型工具：按 executor 里的 server_id 找到登记的外部服务器并转发调用。
async fn execute_mcp(
    pool: &DbPool,
    name: &str,
    executor: &Value,
    args: &Value,
) -> Result<String, String> {
    let server_id = executor
        .get("server_id")
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("工具 {name} 缺少 server_id 配置"))?;
    let tool = executor
        .get("tool")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("工具 {name} 缺少远端工具名"))?;
    let server = sqlx::query("SELECT url,auth_header,auth_token,status,name FROM ai.mcp_server WHERE id=$1")
        .bind(server_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("工具 {name} 所属的 MCP 服务器已不存在"))?;
    if server.get::<i32, _>("status") != 1 {
        return Err(format!(
            "工具 {name} 所属的 MCP 服务器已停用"
        ));
    }
    let sealed: String = server.get("auth_token");
    let remote = crate::mcp_client::McpRemote {
        url: server.get("url"),
        auth_header: server.get("auth_header"),
        auth_token: crate::secrets::open_secret(&sealed),
    };
    crate::mcp_client::call_tool(server_id, &remote, tool, args).await
}
fn parse_offset(value: &str) -> Result<i32, String> {
    let sign = if value.starts_with('-') { -1 } else { 1 };
    let clean = value.trim_start_matches(['+', '-']);
    let (h, m) = clean.split_once(':').ok_or("UTC 偏移格式应为 +08:00")?;
    let hours: i32 = h.parse().map_err(|_| "UTC 小时无效")?;
    let minutes: i32 = m.parse().map_err(|_| "UTC 分钟无效")?;
    if hours > 23 || minutes > 59 {
        return Err("UTC 偏移超出范围".into());
    }
    Ok(sign * (hours * 3600 + minutes * 60))
}

#[cfg(test)]
mod tests {
    use super::parse_offset;
    #[test]
    fn parses_utc_offsets() {
        assert_eq!(parse_offset("+08:00").unwrap(), 28_800);
        assert_eq!(parse_offset("-05:30").unwrap(), -19_800);
        assert!(parse_offset("25:00").is_err());
    }
}

#[cfg(test)]
mod tenant_tests;
