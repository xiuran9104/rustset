//! 防火墙策略执行：从工单字段提取策略请求，通过厂商适配器下发。

use rustset_framework_database::{DbPool};
use serde_json::Value;
use sqlx::Row;
use tracing::info;

use super::vendors::{create_adapter, FirewallConnection, PolicyPushRequest};

/// 从工单 JSON 提取防火墙策略请求。
pub fn extract_policy_request(ticket: &Value) -> Option<PolicyPushRequest> {
    let str_field = |key: &str| {
        ticket.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
    };
    let ticket_id = ticket.get("id").and_then(Value::as_i64)?;
    Some(PolicyPushRequest {
        policy_name: generate_policy_name(ticket_id, &str_field("fwSourceAddress"), &str_field("fwDestPort")),
        source_zone: str_field("fwSourceZone"),
        source_address: str_field("fwSourceAddress"),
        dest_zone: str_field("fwDestZone"),
        dest_address: str_field("fwDestAddress"),
        service_port: str_field("fwDestPort"),
        protocol: str_field("fwProtocol"),
        direction: str_field("fwDirection"),
        valid_until: Some(str_field("fwValidUntil")).filter(|v| !v.is_empty()),
        ticket_id,
    })
}

/// 生成防火墙策略名称（可审计、可回溯）。
pub fn generate_policy_name(ticket_id: i64, source: &str, port: &str) -> String {
    format!(
        "AUTO-T{}-{}-{}",
        ticket_id,
        source.replace('/', "_"),
        port.replace('-', "_")
    )
}

/// 执行策略推送：读取配置 → 构建适配器 → 调用 → 返回结果。
pub async fn execute_policy(
    pool: &DbPool,
    tenant_id: i64,
    scope_config: &str,
    request: &PolicyPushRequest,
) -> super::vendors::VendorResult {
    // 解析连接配置
    let connection: FirewallConnection = match serde_json::from_str(scope_config) {
        Ok(conn) => conn,
        Err(e) => {
            return super::vendors::VendorResult {
                success: false,
                policy_id: None,
                detail: format!("scope_config JSON 解析失败：{e}；请配置 vendor/endpoint/policy_group"),
            };
        }
    };

    // 读取凭据
    let credential: Option<(String, String)> = sqlx::query_as(
        "SELECT api_username, api_password FROM infra_automation_credential
         WHERE tenant_id=$1 AND automation_type='firewall_provision' AND deleted=0
         ORDER BY id DESC LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let (username, password) = match credential {
        Some((u, p)) => (u, p),
        None => {
            return super::vendors::VendorResult {
                success: false,
                policy_id: None,
                detail: "防火墙凭据未配置；请在自动化配置中设置 API 用户名和密码".to_string(),
            };
        }
    };

    let adapter = create_adapter(connection, username, password);
    info!(policy = %request.policy_name, "防火墙策略推送开始");
    adapter.push_policy(request).await
}

/// 撤除策略（回收工单审批通过后联动）。
pub async fn revoke_policy(
    pool: &DbPool,
    tenant_id: i64,
    scope_config: &str,
    policy_name: &str,
) -> super::vendors::VendorResult {
    let connection: FirewallConnection = match serde_json::from_str(scope_config) {
        Ok(conn) => conn,
        Err(e) => {
            return super::vendors::VendorResult {
                success: false,
                policy_id: None,
                detail: format!("scope_config JSON 解析失败：{e}"),
            };
        }
    };
    let credential: Option<(String, String)> = sqlx::query_as(
        "SELECT api_username, api_password FROM infra_automation_credential
         WHERE tenant_id=$1 AND automation_type='firewall_provision' AND deleted=0",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let (username, password) = match credential {
        Some((u, p)) => (u, p),
        None => {
            return super::vendors::VendorResult {
                success: false,
                policy_id: None,
                detail: "防火墙凭据未配置".to_string(),
            };
        }
    };

    let adapter = create_adapter(connection, username, password);
    adapter.remove_policy(policy_name).await
}

/// 回收工单审批通过后的策略撤除编排。
///
/// 策略名以原（申请）工单号生成（`AUTO-T{id}-源地址-端口`），reclaim 工单
/// 本身不携带 fw 字段——remarks 由 expiry.rs 写入“工单 #{原id}（...）到期…”，
/// 据此回查原工单重建策略名。任一步无法定位即审计留痕后返回（策略残留
/// 由人工清理，不阻塞回收工单的台账流转）。
pub async fn revoke_policy_for_reclaim(
    pool: &DbPool,
    tenant_id: i64,
    reclaim_ticket_id: i64,
) -> Option<()> {
    let ticket = sqlx::query(
        "SELECT remarks, resource_type FROM infra_resource_ticket
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(reclaim_ticket_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()?;
    let remarks = ticket
        .get::<Option<String>, _>("remarks")
        .unwrap_or_default();
    let Some(original_id) = parse_original_ticket_id(&remarks) else {
        info!(reclaim = reclaim_ticket_id, "回收工单 remarks 无原工单号，跳过策略撤除");
        return None;
    };
    let original = sqlx::query(
        "SELECT fw_source_address, fw_dest_port FROM infra_resource_ticket
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(original_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()?;
    let source = original
        .get::<Option<String>, _>("fw_source_address")
        .unwrap_or_default();
    let port = original
        .get::<Option<String>, _>("fw_dest_port")
        .unwrap_or_default();
    if source.is_empty() || port.is_empty() {
        info!(original = original_id, "原工单缺少 fw 字段，跳过策略撤除");
        return None;
    }
    let policy_name = generate_policy_name(original_id, &source, &port);
    let decision = super::decide(pool, tenant_id, "firewall_provision").await;
    let config = match decision {
        super::AutomationDecision::Auto(config) => config,
        _ => {
            info!(policy = %policy_name, "自动化开关关闭或熔断，策略撤除转人工");
            return None;
        }
    };
    let result = revoke_policy(
        pool,
        tenant_id,
        config.scope_config.as_deref().unwrap_or(""),
        &policy_name,
    )
    .await;
    super::audit(
        pool,
        tenant_id,
        "firewall_provision",
        Some(reclaim_ticket_id),
        "auto_revoke",
        if result.success { "executed" } else { "failed" },
        &result.detail,
        None,
        Some(&policy_name),
    )
    .await;
    info!(policy = %policy_name, success = result.success, "回收联动策略撤除完成");
    Some(())
}

/// 从 expiry.rs 写入的 remarks（“工单 #{id}（…）到期…”）解析原工单号。
fn parse_original_ticket_id(remarks: &str) -> Option<i64> {
    let start = remarks.find("工单 #")? + "工单 #".len();
    let rest = &remarks[start..];
    let end = rest.find('（').unwrap_or(rest.len());
    rest[..end].trim().parse::<i64>().ok()
}

#[cfg(test)]
mod tests {
    use super::parse_original_ticket_id;

    #[test]
    fn parses_expiry_remarks_original_id() {
        let remarks = "工单 #42（OA-Web）于 2026-11-20T00:00 到期未续期，系统自动生成回收工单，审批通过后将销毁对应资源。";
        assert_eq!(parse_original_ticket_id(remarks), Some(42));
    }

    #[test]
    fn rejects_unrelated_remarks() {
        assert_eq!(parse_original_ticket_id("人工创建的回收工单"), None);
        assert_eq!(parse_original_ticket_id("工单 #abc（x）"), None);
    }
}

/// 对账用：列出设备侧策略组策略（复用 execute_policy 的凭据/适配器链路）。
pub(crate) async fn list_device_policies(
    pool: &DbPool,
    tenant_id: i64,
    scope_config: &str,
) -> Result<Vec<Value>, String> {
    let connection: FirewallConnection = serde_json::from_str(scope_config)
        .map_err(|e| format!("scope_config JSON 解析失败：{e}"))?;
    let credential: Option<(String, String)> = sqlx::query_as(
        "SELECT api_username, api_password FROM infra_automation_credential
         WHERE tenant_id=$1 AND automation_type='firewall_provision' AND deleted=0
         ORDER BY id DESC LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    let (username, password) =
        credential.ok_or_else(|| "防火墙凭据未配置".to_string())?;
    let adapter = create_adapter(connection, username, password);
    adapter.list_policies().await
}

/// 从 scope_config 提取 endpoint（通知文案展示用）。
pub(crate) fn endpoint_of(scope_config: &str) -> Option<String> {
    serde_json::from_str::<FirewallConnection>(scope_config)
        .ok()
        .map(|c| c.endpoint)
}

/// 连接测试。
pub async fn test_connection(
    pool: &DbPool,
    tenant_id: i64,
    scope_config: &str,
) -> super::vendors::VendorResult {
    let connection: FirewallConnection = match serde_json::from_str(scope_config) {
        Ok(conn) => conn,
        Err(e) => {
            return super::vendors::VendorResult {
                success: false,
                policy_id: None,
                detail: format!("scope_config 解析失败：{e}"),
            };
        }
    };
    let credential: Option<(String, String)> = sqlx::query_as(
        "SELECT api_username, api_password FROM infra_automation_credential
         WHERE tenant_id=$1 AND automation_type='firewall_provision' AND deleted=0",
    )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let (username, password) = match credential {
        Some((u, p)) => (u, p),
        None => ("test".to_string(), "test".to_string()),
    };

    let adapter = create_adapter(connection, username, password);
    adapter.health_check().await
}
