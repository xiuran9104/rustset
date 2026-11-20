//! 防火墙策略对账：定时比对设备侧策略组与台账期望集，孤儿告警。
//!
//! 首版语义为**只告警 + 审计，不自动撤除**——策略组内可能存在管理员
//! 手工配置的合法策略（无 AUTO-T 前缀），自动删除等于误删生产配置；
//! 撤除已有审批闸门（reclaim 工单链路）。
//!
//! 期望集 = 网络工单（create/network_change，非 rejected/cancelled/expired，
//! fw 字段齐备）按 `AUTO-T{id}-源-端口` 规则生成的策略名，且**仅在**
//! `infra_automation_audit` 中存在 `auto_provision=executed` 记录的才视为
//! "应在设备"（人工下发的工单设备侧状态未知，不比对）；已
//! `auto_revoke=executed` 的剔除（0075 起 audit 带 policy_name 精确锚定）。
//!
//! 挂载：`lib.rs::start_workers` → `reconcile::start(pool)`，expiry 同款
//! 独立 spawn（对账是幂等读，无需任务队列的重试语义）。节流：每 5 分钟
//! tick 一次，实际执行需租户配置 `reconcile_enabled=1` 且距上次
//! `action='reconcile'` 审计超过 `reconcile_interval_minutes`。

use rustset_framework_database::DbPool;
use serde_json::Value;
use std::time::Duration;
use tracing::info;

const TICK_SECONDS: u64 = 5 * 60;
const TEMPLATE_CODE: &str = "firewall_reconcile_alert";

pub(crate) fn start(pool: DbPool) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(TICK_SECONDS));
        loop {
            tick.tick().await;
            if let Err(error) = run_once(&pool).await {
                tracing::warn!(%error, "firewall policy reconcile failed");
            }
        }
    });
}

async fn run_once(pool: &DbPool) -> Result<(), String> {
    let tenants: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT tenant_id FROM infra_automation_config
         WHERE automation_type='firewall_provision' AND deleted=0 AND reconcile_enabled=1",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    for tenant_id in tenants {
        if let Err(error) = reconcile_tenant(pool, tenant_id).await {
            tracing::warn!(tenant_id, %error, "reconcile tenant failed");
        }
    }
    Ok(())
}

/// 对账节流判定：距上次 `action='reconcile'` 审计是否超过 interval_minutes。
fn due_since(last: Option<chrono::NaiveDateTime>, interval_minutes: i32, now: chrono::NaiveDateTime) -> bool {
    match last {
        None => true,
        Some(last) => {
            now - last
                >= chrono::Duration::minutes(i64::from(interval_minutes.max(1)))
        }
    }
}

/// 从设备侧策略名反解工单号（`AUTO-T{id}-…`）；非托管前缀返回 None。
fn managed_ticket_id(policy_name: &str) -> Option<i64> {
    let rest = policy_name.strip_prefix("AUTO-T")?;
    let id: &str = rest.split('-').next()?;
    id.parse::<i64>().ok()
}

/// 期望策略名（与 firewall::generate_policy_name 同规则，供单测对照）。
fn expected_policy_name(ticket_id: i64, source: &str, port: &str) -> String {
    format!(
        "AUTO-T{}-{}-{}",
        ticket_id,
        source.replace('/', "_"),
        port.replace('-', "_")
    )
}

/// 单条策略在设备侧 JSON 里的名称字段（适配器返回的形状宽松，逐候选取）。
fn policy_name_of(entry: &Value) -> Option<String> {
    ["name", "policyName", "policy_name", "ruleName"]
        .iter()
        .find_map(|key| entry.get(*key).and_then(Value::as_str))
        .map(str::to_string)
}

async fn reconcile_tenant(pool: &DbPool, tenant_id: i64) -> Result<(), String> {
    // 节流：读对账周期与上次对账时间。
    let (interval_minutes, scope_config, auto_revoke): (i32, Option<String>, i16) =
        sqlx::query_as(
            "SELECT reconcile_interval_minutes, scope_config, auto_revoke_orphans
             FROM infra_automation_config
             WHERE tenant_id=$1 AND automation_type='firewall_provision' AND deleted=0
             ORDER BY id DESC LIMIT 1",
        )
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "automation config missing".to_string())?;
    let auto_revoke = auto_revoke != 0;
    let last: Option<chrono::NaiveDateTime> = sqlx::query_scalar(
        "SELECT max(create_time) FROM infra_automation_audit
         WHERE tenant_id=$1 AND automation_type='firewall_provision' AND action='reconcile'",
    )
    .bind(tenant_id)
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().naive_utc();
    if !due_since(last, interval_minutes, now) {
        return Ok(());
    }

    // 开关/熔断语义复用 decide（仅 Auto 才连设备）。
    if !matches!(
        super::decide(pool, tenant_id, "firewall_provision").await,
        super::AutomationDecision::Auto(_)
    ) {
        return Ok(());
    }
    let scope_config = scope_config.unwrap_or_default();

    // 期望集：audit 锚定的"应在设备"策略名（推送成功 - 已撤除）。
    let expected: Vec<String> = sqlx::query_scalar(
        "SELECT 'AUTO-T' || t.id || '-' || replace(t.fw_source_address, '/', '_')
                 || '-' || replace(t.fw_dest_port, '-', '_')
         FROM infra_resource_ticket t
         WHERE t.deleted = 0 AND t.tenant_id = $1
           AND t.resource_type = 'network'
           AND t.ticket_type IN ('create', 'network_change')
           AND t.ticket_status NOT IN ('rejected', 'cancelled', 'expired')
           AND coalesce(t.fw_source_address, '') <> ''
           AND coalesce(t.fw_dest_port, '') <> ''
           AND EXISTS (SELECT 1 FROM infra_automation_audit a
                       WHERE a.tenant_id = t.tenant_id AND a.ticket_id = t.id
                         AND a.action = 'auto_provision' AND a.result = 'executed')
           AND NOT EXISTS (SELECT 1 FROM infra_automation_audit r
                       WHERE r.tenant_id = t.tenant_id AND r.ticket_id = t.id
                         AND r.action = 'auto_revoke' AND r.result = 'executed'
                         AND r.policy_name = 'AUTO-T' || t.id || '-' || replace(t.fw_source_address, '/', '_')
                              || '-' || replace(t.fw_dest_port, '-', '_'))",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;

    // 设备侧列表（凭据缺失/网络失败 → 对账失败留痕，下轮重试）。
    let policies = super::firewall::list_device_policies(pool, tenant_id, &scope_config).await?;

    let mut orphans: Vec<String> = Vec::new();
    let mut unmanaged = 0usize;
    for entry in &policies {
        let Some(name) = policy_name_of(entry) else {
            continue;
        };
        if expected.iter().any(|e| *e == name) {
            continue;
        }
        match managed_ticket_id(&name) {
            // 托管前缀但期望集没有：真孤儿（工单已终结/已撤除/审计缺失）。
            Some(_) => orphans.push(name),
            None => unmanaged += 1,
        }
    }
    orphans.sort();

    // 自动撤除（开关默认关）：仅限工单已终结（rejected/cancelled/expired）
    // 或已有 auto_revoke=executed 审计的孤儿——delivered 工单的孤儿可能
    // 是 pre-0075 审计缺失导致的误判，策略可能仍在服务，只告警不撤。
    let mut revoked: Vec<String> = Vec::new();
    let mut alert_orphans = orphans.clone();
    if auto_revoke && !orphans.is_empty() {
        for name in &orphans {
            if auto_revoke_allowed(pool, tenant_id, name).await {
                let result =
                    super::firewall::revoke_policy(pool, tenant_id, &scope_config, name).await;
                super::audit(
                    pool,
                    tenant_id,
                    "firewall_provision",
                    managed_ticket_id(name),
                    "auto_revoke",
                    if result.success { "executed" } else { "failed" },
                    &format!("对账自动撤除：{}", result.detail),
                    None,
                    Some(name),
                )
                .await;
                if result.success {
                    revoked.push(name.clone());
                }
            }
        }
        alert_orphans.retain(|name| !revoked.contains(name));
        if !revoked.is_empty() {
            info!(tenant_id, count = revoked.len(), "对账自动撤除完成");
        }
    }

    let endpoint = super::firewall::endpoint_of(&scope_config).unwrap_or_default();
    let summary = format!(
        "期望 {} 条 / 设备 {} 条 / 孤儿 {} 条（自动撤除 {}）/ 非托管 {} 条",
        expected.len(),
        policies.len(),
        orphans.len(),
        revoked.len(),
        unmanaged
    );
    if !alert_orphans.is_empty() {
        let list = alert_orphans.join("、");
        if let Err(error) = notify_orphans(pool, tenant_id, &endpoint, alert_orphans.len(), &list).await {
            tracing::warn!(tenant_id, %error, "reconcile alert notification failed");
        }
    }
    info!(tenant_id, orphans = orphans.len(), unmanaged, "防火墙策略对账完成");
    super::audit(
        pool,
        tenant_id,
        "firewall_provision",
        None,
        "reconcile",
        "executed",
        &summary,
        None,
        None,
    )
    .await;
    Ok(())
}

/// 自动撤除资格：工单不存在/仍活跃（delivered 等）→ false（只告警）；
/// 工单已终结（rejected/cancelled/expired）或已有 auto_revoke=executed
/// 审计 → true（后者为重复撤除，remove_policy 404 容忍、无害）。
async fn auto_revoke_allowed(pool: &DbPool, tenant_id: i64, policy_name: &str) -> bool {
    let Some(ticket_id) = managed_ticket_id(policy_name) else {
        return false;
    };
    let status: Option<String> = sqlx::query_scalar(
        "SELECT ticket_status FROM infra_resource_ticket
         WHERE id=$1 AND tenant_id=$2 AND deleted=0",
    )
    .bind(ticket_id)
    .bind(tenant_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    match status.as_deref() {
        Some("rejected") | Some("cancelled") | Some("expired") => true,
        _ => {
            let revoked_before: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM infra_automation_audit
                 WHERE tenant_id=$1 AND ticket_id=$2 AND action='auto_revoke'
                   AND result='executed' AND policy_name=$3)",
            )
            .bind(tenant_id)
            .bind(ticket_id)
            .bind(policy_name)
            .fetch_one(pool)
            .await
            .unwrap_or(false);
            revoked_before
        }
    }
}

/// 对账孤儿告警：模板渲染直写通知（收件人 = 启用状态的超级管理员），
/// 模式照抄 expiry::send_reminders。
async fn notify_orphans(
    pool: &DbPool,
    tenant_id: i64,
    endpoint: &str,
    orphan_count: usize,
    orphan_list: &str,
) -> Result<(), sqlx::Error> {
    let template = sqlx::query_as::<_, (i64, String, String, String, i16)>(
        "SELECT id, code, nickname, content, type FROM system_notify_template
         WHERE code=$1 AND status=0 AND deleted=0 ORDER BY id LIMIT 1",
    )
    .bind(TEMPLATE_CODE)
    .fetch_optional(pool)
    .await?;
    let Some((template_id, code, nickname, content, template_type)) = template else {
        tracing::warn!("notify template {TEMPLATE_CODE} missing; reconcile alert skipped");
        return Ok(());
    };
    let content = content
        .replace("{endpoint}", endpoint)
        .replace("{orphanCount}", &orphan_count.to_string())
        .replace("{orphanList}", orphan_list);
    let params = serde_json::json!({
        "endpoint": endpoint,
        "orphanCount": orphan_count,
        "orphanList": orphan_list,
    })
    .to_string();

    let admins: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT ur.user_id FROM system_user_role ur
         JOIN system_role r ON r.id=ur.role_id AND r.deleted=0 AND r.status=0 AND r.code='super_admin'
         JOIN system_users u ON u.id=ur.user_id AND u.deleted=0 AND u.status=0
         WHERE ur.deleted=0",
    )
    .fetch_all(pool)
    .await?;
    for user_id in admins {
        if let Err(error) = sqlx::query(
            "INSERT INTO system_notify_message
             (id, user_id, user_type, template_id, template_code, template_nickname,
              template_content, template_type, template_params, read_status, creator,
              create_time, updater, update_time, deleted, tenant_id)
             VALUES (nextval('system_notify_message_seq'), $1, 2, $2, $3, $4,
                     $5, $6, $7, false, 'system', now(), 'system', now(), 0, $8)",
        )
        .bind(user_id)
        .bind(template_id)
        .bind(&code)
        .bind(&nickname)
        .bind(&content)
        .bind(i32::from(template_type))
        .bind(&params)
        .bind(tenant_id)
        .execute(pool)
        .await
        {
            tracing::warn!(user_id, %error, "failed to insert reconcile alert message");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{due_since, expected_policy_name, managed_ticket_id, policy_name_of};
    use chrono::NaiveDateTime;

    #[test]
    fn extracts_ticket_id_from_managed_prefix_only() {
        assert_eq!(
            managed_ticket_id("AUTO-T42-10.0.0.0_24-443"),
            Some(42)
        );
        assert_eq!(managed_ticket_id("manual-web-rule"), None);
        assert_eq!(managed_ticket_id("AUTO-Tx-bad"), None);
    }

    #[test]
    fn policy_name_matches_generate_rule() {
        // 与 firewall::generate_policy_name 输出逐字一致（对账锚点）。
        assert_eq!(
            expected_policy_name(7, "10.0.1.0/24", "8000-8010"),
            "AUTO-T7-10.0.1.0_24-8000_8010"
        );
    }

    #[test]
    fn reads_name_from_common_shapes() {
        assert_eq!(
            policy_name_of(&serde_json::json!({"name": "p1"})),
            Some("p1".to_string())
        );
        assert_eq!(
            policy_name_of(&serde_json::json!({"policyName": "p2"})),
            Some("p2".to_string())
        );
        assert_eq!(policy_name_of(&serde_json::json!({"id": 1})), None);
    }

    #[test]
    fn auto_revoke_never_targets_unmanaged() {
        // 无前缀策略即使开关开启也绝不自动撤（防御性断言，锁死语义）。
        assert_eq!(super::managed_ticket_id("manual-rule"), None);
    }

    #[test]
    fn throttle_respects_interval() {
        let now = NaiveDateTime::from_timestamp_opt(1_800_000_000, 0).unwrap();
        let recent = now - chrono::Duration::minutes(5);
        let old = now - chrono::Duration::minutes(60);
        assert!(!due_since(Some(recent), 30, now), "recent run must throttle");
        assert!(due_since(Some(old), 30, now), "old run must re-execute");
        assert!(due_since(None, 30, now), "first run always executes");
    }
}
