use serde::Deserialize;
use serde_json::Value;
use sqlx::{FromRow, Row};
use rustset_framework_database::{BindIn, DbPool, expand_in_placeholders};
use chrono::{TimeDelta, Utc};
use std::{net::IpAddr, sync::Arc, time::Duration};
use tokio::{sync::Semaphore, task::JoinSet, time};
use uuid::Uuid;

const LEASE_SECONDS: i64 = 30;
const PROBE_TIMEOUT_MS: u64 = 800;
const PROBES_PER_BATCH: usize = 64;

#[derive(Debug, FromRow)]
struct Job {
    id: String,
    tenant_id: i64,
    task_kind: String,
    payload: Value,
    attempt_count: i32,
    max_attempts: i32,
    timeout_seconds: i32,
    created_by: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScanPayload {
    target_ips: Vec<IpAddr>,
    ports: Vec<i32>,
}

/// 任务投递总线（§4.3 语义合同）：JetStream 承担投递与唤醒，
/// 数据库是任务状态唯一真相源——总线不可用时轮询兜底，可靠性不受损。
static TASK_BUS: std::sync::OnceLock<Option<rustset_framework_mq::JetStreamBus>> =
    std::sync::OnceLock::new();

/// 任务创建后的投递通知（best-effort）：发布失败仅告警，不作为任务
/// 受理凭据（"消息已发送"永远不冒充任务可靠性）。
pub(crate) fn notify_task_enqueued(task_id: &str, task_kind: &str) {
    let Some(bus) = TASK_BUS.get().and_then(Option::as_ref) else {
        return;
    };
    let bus = bus.clone();
    let task_id = task_id.to_owned();
    let task_kind = task_kind.to_owned();
    tokio::spawn(async move {
        let payload = serde_json::json!({ "taskId": task_id, "kind": task_kind });
        match bus
            .publish(&task_kind, &task_id, payload.to_string().as_bytes())
            .await
        {
            Ok(true) => {}
            Ok(false) => tracing::debug!(task_id, "task wake deduplicated"),
            Err(error) => {
                // DB 轮询兜底在 1s 内拾取；这里只留观测痕迹。
                tracing::warn!(task_id, %error, "task wake publish failed; DB polling covers delivery");
            }
        }
    });
}

pub(super) fn start(pool: DbPool) {
    let concurrency = std::env::var("SCAN_WORKER_CONCURRENCY")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(4)
        .clamp(1, 32);
    let worker_id = format!("{}-{}", std::process::id(), Uuid::new_v4());
    tokio::spawn(async move {
        let slots = Arc::new(Semaphore::new(concurrency));
        let mut poll_tick = time::interval(Duration::from_secs(1));
        let mut polls = 0_u8;

        // 投递总线：NATS_URL 未配置 → None（纯轮询）；配置了但连接失败 →
        // 显式告警后轮询兜底（数据库仍是任务真相源，可靠性不受损）。
        let wake = match rustset_framework_mq::connect_from_env().await {
            Ok(Some(bus)) => {
                if let Err(error) = bus.spawn_dead_letter_forwarder().await {
                    tracing::error!(%error, "failed to start dead-letter forwarder");
                }
                let wake = Arc::new(tokio::sync::Notify::new());
                let wake_subscription = spawn_wake_subscription(bus.clone(), wake.clone());
                if TASK_BUS.set(Some(bus)).is_err() {
                    tracing::warn!("task bus already initialized");
                }
                Some((wake, wake_subscription))
            }
            Ok(None) => None,
            Err(error) => {
                tracing::error!(%error, "NATS_URL configured but the task bus is unreachable; falling back to DB polling (tasks stay reliable, delivery latency degrades to 1s)");
                None
            }
        };

        let wake_notify = wake.as_ref().map(|(notify, _)| notify.clone());
        // 订阅任务的 JoinHandle：select! 循环里保持存活。
        let _subscription = wake.map(|(_, handle)| handle);

        loop {
            tokio::select! {
                _ = poll_tick.tick() => {},
                _ = async {
                    match &wake_notify {
                        Some(notify) => notify.notified().await,
                        None => std::future::pending::<()>().await,
                    }
                } => {},
            }
            if polls == 0
                && let Err(error) = recover_expired(&pool).await {
                    tracing::error!(?error, "failed to recover expired scan leases");
                }
            polls = (polls + 1) % 10;
            while let Ok(permit) = slots.clone().try_acquire_owned() {
                let job = match claim(&pool, &worker_id).await {
                    Ok(job) => job,
                    Err(error) => {
                        tracing::error!(?error, "failed to claim scan task");
                        drop(permit);
                        break;
                    }
                };
                let Some(job) = job else {
                    drop(permit);
                    break;
                };
                let job_pool = pool.clone();
                let owner = worker_id.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    run_claimed(job_pool, owner, job).await;
                });
            }
        }
    });
}

/// 唤醒订阅：durable "task-waker"（多 worker 消费组——每个唤醒事件
/// 只唤醒一个成员，其余靠 1s 兜底轮询）。消息本身只是信号，载荷不
/// 承载任务状态。
fn spawn_wake_subscription(
    bus: rustset_framework_mq::JetStreamBus,
    wake: Arc<tokio::sync::Notify>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let filter = format!("{}.*", bus.config().subject_prefix);
        let Ok(consumer) = bus.durable_consumer("task-waker", &filter).await else {
            tracing::error!("task wake subscription failed to bind; DB polling remains the delivery path");
            return;
        };
        loop {
            match rustset_framework_mq::JetStreamBus::fetch_batch(&consumer, 16, Duration::from_secs(5)).await {
                Ok(batch) => {
                    for message in batch {
                        if let Err(error) = message.ack().await {
                            tracing::warn!(%error, "task wake ack failed; redelivery is harmless");
                        }
                        wake.notify_one();
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "task wake fetch failed; retrying");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    })
}



async fn claim(pool: &DbPool, worker_id: &str) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as::<_, Job>(
        "WITH candidate AS (
             SELECT id FROM infra_task
             WHERE task_kind IN ('scan','inspection','asset_discovery') AND status IN ('queued','retrying')
               AND deleted=0 AND cancel_requested=false AND next_attempt_at <= now()
             ORDER BY next_attempt_at,create_time
             FOR UPDATE SKIP LOCKED LIMIT 1
         )
         UPDATE infra_task task SET status='running',lease_owner=$1,
             lease_expires_at=$2,heartbeat_at=now(),
             attempt_count=attempt_count+1,start_time=COALESCE(start_time,now()::text),
             end_time=NULL,error_message=NULL,completed_targets=0,
             found_assets=0,found_risks=0,update_time=now()
         FROM candidate WHERE task.id=candidate.id
         RETURNING task.id,task.tenant_id,task.task_kind,task.payload,task.attempt_count,
             task.max_attempts,task.timeout_seconds,task.created_by",
    )
    .bind(worker_id)
    .bind(Utc::now() + TimeDelta::try_seconds(LEASE_SECONDS).unwrap_or_default())
    .fetch_optional(pool)
    .await
}

async fn recover_expired(pool: &DbPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE infra_task SET
             status=CASE
                 WHEN cancel_requested THEN 'cancelled'
                 WHEN attempt_count >= max_attempts THEN 'failed'
                 ELSE 'retrying' END,
             error_message=CASE
                 WHEN cancel_requested THEN '任务已取消'
                 WHEN attempt_count >= max_attempts THEN '执行租约过期，已达到最大重试次数'
                 ELSE '执行租约过期，等待重试' END,
             next_attempt_at=CASE
                 WHEN attempt_count < max_attempts AND NOT cancel_requested
                 THEN $1 ELSE next_attempt_at END,
             end_time=CASE
                 WHEN cancel_requested OR attempt_count >= max_attempts THEN now()::text
                 ELSE NULL END,
             lease_owner=NULL,lease_expires_at=NULL,update_time=now()
         WHERE task_kind IN ('scan','inspection','asset_discovery') AND status='running' AND deleted=0
           AND lease_expires_at < now()",
    )
    // chrono-computed replacement for `now()+interval '5 seconds'` (§4.1.2)
    .bind(Utc::now() + TimeDelta::try_seconds(5).unwrap_or_default())
    .execute(pool)
    .await?;
    Ok(())
}

async fn run_claimed(pool: DbPool, owner: String, job: Job) {
    let timeout = Duration::from_secs(job.timeout_seconds.max(1) as u64);
    let outcome = time::timeout(timeout, execute_job(&pool, &owner, &job)).await;
    let result = match outcome {
        Ok(result) => result,
        Err(_) => Err("任务执行超时".to_owned()),
    };
    match result {
        Ok((assets, risks)) => {
            let completed = sqlx::query(
                "UPDATE infra_task SET status='completed',found_assets=$3,found_risks=$4,
                     end_time=now()::text,lease_owner=NULL,lease_expires_at=NULL,
                     heartbeat_at=now(),error_message=NULL,update_time=now()
                 WHERE id=$1 AND lease_owner=$2 AND status='running'
                   AND cancel_requested=false",
            )
            .bind(&job.id)
            .bind(&owner)
            .bind(assets)
            .bind(risks)
            .execute(&pool)
            .await;
            match completed {
                Ok(result) if result.rows_affected() == 0 => {
                    let _ = finish_cancelled(&pool, &owner, &job.id).await;
                }
                Ok(_) => {
                    // 事件触发：任务完成 → 匹配「扫描完成」流程
                    crate::workflow::trigger_by_event(
                        &pool,
                        job.tenant_id,
                        "扫描完成",
                        "task",
                        &job.id,
                        serde_json::json!({
                            "taskId": job.id,
                            "taskKind": job.task_kind,
                            "foundAssets": assets,
                            "foundRisks": risks,
                        }),
                    ).await;
                }
                Err(error) => {
                    tracing::error!(task_id = job.id, ?error, "failed to complete scan task");
                }
            }
        }
        Err(reason) if reason == "任务已取消" => {
            let _ = finish_cancelled(&pool, &owner, &job.id).await;
        }
        Err(reason) => {
            let retrying = job.attempt_count < job.max_attempts;
            let delay = 5_i64.saturating_mul(1_i64 << (job.attempt_count - 1).clamp(0, 6));
            let status = if retrying { "retrying" } else { "failed" };
            if let Err(error) = sqlx::query(
                "UPDATE infra_task SET status=$3,error_message=$4,
                     next_attempt_at=CASE WHEN $3='retrying'
                         THEN $5 ELSE next_attempt_at END,
                     end_time=CASE WHEN $3='failed' THEN now()::text ELSE NULL END,
                     lease_owner=NULL,lease_expires_at=NULL,update_time=now()
                 WHERE id=$1 AND lease_owner=$2 AND status='running'",
            )
            .bind(&job.id)
            .bind(&owner)
            .bind(status)
            .bind(reason)
            .bind(Utc::now() + TimeDelta::try_seconds(delay).unwrap_or_default())
            .execute(&pool)
            .await
            {
                tracing::error!(task_id = job.id, ?error, "failed to retry scan task");
            }
        }
    }
}

async fn execute_job(pool: &DbPool, owner: &str, job: &Job) -> Result<(i32, i32), String> {
    let payload: ScanPayload = serde_json::from_value(job.payload.clone())
        .map_err(|_| "任务参数无效，无法恢复执行".to_owned())?;
    if payload.target_ips.is_empty()
        || payload.target_ips.len() > 64
        || payload.ports.is_empty()
        || payload.ports.len() > 65_535
        || payload
            .ports
            .iter()
            .any(|port| !(1..=65_535).contains(port))
    {
        return Err("任务目标或端口范围无效".to_owned());
    }

    if job.task_kind == "inspection" {
        let tenant =
            rustset_framework_tenant::TenantContext::from_persisted_id(Some(job.tenant_id))
                .map_err(|error| error.message().to_owned())?;
        return crate::inspection::execute_queued(
            pool,
            &tenant,
            &job.id,
            owner,
            payload.target_ips,
            payload.ports,
        )
        .await;
    }
    execute_scan(pool, owner, job, payload).await
}

async fn execute_scan(
    pool: &DbPool,
    owner: &str,
    job: &Job,
    payload: ScanPayload,
) -> Result<(i32, i32), String> {
    let mut found_assets = 0;
    let mut found_risks = 0;
    let mut observed_risk_keys = Vec::new();
    for ip in payload.target_ips {
        let mut ip_open = false;
        let mut open_ports = Vec::new();
        for ports in payload.ports.chunks(PROBES_PER_BATCH) {
            ensure_active(pool, owner, &job.id).await?;
            let mut probes = JoinSet::new();
            for &port in ports {
                probes.spawn(async move {
                    let socket = std::net::SocketAddr::new(ip, port as u16);
                    let open = time::timeout(
                        Duration::from_millis(PROBE_TIMEOUT_MS),
                        tokio::net::TcpStream::connect(socket),
                    )
                    .await
                    .is_ok_and(|result| result.is_ok());
                    (port, open)
                });
            }
            while let Some(result) = probes.join_next().await {
                let (port, open) = result.map_err(|error| error.to_string())?;
                if open {
                    ip_open = true;
                    open_ports.push(port);
                    found_risks += 1;
                    observed_risk_keys.push(format!("task_scan:{}:{ip}:{port}", job.id));
                    save_open_port_risk(pool, job, ip, port).await?;
                }
            }
            renew_lease(pool, owner, &job.id).await?;
        }
        if ip_open {
            found_assets += 1;
        }
        // 扫描观测写台账（0092-0094）：scan/asset_discovery 统一走台账
        // upsert（每个目标 IP 都按网段归类，infra_asset 不再写入）。
        upsert_ledger_asset(pool, job, ip, &open_ports).await?;
    }
    // With no observed keys the old `NOT (key = ANY('{}'))` resolved every
    // matching row; an empty NOT IN list would instead match none, so the
    // exclusion clause is dropped entirely.
    let exclusion = if observed_risk_keys.is_empty() {
        String::new()
    } else {
        format!(
            " AND inspection_key NOT IN ({})",
            expand_in_placeholders(&observed_risk_keys, 3)
        )
    };
    sqlx::query(
        sqlx::AssertSqlSafe(format!(
            "UPDATE infra_risk SET status='resolved',update_time=now()
             WHERE tenant_id=$1 AND source_type='scan_task' AND deleted=0
               AND inspection_key LIKE $2{exclusion}
               AND status NOT IN ('ignored','false_positive','resolved')",
        ),
    ))
    .bind(job.tenant_id)
    .bind(format!("task_scan:{}:%", job.id))
    .bind_in(&observed_risk_keys)
    .execute(pool)
    .await
    .map_err(|error| error.to_string())?;
    Ok((found_assets, found_risks))
}

/// 部门深度表（同租户部门平表逐层上溯，量级小）；未登记/悬空按 0 层。
async fn load_dept_depths(
    pool: &DbPool,
    tenant_id: i64,
) -> std::collections::HashMap<i64, i32> {
    let mut depths = std::collections::HashMap::new();
    let rows: Vec<(i64, Option<i64>)> = sqlx::query_as(
        "SELECT id, parent_id FROM system_dept WHERE tenant_id=$1 AND deleted=0",
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    for (id, parent) in &rows {
        let mut depth = 0i32;
        let mut cur = *parent;
        for _ in 0..16 {
            match cur {
                Some(pid) if pid > 0 => {
                    depth += 1;
                    match rows.iter().find(|(row_id, _)| row_id == &pid) {
                        Some((_, grand)) => cur = *grand,
                        None => break,
                    }
                }
                _ => break,
            }
        }
        depths.insert(*id, depth);
    }
    depths
}

/// 未归类地址风险闭环：IP 被归类（配了网段或登记台账）后自动关闭。
async fn resolve_unknown_ip_risk(
    pool: &DbPool,
    tenant_id: i64,
    ip_text: &str,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE infra_risk SET status='resolved', update_time=now()
         WHERE tenant_id=$1 AND inspection_key=$2
           AND status NOT IN ('ignored','false_positive','resolved')",
    )
    .bind(tenant_id)
    .bind(format!("unknown_ip:{ip_text}"))
    .execute(pool)
    .await
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 未归类地址：不在任何已配置网段 → 中危风险（去重键 unknown_ip:{ip}，
/// 重复扫描不重开已忽略/误报的条目；归类后由 resolve_unknown_ip_risk 闭环）。
async fn save_unknown_ip_risk(
    pool: &DbPool,
    job: &Job,
    ip_text: &str,
) -> Result<(), String> {
    let key = format!("unknown_ip:{ip_text}");
    sqlx::query(
        "INSERT INTO infra_risk
            (id,asset_ip,port,severity,description,solution,status,inspection_key,tenant_id,source_type)
         VALUES($1,$2,0,'Medium',$3,$4,'open',$5,$6,'scan_task')
         ON CONFLICT(tenant_id,inspection_key)
             WHERE deleted=0 AND inspection_key IS NOT NULL
         DO UPDATE SET description=EXCLUDED.description,
             status=CASE WHEN infra_risk.status IN ('ignored','false_positive') THEN infra_risk.status ELSE 'open' END,
             update_time=now()",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(ip_text)
    .bind(format!("扫描发现未归类地址 {ip_text}：不在任何已配置资产网段内"))
    .bind("核实来源：在资产网段中补充该地址所属网段，或在台账中登记为云资产/物理资产/终端")
    .bind(&key)
    .bind(job.tenant_id)
    .execute(pool)
    .await
    .map_err(|error| error.to_string())?;
    crate::workflow::trigger_by_event(
        pool,
        job.tenant_id,
        "风险新增",
        "risk",
        &key,
        serde_json::json!({
            "inspectionKey": key,
            "taskId": job.id,
            "assetIp": ip_text,
            "port": 0,
        }),
    ).await;
    Ok(())
}

/// 扫描观测写台账（0092-0094）：按 IP 命中已有云/物理资产则只刷新
/// ports/last_scanned；未命中则对资产网段池（infra_asset_segment）做最长
/// 前缀匹配归类，命中云/物理段自动建「未分配」行（部门空，人工认领）；
/// 网段也未命中不建行（仅计任务 foundAssets）。IPv6 不做网段归类
/// （与 CMDB 网络区域的前缀匹配口径一致）。
async fn upsert_ledger_asset(
    pool: &DbPool,
    job: &Job,
    ip: IpAddr,
    open_ports: &[i32],
) -> Result<(), String> {
    let ip_text = ip.to_string();
    let ports = serde_json::to_string(open_ports).map_err(|error| error.to_string())?;
    let last_scanned = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();

    // 已登记：云资产主用 IP / 物理资产管理与业务 IP。
    let cloud_hit = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM infra_cloud_resource
         WHERE tenant_id=$1 AND ip_address=$2 AND deleted=0 LIMIT 1",
    )
    .bind(job.tenant_id)
    .bind(&ip_text)
    .fetch_optional(pool)
    .await
    .map_err(|error| error.to_string())?;
    let target = if let Some(id) = cloud_hit {
        Some((id, "infra_cloud_resource"))
    } else {
        let physical_hit = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM infra_physical_resource
             WHERE tenant_id=$1 AND deleted=0
               AND (management_ip=$2 OR business_ip=$2) LIMIT 1",
        )
        .bind(job.tenant_id)
        .bind(&ip_text)
        .fetch_optional(pool)
        .await
        .map_err(|error| error.to_string())?;
        physical_hit.map(|id| (id, "infra_physical_resource"))
    };
    if let Some((id, table)) = target {
        resolve_unknown_ip_risk(pool, job.tenant_id, &ip_text).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET ports=$2, last_scanned=$3, updater=$4, update_time=now()
             WHERE id=$1"
        )))
        .bind(id)
        .bind(&ports)
        .bind(&last_scanned)
        .bind(&job.created_by)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
        return Ok(());
    }

    // 新发现：资产网段池最长前缀匹配（仅 IPv4）。
    let IpAddr::V4(v4) = ip else {
        return Ok(());
    };
    // 范围制匹配（0095）：网段以数值起止存储，支持单 IP/CIDR/范围表达式；
    // 多段命中时取跨度最小（最具体）者。
    // 网段池匹配 + 部门归属：命中最具体网段时继承其绑定部门
    // （dept_id 为空的网段只做平面归类，不归属部门）。
    let segments = sqlx::query(
        "SELECT asset_type, start_ip, end_ip, dept_id FROM infra_asset_segment
         WHERE tenant_id=$1 AND deleted=0
           AND start_ip IS NOT NULL AND end_ip IS NOT NULL",
    )
    .bind(job.tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|error| error.to_string())?;
    let ip_num = u32::from(v4) as i64;
    let mut matches: Vec<(i64, String, Option<i64>)> = Vec::new();
    for row in &segments {
        let asset_type: String = row.get("asset_type");
        let start: i64 = row.get("start_ip");
        let end: i64 = row.get("end_ip");
        let dept_id: Option<i64> = row.get("dept_id");
        if start <= ip_num && ip_num <= end {
            matches.push((end - start, asset_type, dept_id));
        }
    }
    if matches.is_empty() {
        // 不在任何已配置网段：进风险管理（中危），归类后自动闭环。
        save_unknown_ip_risk(pool, job, &ip_text).await?;
        return Ok(());
    }
    // 最具体优先：跨度最小者胜；等跨度（父/子同段多级绑定时）取部门链
    // 更深（更具体）的一级，保证层级归属确定性。
    let dept_depths = load_dept_depths(pool, job.tenant_id).await;
    let depth_of = |dept: &Option<i64>| -> i32 {
        match dept {
            Some(id) => dept_depths.get(id).copied().unwrap_or(0),
            None => -1,
        }
    };
    let mut best = matches[0].clone();
    for candidate in matches.iter().skip(1) {
        let best_depth = depth_of(&best.2);
        let cand_depth = depth_of(&candidate.2);
        if candidate.0 < best.0 || (candidate.0 == best.0 && cand_depth > best_depth) {
            best = candidate.clone();
        }
    }
    let (_, asset_type, segment_dept_id) = best;
    // 办公网段：已申报终端（IP 分配记录/终端行可对上）不动；未申报终端
    // 建 status='unregistered' 行（扫描拿不到 MAC，记 UNREG-{ip} 合成值，
    // 同 IP 重扫按 ip+status 去重），终端页「未申报」页签可筛选、人工核实。
    if asset_type == "office" {
        let known = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM infra_terminal
             WHERE tenant_id=$1 AND deleted=0 AND status <> 'unregistered'
               AND ip_address=$2 LIMIT 1",
        )
        .bind(job.tenant_id)
        .bind(&ip_text)
        .fetch_optional(pool)
        .await
        .map_err(|error| error.to_string())?;
        if known.is_some() {
            resolve_unknown_ip_risk(pool, job.tenant_id, &ip_text).await?;
            return Ok(());
        }
        let unregistered = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM infra_terminal
             WHERE tenant_id=$1 AND deleted=0 AND status='unregistered'
               AND ip_address=$2 LIMIT 1",
        )
        .bind(job.tenant_id)
        .bind(&ip_text)
        .fetch_optional(pool)
        .await
        .map_err(|error| error.to_string())?;
        if let Some(id) = unregistered {
            sqlx::query(
                "UPDATE infra_terminal SET update_time=now(), updater=$2 WHERE id=$1",
            )
            .bind(id)
            .bind(&job.created_by)
            .execute(pool)
            .await
            .map_err(|error| error.to_string())?;
            resolve_unknown_ip_risk(pool, job.tenant_id, &ip_text).await?;
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO infra_terminal
                (mac_address, hostname, device_type, ip_address, network_zone,
                 status, creator, updater, tenant_id)
             VALUES ($1,$2,'unknown',$3,'office','unregistered',$4,$4,$5)",
        )
        .bind(format!("UNREG-{ip_text}"))
        .bind(format!("未申报终端 {ip_text}"))
        .bind(&ip_text)
        .bind(&job.created_by)
        .bind(job.tenant_id)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
        resolve_unknown_ip_risk(pool, job.tenant_id, &ip_text).await?;
        return Ok(());
    }
    let name = if open_ports.is_empty() {
        format!("Host {ip_text}")
    } else {
        format!("Discovered {ip_text}")
    };
    if asset_type == "cloud" {
        sqlx::query(
            "INSERT INTO infra_cloud_resource
                (ecs_name, ecs_status, cloud_region, cloud_category, ip_address, ports,
                 last_scanned, customer_name, application_status, delivery_status,
                 creator, updater, tenant_id, dept_id)
             VALUES ($1,'运行中','','',$2,$3,$4,'扫描发现','待审核','待交付',$5,$5,$6,$7)",
        )
        .bind(&name)
        .bind(&ip_text)
        .bind(&ports)
        .bind(&last_scanned)
        .bind(&job.created_by)
        .bind(job.tenant_id)
        .bind(segment_dept_id)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
        resolve_unknown_ip_risk(pool, job.tenant_id, &ip_text).await?;
    } else {
        sqlx::query(
            "INSERT INTO infra_physical_resource
                (ecs_name, ecs_status, cloud_region, cloud_category, customer_name,
                 management_ip, deployment_type, ports, last_scanned, creator, updater,
                 tenant_id, dept_id)
             VALUES ($1,'available','','','扫描发现',$2,'standalone',$3,$4,$5,$5,$6,$7)",
        )
        .bind(&name)
        .bind(&ip_text)
        .bind(&ports)
        .bind(&last_scanned)
        .bind(&job.created_by)
        .bind(job.tenant_id)
        .bind(segment_dept_id)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;
        resolve_unknown_ip_risk(pool, job.tenant_id, &ip_text).await?;
    }
    Ok(())
}

pub(crate) async fn ensure_active(pool: &DbPool, owner: &str, task_id: &str) -> Result<(), String> {
    let state: Option<(bool,)> = sqlx::query_as(
        "SELECT cancel_requested FROM infra_task
         WHERE id=$1 AND lease_owner=$2 AND status='running'",
    )
    .bind(task_id)
    .bind(owner)
    .fetch_optional(pool)
    .await
    .map_err(|error| error.to_string())?;
    match state {
        Some((false,)) => Ok(()),
        Some((true,)) => Err("任务已取消".to_owned()),
        None => Err("任务执行租约已失效".to_owned()),
    }
}

pub(crate) async fn renew_lease(pool: &DbPool, owner: &str, task_id: &str) -> Result<(), String> {
    let affected = sqlx::query(
        "UPDATE infra_task SET heartbeat_at=now(),
             lease_expires_at=$3,update_time=now()
         WHERE id=$1 AND lease_owner=$2 AND status='running' AND cancel_requested=false",
    )
    .bind(task_id)
    .bind(owner)
    .bind(Utc::now() + TimeDelta::try_seconds(LEASE_SECONDS).unwrap_or_default())
    .execute(pool)
    .await
    .map_err(|error| error.to_string())?
    .rows_affected();
    if affected == 1 {
        Ok(())
    } else {
        Err("任务已取消".to_owned())
    }
}

async fn save_open_port_risk(
    pool: &DbPool,
    job: &Job,
    ip: IpAddr,
    port: i32,
) -> Result<(), String> {
    let key = format!("task_scan:{}:{ip}:{port}", job.id);
    sqlx::query(
        "INSERT INTO infra_risk
            (id,asset_ip,port,severity,description,status,inspection_key,tenant_id,source_type)
         VALUES($1,$2,$3,'Low',$4,'open',$5,$6,'scan_task')
         ON CONFLICT(tenant_id,inspection_key)
             WHERE deleted=0 AND inspection_key IS NOT NULL
         DO UPDATE SET description=EXCLUDED.description,
             status=CASE WHEN infra_risk.status='resolved' THEN 'open' ELSE infra_risk.status END,
             update_time=now()",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(ip.to_string())
    .bind(port)
    .bind(format!("扫描任务发现 TCP 端口 {port} 开放"))
    .bind(&key)
    .bind(job.tenant_id)
    .execute(pool)
    .await
    .map_err(|error| error.to_string())?;
    // 事件触发：风险新增/复发 → 匹配「风险新增」流程
    // 幂等：biz_id=inspection_key（稳定标识），同风险只触发一次。
    crate::workflow::trigger_by_event(
        pool,
        job.tenant_id,
        "风险新增",
        "risk",
        &key,
        serde_json::json!({
            "inspectionKey": key,
            "taskId": job.id,
            "assetIp": ip.to_string(),
            "port": port,
        }),
    ).await;
    Ok(())
}

async fn finish_cancelled(pool: &DbPool, owner: &str, task_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE infra_task SET status='cancelled',error_message='任务已取消',
             end_time=now()::text,lease_owner=NULL,lease_expires_at=NULL,update_time=now()
         WHERE id=$1 AND lease_owner=$2 AND status='running'",
    )
    .bind(task_id)
    .bind(owner)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustset_framework_tenant::TenantContext;

    #[test]
    fn durable_payload_is_strict_and_replayable() {
        let parsed: ScanPayload = serde_json::from_value(serde_json::json!({
            "targetIps": ["127.0.0.1"],
            "ports": [22, 443]
        }))
        .unwrap();
        assert_eq!(
            parsed.target_ips,
            vec!["127.0.0.1".parse::<IpAddr>().unwrap()]
        );
        assert_eq!(parsed.ports, vec![22, 443]);
    }

    #[tokio::test]
    #[ignore = "requires TEST_DATABASE_URL with the latest migrations"]
    async fn claims_idempotently_probes_and_recovers_an_expired_lease() {
        let pool = DbPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port() as i32;
        let accept = tokio::spawn(async move {
            let _ = listener.accept().await;
        });
        let tenant = TenantContext::from_persisted_id(Some(1)).unwrap();
        let key = format!("worker-test-{}", Uuid::new_v4());
        let first = super::super::enqueue(
            &pool,
            &tenant,
            "test",
            "worker integration",
            "127.0.0.1",
            "scan",
            "custom",
            vec!["127.0.0.1".parse().unwrap()],
            vec![port],
            Some(&key),
            Some(3),
            Some(30),
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        let duplicate = super::super::enqueue(
            &pool,
            &tenant,
            "test",
            "worker integration duplicate",
            "127.0.0.1",
            "scan",
            "custom",
            vec!["127.0.0.1".parse().unwrap()],
            vec![port],
            Some(&key),
            Some(3),
            Some(30),
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        assert_eq!(first, duplicate);

        let owner = "integration-worker";
        let job = claim(&pool, owner).await.unwrap().unwrap();
        assert_eq!(job.id, first);
        assert_eq!(execute_job(&pool, owner, &job).await.unwrap(), (1, 1));
        accept.await.unwrap();
        sqlx::query("UPDATE infra_task SET lease_expires_at=now()-interval '1 second' WHERE id=$1")
            .bind(&first)
            .execute(&pool)
            .await
            .unwrap();
        recover_expired(&pool).await.unwrap();
        let status: String = sqlx::query_scalar("SELECT status FROM infra_task WHERE id=$1")
            .bind(&first)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "retrying");
        sqlx::query("DELETE FROM infra_risk WHERE inspection_key LIKE $1")
            .bind(format!("task_scan:{first}:%"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM infra_task WHERE id=$1")
            .bind(first)
            .execute(&pool)
            .await
            .unwrap();

        let inspection_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let inspection_port = inspection_listener.local_addr().unwrap().port() as i32;
        let inspection_accept = tokio::spawn(async move {
            let _ = inspection_listener.accept().await;
        });
        let inspection_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO infra_task
                (id,name,target,status,port_policy,created_by,tenant_id,task_kind,
                 scan_ports,total_targets,payload,max_attempts,timeout_seconds)
             VALUES($1,'inspection worker test','127.0.0.1','queued','custom','test',
                    1,'inspection',$2,1,$3,3,30)",
        )
        .bind(&inspection_id)
        .bind(vec![inspection_port])
        .bind(serde_json::json!({
            "targetIps":["127.0.0.1"],
            "ports":[inspection_port]
        }))
        .execute(&pool)
        .await
        .unwrap();
        let inspection_job = claim(&pool, owner).await.unwrap().unwrap();
        assert_eq!(inspection_job.id, inspection_id);
        assert_eq!(
            execute_job(&pool, owner, &inspection_job).await.unwrap(),
            (1, 1)
        );
        inspection_accept.await.unwrap();
        let inspection_results = crate::inspection::load_results(&pool, &tenant, &inspection_id)
            .await
            .unwrap();
        assert_eq!(inspection_results.len(), 1);
        assert_eq!(inspection_results[0].open_ports, vec![inspection_port]);
        assert_eq!(inspection_results[0].risks.len(), 1);
        sqlx::query(
            "DELETE FROM infra_risk WHERE id=ANY(
                 SELECT unnest(risk_ids) FROM infra_inspection_result WHERE task_id=$1)",
        )
        .bind(&inspection_id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM infra_inspection_result WHERE task_id=$1")
            .bind(&inspection_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM infra_task WHERE id=$1")
            .bind(inspection_id)
            .execute(&pool)
            .await
            .unwrap();
    }
}
