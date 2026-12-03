use rustset_framework_database::{DatabaseConfig, DatabaseFlavor, DbPool, connect, migrate};
use serde_json::{Value, json};
use sqlx::Row;

/// 当前方言（脚本导出 DB_FLAVOR；默认 postgres）。
fn flavor() -> DatabaseFlavor {
    DatabaseFlavor::detect()
}

/// 重跑指定迁移文件（方言各自的版本），验证幂等性。
/// openGauss 链含 LOCK TABLE，必须在事务块内执行。
async fn rerun_migration_file(pool: &DbPool, file: &str) {
    let path = format!(
        "{}/../../../sql/{}/{}",
        env!("CARGO_MANIFEST_DIR"),
        flavor().migration_dir(),
        file
    );
    let sql = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {path}: {error}"));
    let mut tx = pool.begin().await.expect("rerun transaction");
    // 文件来自仓库内的方言迁移目录（受控输入）。
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&mut *tx)
        .await
        .unwrap_or_else(|error| panic!("rerun {file}: {error}"));
    tx.commit().await.expect("rerun commit");
}

#[tokio::test]
#[ignore = "run with script/test-database-migrations.sh"]
async fn applies_all_migrations_to_empty_postgres() {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL is required");
    let config = DatabaseConfig::new(url, 1, 5, std::time::Duration::from_secs(10))
        .expect("valid test database config");
    let pool = connect(&config).await.expect("connect test database");
    migrate(&pool).await.expect("apply complete migration set");

    // New migrations are deliberately rerunnable because operators may need
    let applied: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
        .fetch_one(&pool)
        .await
        .expect("read migration history");
    assert_eq!(applied, 101);
    // 0101：办公网IP申报页改版为终端设备工单页，菜单更名 + 路由改 terminal。
    let terminal_ticket_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id = 30385 AND deleted = 0
           AND name = '终端设备工单' AND path = 'terminal'",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal ticket menu baseline");
    assert_eq!(terminal_ticket_menu, 1, "terminal ticket menu must be renamed once");
    let high_risk_rules: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_high_risk_port_rule WHERE enabled AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read high-risk port baseline");
    assert!(high_risk_rules >= 18);
    let risk_source_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_risk'
           AND column_name IN ('source_type','source_id','rule_id')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect network-policy risk linkage");
    assert_eq!(risk_source_columns, 3);
    // 0060：MCP API Key 表 + 基础设置菜单 + 超管授权。
    let mcp_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30370 AND deleted = 0 AND component = 'system/mcp/key/index'",
    )
    .fetch_one(&pool)
    .await
    .expect("read mcp menu baseline");
    assert_eq!(mcp_menu, 1, "mcp-key menu must be seeded once");
    let mcp_key_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='system_mcp_api_key'
           AND column_name IN ('api_key_hash','key_prefix','user_id','enabled','expires_time','last_used_time')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect system_mcp_api_key columns");
    assert_eq!(mcp_key_columns, 6);
    let mcp_super_admin_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'super_admin'
         WHERE rm.menu_id BETWEEN 30370 AND 30374 AND rm.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read mcp menu grants");
    assert_eq!(mcp_super_admin_grants, 5, "mcp page + 4 buttons granted to super_admin");
    // 0061：平台作为 MCP 客户端的外部服务器登记表 + 控制台菜单。
    let mcp_client_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30375 AND deleted = 0 AND component = 'ai/model/mcpServer/index.vue'",
    )
    .fetch_one(&pool)
    .await
    .expect("read ai mcp-server menu baseline");
    assert_eq!(mcp_client_menu, 1, "ai mcp-server menu must be seeded once");
    let mcp_client_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'super_admin'
         WHERE rm.menu_id BETWEEN 30375 AND 30380 AND rm.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read ai mcp-server menu grants");
    assert_eq!(mcp_client_grants, 6, "ai mcp-server page + 5 buttons granted to super_admin");
    let mcp_server_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='ai' AND table_name='mcp_server'
           AND column_name IN ('auth_header','auth_token','server_info','tool_count','last_sync_time','last_error')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ai.mcp_server columns");
    assert_eq!(mcp_server_columns, 6);
    // 0062：流程引擎三张表 + 运营流程菜单 + 通知模板 + 示例定义。
    let flow_tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables
         WHERE table_schema='public' AND table_name IN ('infra_flow_definition','infra_flow_instance','infra_flow_step')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect flow engine tables");
    assert_eq!(flow_tables, 3, "flow engine tables must exist");
    let flow_menu_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'super_admin'
         WHERE rm.menu_id BETWEEN 30362 AND 30368 AND rm.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read flow menu grants");
    assert_eq!(flow_menu_grants, 7, "flow pages + buttons granted to super_admin");
    let flow_templates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_notify_template
         WHERE code IN ('flow_step_todo','flow_step_timeout') AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read flow notify templates");
    assert_eq!(flow_templates, 2);
    let flow_sample: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE name = '网络开通标准流程（示例）' AND tenant_id = 1 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read sample flow definition");
    assert_eq!(flow_sample, 1);
    // 0063：DAG 出口列 + 工单链吸收种子流程。
    let flow_next_column: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_flow_step' AND column_name='next'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect infra_flow_step.next");
    assert_eq!(flow_next_column, 1, "infra_flow_step.next must exist");
    let ticket_flow: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE name = '资源交付流程（标准）' AND tenant_id = 1 AND deleted = 0 AND status = 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read ticket flow seed");
    assert_eq!(
        ticket_flow, 1,
        "0068 起影子交付流程停用（资源工单链原生化）"
    );
    // 0066：办公网IP申报流程（启用，含 MAC/人员信息 payload 契约）+ 申报通知模板。
    let office_ip_flow: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE name = '办公网IP申报流程' AND tenant_id = 1 AND deleted = 0 AND status = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read office IP flow seed");
    assert_eq!(office_ip_flow, 1, "office IP application flow must be seeded enabled");
    let office_ip_template: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_notify_template
         WHERE code = 'office_ip_apply_notice' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read office IP notify template");
    assert_eq!(office_ip_template, 1);
    // 0067：云资产/网络策略申请流程（申请中心，启用）+ 两张申报通知模板；
    // 0088 把流程定义改名「云资产申请流程」。
    for apply_flow in ["云资产申请流程", "网络策略申请流程"] {
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM infra_flow_definition
             WHERE name = $1 AND tenant_id = 1 AND deleted = 0 AND status = 0",
        )
        .bind(apply_flow)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|_| panic!("read {apply_flow} seed"));
        assert_eq!(seeded, 1, "{apply_flow} must be seeded enabled");
    }
    // 网络策略流程必须含高危端口检测前置（check_risk_port）与安全会签
    // 条件步骤——结构断言，防止种子 JSON 嵌套层级写错。
    let network_definition: Value = sqlx::query_scalar(
        "SELECT definition FROM infra_flow_definition
         WHERE name = '网络策略申请流程' AND tenant_id = 1 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read network flow definition");
    let network_steps = network_definition
        .get("steps")
        .and_then(Value::as_array)
        .expect("network flow steps array");
    assert!(
        network_steps
            .iter()
            .any(|s| s["config"]["action"] == json!("check_risk_port")),
        "network flow must start with the high-risk port check"
    );
    assert!(
        network_steps.iter().any(|s| s["key"] == json!("sec_approve")
            && s["condition"]["field"] == json!("risk_port_hit")),
        "network flow must gate countersign on risk_port_hit"
    );
    let apply_templates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_notify_template
         WHERE code IN ('resource_apply_notice','network_apply_notice') AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read apply notify templates");
    assert_eq!(apply_templates, 2);
    // 0068：资源工单链原生化——变更申请流程 + 台账触发审批流程 + 变更通知模板。
    for native_flow in ["资源变更申请流程", "资源工单审批流程（台账触发）"] {
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM infra_flow_definition
             WHERE name = $1 AND tenant_id = 1 AND deleted = 0 AND status = 0",
        )
        .bind(native_flow)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|_| panic!("read {native_flow} seed"));
        assert_eq!(seeded, 1, "{native_flow} must be seeded enabled");
    }
    let change_template: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_notify_template
         WHERE code = 'ticket_change_notice' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read change notify template");
    assert_eq!(change_template, 1);
    // 0069：办公网IP申报独立页菜单 + 超管授权；流程定义含配置/交付环节
    // （审批→配置→交付→完成，与资源工单链同构）。
    let office_ip_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id = 30385 AND parent_id = 30344 AND sort = 0
           AND component = 'asset-ops/office-ip/index' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read office-ip menu");
    assert_eq!(office_ip_menu, 1, "office-ip page must be seeded first in ops-center");
    let office_ip_definition: Value = sqlx::query_scalar(
        "SELECT definition FROM infra_flow_definition
         WHERE name = '办公网IP申报流程' AND tenant_id = 1 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read office ip flow definition");
    let office_ip_steps = office_ip_definition
        .get("steps")
        .and_then(Value::as_array)
        .expect("office ip flow steps array");
    assert!(
        office_ip_steps.iter().any(|s| s["key"] == json!("assign_ip")
            && s["type"] == json!("manual")),
        "office ip flow must include the assign-ip manual stage"
    );
    assert!(
        office_ip_steps.iter().any(|s| s["key"] == json!("confirm_open")
            && s["type"] == json!("manual")),
        "office ip flow must include the delivery-confirm manual stage"
    );
    // 0070：终端台账（办公网IP申报闭环）——表 + 入账步骤 + 资产中心菜单。
    let terminal_table: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables
          WHERE table_schema='public' AND table_name='infra_terminal')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect infra_terminal");
    assert!(terminal_table, "0070 must create the terminal ledger table");
    let office_ip_definition_70: Value = sqlx::query_scalar(
        "SELECT definition FROM infra_flow_definition
         WHERE name = '办公网IP申报流程' AND tenant_id = 1 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read office ip flow after 0070");
    assert!(
        office_ip_definition_70
            .get("steps")
            .and_then(Value::as_array)
            .expect("steps")
            .iter()
            .any(|s| s["config"]["action"] == json!("register_terminal")),
        "office ip flow must auto-register the terminal into the ledger"
    );
    let terminal_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id = 30386 AND parent_id = 30342 AND sort = 2
           AND component = 'asset-ops/terminal/index' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal menu");
    assert_eq!(terminal_menu, 1, "0072 起终端设备排在发现资产（0092 退役）之后");
    // 0074：网络策略排到物理资源之后。
    let network_policy_pos: i32 = sqlx::query_scalar(
        "SELECT sort FROM system_menu WHERE id = 30311 AND parent_id = 30342 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read network policy menu sort");
    assert_eq!(network_policy_pos, 5, "网络策略排在物理资源（4）之后");
    let terminal_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'super_admin'
         WHERE rm.menu_id IN (30386, 30387, 30388, 30389) AND rm.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal menu grants");
    assert_eq!(terminal_grants, 4, "terminal page + query/edit/delete buttons granted to super_admin");
    // 0071：终端变更申请流程（台账只读，退役/信息变更走申请）。
    let terminal_change_flow: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE name = '终端变更申请流程' AND tenant_id = 1 AND deleted = 0 AND status = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal change flow seed");
    assert_eq!(terminal_change_flow, 1);
    // 0078：VLAN 配置 + 部门绑定 + 地址池台账，办公网IP申报流程插入自动分配步。
    let vlan_tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables
          WHERE table_schema='public'
            AND table_name IN ('infra_vlan','infra_vlan_dept','infra_ip_allocation')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect vlan tables");
    assert_eq!(vlan_tables, 3, "0078 must create vlan / vlan_dept / ip_allocation tables");
    let office_ip_definition_78: Value = sqlx::query_scalar(
        "SELECT definition FROM infra_flow_definition
         WHERE name = '办公网IP申报流程' AND tenant_id = 1 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read office ip flow after 0078");
    assert!(
        office_ip_definition_78
            .get("steps")
            .and_then(Value::as_array)
            .expect("steps")
            .iter()
            .any(|s| s["config"]["action"] == json!("allocate_terminal_ip")),
        "office ip flow must auto-allocate an ip from the dept vlan after approval"
    );
    let vlan_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30390 AND parent_id = 30342
           AND component = 'asset-ops/vlan/index' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read vlan menu");
    // 0078 建页；0098 页面退役硬删（办公网网段管理归口终端页部门树）。
    assert_eq!(vlan_menu, 0, "0098 must hard-delete the VLAN config page seeded by 0078");
    let vlan_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'super_admin'
         WHERE rm.menu_id IN (30390, 30391, 30392, 30393, 30394) AND rm.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read vlan menu grants");
    // 0098 硬删页面行（30390）；按钮 30391-94 重挂终端菜单、授权保留。
    assert_eq!(vlan_grants, 4, "vlan query/create/update/delete buttons granted to super_admin");
    // 0079：部门/角色 Excel 导入按钮权限（与用户导入 1006 同做法）。
    let import_menus: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id IN (1270, 1271) AND type = 3 AND deleted = 0
           AND permission IN ('system:dept:import','system:role:import')",
    )
    .fetch_one(&pool)
    .await
    .expect("read system import menus");
    assert_eq!(import_menus, 2, "0079 must seed dept/role import button permissions");
    let import_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'super_admin'
         WHERE rm.menu_id IN (1270, 1271) AND rm.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read system import grants");
    assert_eq!(import_grants, 2, "import buttons granted to super_admin");
    // 0080：部门导出按钮权限（与角色导出 1012 对齐）。
    let dept_export_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id = 1272 AND type = 3 AND deleted = 0 AND permission = 'system:dept:export'",
    )
    .fetch_one(&pool)
    .await
    .expect("read dept export menu");
    assert_eq!(dept_export_menu, 1, "0080 must seed the dept export button");
    // 0081：三张资产台账加部门绑定列（页面按部门树筛选）。
    let dept_bound_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public'
           AND table_name IN ('infra_terminal','infra_cloud_resource','infra_physical_resource')
           AND column_name = 'dept_id'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect dept_id columns");
    assert_eq!(dept_bound_columns, 3, "0081 must add dept_id to the three ledgers");
    // 0082：终端变更流程 update_terminal 参数补 newDeptId（部门按 id 定位）。
    let change_flow_dept_id: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE name = '终端变更申请流程' AND tenant_id = 1 AND deleted = 0
           AND definition::text LIKE '%\"newDeptId\"%'",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal change flow");
    assert_eq!(change_flow_dept_id, 1, "0082 must add newDeptId to the change flow");
    // 0083：业务应用部门绑定列。
    let app_dept_column: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_business_application'
           AND column_name = 'dept_id'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect app dept column");
    assert_eq!(app_dept_column, 1, "0083 must add dept_id to business application");
    // 0085：每个租户都有顶级部门（管理员绑定入口）+ 平台救援按钮权限。
    let tenants_without_root: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_tenant t
         WHERE t.deleted = 0
           AND NOT EXISTS (SELECT 1 FROM system_dept d
                           WHERE d.tenant_id = t.id AND d.parent_id = 0 AND d.deleted = 0)",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect tenant root depts");
    assert_eq!(tenants_without_root, 0, "0085 must give every tenant a root dept");
    let tenant_reset_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id = 1273 AND deleted = 0 AND permission = 'system:tenant:update-password'",
    )
    .fetch_one(&pool)
    .await
    .expect("read tenant reset menu");
    assert_eq!(tenant_reset_menu, 1, "0085 must seed the tenant admin reset button");
    // 0087：终端变更通知专用模板（不再复用办公网IP申报文案）。
    let terminal_notice: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_notify_template
         WHERE code = 'terminal_change_notice' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal change notice template");
    assert_eq!(terminal_notice, 1, "0087 must seed the terminal change notice template");
    let change_flow_notice: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE name = '终端变更申请流程' AND tenant_id = 1 AND deleted = 0
           AND definition::text LIKE '%terminal_change_notice%'",
    )
    .fetch_one(&pool)
    .await
    .expect("read terminal change flow notice step");
    assert_eq!(change_flow_notice, 1, "0087 must switch the change flow notice to the terminal template");
    // 0089：资源 IP 子表 + 资产IP类型字典（NAT 公网/政务网默认双平面，字典可扩展）；
    // 0090：下线 server 类型（主表 ip_address 已表达服务器/主用 IP），剩 4 类。
    let resource_ip_table: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables
         WHERE table_schema = 'public' AND table_name = 'infra_resource_ip'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect resource ip table");
    assert_eq!(resource_ip_table, 1, "0089 must create infra_resource_ip");
    let ip_type_dict_type: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_dict_type
         WHERE type = 'infra_resource_ip_type' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read resource ip dict type");
    assert_eq!(ip_type_dict_type, 1, "0089 must seed the resource ip dict type");
    let ip_type_dict_data: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_dict_data
         WHERE dict_type = 'infra_resource_ip_type' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read resource ip dict data");
    assert_eq!(
        ip_type_dict_data, 4,
        "0089/0090 must leave 4 ip types (nat_public/nat_gov/intranet/other)"
    );
    // 0092：物理资产改名 + 发现资产菜单退役（页面/按钮软删，infra_asset 归档）。
    let physical_menu: (String, i16) = sqlx::query_as(
        "SELECT name, deleted FROM system_menu WHERE id = 30345",
    )
    .fetch_one(&pool)
    .await
    .expect("read physical resource menu");
    assert_eq!(physical_menu.0, "物理资产", "0092 must rename 物理资源 to 物理资产");
    assert_eq!(physical_menu.1, 0, "physical menu must stay enabled");
    let retired_menu: i16 = sqlx::query_scalar(
        "SELECT deleted FROM system_menu WHERE id = 30243",
    )
    .fetch_one(&pool)
    .await
    .expect("read retired discovery menu");
    assert_eq!(retired_menu, 1, "0092 must retire the 发现资产 menu");
    let retired_buttons: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE parent_id = 30243 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read retired discovery buttons");
    assert_eq!(retired_buttons, 0, "0092 must retire the infra:asset:* buttons");
    // 0094：资产网段菜单 + 按钮 + 超管授权。
    // 0094 曾建「资产网段」页；0097 页面退役（配置归口 VLAN 页），
    // 按钮重挂到 VLAN 菜单 30390（权限码 infra:asset-segment:* 保留）。
    let retired_segment_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30395",
    )
    .fetch_one(&pool)
    .await
    .expect("read retired asset segment menu");
    // 0097 软删、0098 硬删：行已不存在。
    assert_eq!(retired_segment_menu, 0, "0097/0098 must retire the 资产网段 page menu");
    // 0098：VLAN 配置页退役（办公网网段管理归口终端页部门树铅笔），
    // infra:vlan:* 按钮重挂终端设备菜单 30386（终端页弹窗鉴权用）。
    let retired_page_menus_gone: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id IN (30390, 30395)",
    )
    .fetch_one(&pool)
    .await
    .expect("read retired page menus");
    assert_eq!(
        retired_page_menus_gone, 0,
        "0098 must hard-delete the VLAN 配置 and 资产网段 page menu rows"
    );
    let segment_buttons_alive: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE parent_id = 30342 AND deleted = 0
           AND permission IN ('infra:asset-segment:query','infra:asset-segment:create','infra:asset-segment:update','infra:asset-segment:delete')",
    )
    .fetch_one(&pool)
    .await
    .expect("read asset segment buttons under asset center");
    assert_eq!(
        segment_buttons_alive, 4,
        "0098 must re-parent the 4 segment buttons to the asset center root"
    );
    let vlan_buttons: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE parent_id = 30386 AND deleted = 0
           AND permission IN ('infra:vlan:query','infra:vlan:create','infra:vlan:update','infra:vlan:delete')",
    )
    .fetch_one(&pool)
    .await
    .expect("read re-parented vlan buttons");
    assert_eq!(vlan_buttons, 4, "0098 must re-parent the 4 vlan buttons to the terminal menu");
    // 0093：两台账合规/扫描列。
    for table in ["infra_cloud_resource", "infra_physical_resource"] {
        let columns: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1
               AND column_name IN ('classified_protection_level','classified_protection_filed','cryptography_assessed','ports','last_scanned')",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|_| panic!("inspect {table} compliance columns"));
        assert_eq!(columns, 5, "0093 must add compliance + scan columns to {table}");
    }
    let segment_table: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables
         WHERE table_schema = 'public' AND table_name = 'infra_asset_segment'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect asset segment table");
    assert_eq!(segment_table, 1, "0094 must create infra_asset_segment");
    // 0095：网段数值化范围列（单 IP/CIDR/范围表达式的统一存储与匹配）。
    let range_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'infra_asset_segment'
           AND column_name IN ('start_ip','end_ip')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect asset segment range columns");
    assert_eq!(range_columns, 2, "0095 must add start_ip/end_ip range columns");
    // 0099：网段绑定部门（可空 = 未绑定/公共池）。
    let dept_column: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'infra_asset_segment'
           AND column_name = 'dept_id'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect asset segment dept column");
    assert_eq!(dept_column, 1, "0099 must add the segment dept_id column");
    // 0100：审批流 AI 风险摘要节点——仅当环境配置了启用对话模型时插入
    //（新环境未配 AI 不改变流程），云资产/网络策略两条申请流程同规则。
    let chat_models: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ai.model_configs WHERE type='chat' AND status=0",
    )
    .fetch_one(&pool)
    .await
    .expect("read chat model configs");
    let ai_node_flows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_flow_definition
         WHERE deleted = 0 AND name IN ('云资产申请流程', '网络策略申请流程')
           AND EXISTS (
             SELECT 1 FROM jsonb_array_elements(definition->'steps') s
             WHERE s->>'key' = 'ai_summary'
           )",
    )
    .fetch_one(&pool)
    .await
    .expect("read ai summary flows");
    let expected_flows = if chat_models > 0 { 2 } else { 0 };
    assert_eq!(
        ai_node_flows, expected_flows,
        "0100 must insert the AI summary node into both apply flows iff a chat model is configured"
    );
    let null_end_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_asset_segment
         WHERE deleted = 0 AND start_ip IS NOT NULL AND end_ip IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("read segment null end rows");
    assert_eq!(null_end_rows, 0, "0096 must backfill null end_ip values");
    let server_type_retired: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_dict_data
         WHERE dict_type = 'infra_resource_ip_type' AND value = 'server' AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read retired server ip type");
    assert_eq!(
        server_type_retired, 0,
        "0090 must retire the server ip type (main-table ip_address covers it)"
    );
    // 0086：存量租户 tenant_admin 角色的菜单授权追平当前套餐（只加不删）。
    let under_packaged_roles: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (
             SELECT r.id
             FROM system_role r
             JOIN system_tenant t ON t.id = r.tenant_id AND t.deleted = 0
             JOIN system_tenant_package p
               ON p.id = t.package_id AND p.deleted = 0 AND p.status = 0
             LEFT JOIN system_role_menu rm ON rm.role_id = r.id AND rm.deleted = 0
             WHERE r.code = 'tenant_admin' AND r.deleted = 0
             GROUP BY r.id, p.menu_ids
             HAVING count(DISTINCT rm.menu_id) <
                    (SELECT count(*) FROM jsonb_array_elements_text(p.menu_ids::jsonb))
         ) under_granted",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect tenant admin menu grants");
    assert_eq!(under_packaged_roles, 0, "0086 must top up tenant admin menus to the package");
    // 0064：流程定义 update/delete 按钮权限补齐。
    let flow_def_perms: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE permission IN ('infra:flow-definition:update','infra:flow-definition:delete')
           AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read flow definition permissions");
    assert_eq!(flow_def_perms, 2, "update/delete button permissions must exist");
    let unique_constraint: bool = if matches!(flavor(), DatabaseFlavor::OpenGauss | DatabaseFlavor::Kingbase) {
        // og / 金仓链把 UNIQUE NULLS NOT DISTINCT 约束改写为表达式唯一索引。
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_indexes WHERE schemaname='public' AND indexname = 'cmdb_instance_unique_value_key')"
        ).fetch_one(&pool).await.expect("CMDB unique-value index")
    } else {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid = 'cmdb_instance_unique_value'::regclass AND conname = 'cmdb_instance_unique_value_key' AND contype = 'u')"
        ).fetch_one(&pool).await.expect("CMDB unique-value constraint")
    };
    assert!(unique_constraint);
    rerun_migration_file(&pool, "0026_cmdb_tenant_isolation.sql").await;
    rerun_migration_file(&pool, "0027_asset_policy_tenants.sql").await;
    rerun_migration_file(&pool, "0028_network_policy_port_risk.sql").await;
    rerun_migration_file(&pool, "0029_asset_tenant_unique_ip.sql").await;
    let asset_unique_index: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes
         WHERE schemaname='public' AND indexname='idx_asset_tenant_ip_unique'",
    )
    .fetch_one(&pool)
    .await
    .expect("read tenant asset unique index");
    assert!(asset_unique_index.contains("tenant_id, ip"));
    rerun_migration_file(&pool, "0030_recoverable_scan_tasks.sql").await;
    let task_queue_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_task'
           AND column_name IN ('payload','idempotency_key','attempt_count','max_attempts',
             'timeout_seconds','next_attempt_at','lease_owner','lease_expires_at',
             'heartbeat_at','cancel_requested')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect durable task queue");
    assert_eq!(task_queue_columns, 10);

    for table in ["cmdb_instance", "cmdb_relation", "infra_resource_ticket"] {
        let nullable: String = sqlx::query_scalar("SELECT is_nullable FROM information_schema.columns WHERE table_schema='public' AND table_name=$1 AND column_name='tenant_id'")
            .bind(table).fetch_one(&pool).await.unwrap();
        assert_eq!(nullable, "YES", "historical ownership must not be guessed");
    }
    let definition: String = if matches!(flavor(), DatabaseFlavor::OpenGauss | DatabaseFlavor::Kingbase) {
        sqlx::query_scalar("SELECT indexdef FROM pg_indexes WHERE schemaname='public' AND indexname='cmdb_instance_unique_value_key'")
    } else {
        sqlx::query_scalar("SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conrelid='cmdb_instance_unique_value'::regclass AND conname='cmdb_instance_unique_value_key'")
    }
        .fetch_one(&pool).await.unwrap();
    assert!(definition.contains("tenant_id"), "definition: {definition}");
    assert!(definition.contains("model_id"), "definition: {definition}");
    assert!(definition.contains("value"), "definition: {definition}");

    let computed_expression_column: bool = sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM information_schema.columns
           WHERE table_schema = 'public' AND table_name = 'cmdb_attribute'
             AND column_name = 'expression' AND data_type = 'text'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect computed attribute expression column");
    assert!(computed_expression_column);
    let attribute_color_column: bool = sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM information_schema.columns
           WHERE table_schema = 'public' AND table_name = 'cmdb_attribute'
             AND column_name = 'color' AND character_maximum_length = 16
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect attribute color column");
    assert!(attribute_color_column);
    let trigger_table: bool =
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='cmdb_attribute_trigger')",
        )
            .fetch_one(&pool)
            .await
            .expect("inspect CMDB attribute trigger table");
    assert!(trigger_table);
    rerun_migration_file(&pool, "0031_cmdb_computed_attributes.sql").await;
    rerun_migration_file(&pool, "0032_cmdb_attribute_color.sql").await;
    rerun_migration_file(&pool, "0033_cmdb_attribute_triggers.sql").await;
    // 0034 is deliberately not replayed: 0041 drops machine_room.provider_id,
    // so 0034's foreign-key recreation can no longer run on the final schema.
    for table in ["infra_service_provider", "infra_machine_room"] {
        let nullable: String = sqlx::query_scalar(
            "SELECT is_nullable FROM information_schema.columns
             WHERE table_schema='public' AND table_name=$1 AND column_name='tenant_id'",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .expect("inspect provider inventory tenant column");
        assert_eq!(
            nullable, "YES",
            "historical ownership must remain unassigned"
        );
    }
    let room_provider_column: Option<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_machine_room'
           AND column_name='provider_id'",
    )
    .fetch_optional(&pool)
    .await
    .expect("inspect machine room provider column");
    assert!(
        room_provider_column.is_none(),
        "0041 must move provider attribution to the cloud zone"
    );
    rerun_migration_file(&pool, "0035_cloud_security_tenants.sql").await;
    for table in [
        "infra_cloud_zone",
        "infra_cloud_platform",
        "infra_cloud_provider_config",
        "infra_security_product",
    ] {
        let nullable: String = sqlx::query_scalar(
            "SELECT is_nullable FROM information_schema.columns
             WHERE table_schema='public' AND table_name=$1 AND column_name='tenant_id'",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .expect("inspect cloud inventory tenant column");
        assert_eq!(
            nullable, "YES",
            "historical ownership must remain unassigned"
        );
    }
    let tenant_reference_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_constraint
         WHERE conname IN ('infra_cloud_platform_zone_tenant_fk',
            'infra_cloud_config_zone_tenant_fk', 'infra_cloud_config_platform_tenant_fk',
            'infra_security_cloud_platform_tenant_fk',
            'infra_security_machine_room_tenant_fk', 'infra_security_provider_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect cloud/security tenant foreign keys");
    assert_eq!(tenant_reference_count, 6);
    rerun_migration_file(&pool, "0036_business_application_tenants.sql").await;
    let endpoint_tenant_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint
         WHERE conrelid='infra_application_endpoint'::regclass
           AND conname='infra_endpoint_application_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect endpoint/application tenant foreign key");
    assert!(endpoint_tenant_fk);
    rerun_migration_file(&pool, "0037_resource_ledger_tenants.sql").await;
    let ledger_tenant_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND column_name='tenant_id'
           AND table_name IN ('infra_cloud_asset','infra_cloud_resource','infra_physical_resource')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect resource ledger tenant columns");
    assert_eq!(ledger_tenant_columns, 3);
    let discovery_unique_index: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes WHERE schemaname='public'
         AND indexname='idx_cloud_asset_tenant_instance_config'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect tenant cloud discovery uniqueness");
    if matches!(flavor(), DatabaseFlavor::OpenGauss | DatabaseFlavor::Kingbase) {
        assert!(
            discovery_unique_index.contains("COALESCE"),
            "og expression index: {discovery_unique_index}"
        );
    } else {
        assert!(discovery_unique_index.contains("NULLS NOT DISTINCT"));
    }
    rerun_migration_file(&pool, "0038_approval_rule_tenants.sql").await;
    let approval_rule_tenant_nullable: String = sqlx::query_scalar(
        "SELECT is_nullable FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_approval_rule'
           AND column_name='tenant_id'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect approval rule tenant column");
    assert_eq!(approval_rule_tenant_nullable, "YES");
    rerun_migration_file(&pool, "0039_ticket_idempotency.sql").await;
    let ticket_idempotency_index: String = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes WHERE schemaname='public'
         AND indexname='idx_resource_ticket_tenant_idempotency'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ticket idempotency index");
    assert!(ticket_idempotency_index.contains("tenant_id, idempotency_key"));
    rerun_migration_file(&pool, "0040_network_zone_tenants.sql").await;
    let network_zone_tenant_nullable: String = sqlx::query_scalar(
        "SELECT is_nullable FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_network_zone'
           AND column_name='tenant_id'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect network zone tenant column");
    assert_eq!(network_zone_tenant_nullable, "YES");
    let network_zone_tenant_references: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_constraint WHERE conname IN
         ('infra_network_zone_cloud_platform_tenant_fk',
          'infra_network_zone_machine_room_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect network zone tenant references");
    assert_eq!(network_zone_tenant_references, 2);
    rerun_migration_file(&pool, "0041_cloud_zone_provider_room_zone.sql").await;
    let zone_provider_tenant_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint
         WHERE conrelid='infra_cloud_zone'::regclass
           AND conname='infra_cloud_zone_provider_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect cloud zone provider foreign key");
    assert!(zone_provider_tenant_fk);
    let room_zone_tenant_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint
         WHERE conrelid='infra_machine_room'::regclass
           AND conname='infra_machine_room_cloud_zone_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect machine room zone foreign key");
    assert!(room_zone_tenant_fk);
    rerun_migration_file(&pool, "0042_physical_resource_rack_platform.sql").await;
    let physical_resource_platform_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint
         WHERE conrelid='infra_physical_resource'::regclass
           AND conname='infra_physical_resource_platform_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect physical resource platform foreign key");
    assert!(physical_resource_platform_fk);
    let physical_resource_rack_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_physical_resource'
           AND column_name IN ('cloud_platform_id','cabinet_no','rack_start_u','rack_end_u')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect physical resource rack columns");
    assert_eq!(physical_resource_rack_columns, 4);
    rerun_migration_file(&pool, "0043_physical_resource_supplier.sql").await;
    let physical_resource_supplier: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_physical_resource'
           AND column_name='supplier_name')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect physical resource supplier column");
    assert!(physical_resource_supplier);
    rerun_migration_file(&pool, "0044_cloud_resource_platform.sql").await;
    let cloud_resource_platform_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint
         WHERE conrelid='infra_cloud_resource'::regclass
           AND conname='infra_cloud_resource_platform_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect cloud resource platform foreign key");
    assert!(cloud_resource_platform_fk);
    rerun_migration_file(&pool, "0045_drop_cloud_category_required.sql").await;
    for table in ["infra_cloud_resource", "infra_physical_resource"] {
        let category_nullable: String = sqlx::query_scalar(
            "SELECT is_nullable FROM information_schema.columns
             WHERE table_schema='public' AND table_name=$1
               AND column_name='cloud_category'",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .expect("inspect cloud category column");
        assert_eq!(
            category_nullable, "YES",
            "cloud_category must no longer be required"
        );
    }
    rerun_migration_file(&pool, "0046_user_bindings.sql").await;
    let user_binding_columns: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM information_schema.columns
                 WHERE table_schema='public' AND table_name='infra_cloud_resource'
                   AND column_name='customer_user_id')
             + (SELECT count(*) FROM information_schema.columns
                 WHERE table_schema='public' AND table_name='infra_physical_resource'
                   AND column_name='customer_user_id')
             + (SELECT count(*) FROM information_schema.columns
                 WHERE table_schema='public' AND table_name='infra_resource_ticket'
                   AND column_name='applicant_user_id')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect user binding columns");
    assert_eq!(user_binding_columns, 3);
    rerun_migration_file(&pool, "0047_ticket_project_customer.sql").await;
    let ticket_structured_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_resource_ticket'
           AND column_name IN ('project_name','customer_user_id')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ticket structured columns");
    assert_eq!(ticket_structured_columns, 2);
    rerun_migration_file(&pool, "0048_ticket_attachments.sql").await;
    let ticket_attachment_table: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='infra_resource_ticket_attachment')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ticket attachment table");
    assert!(ticket_attachment_table);
    rerun_migration_file(&pool, "0049_ticket_expiry.sql").await;
    let expiry_reminder_template: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_notify_template
         WHERE code='ticket_expire_reminder' AND deleted=0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect expiry reminder template");
    assert!(expiry_reminder_template >= 1);
    rerun_migration_file(&pool, "0050_menu_supply_ledger_split.sql").await;
    let supply_chain_parented: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id IN (30246, 30247, 30248) AND parent_id = 30340 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect supply chain parents");
    assert_eq!(supply_chain_parented, 3);
    let ledger_parented: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id IN (30252, 30345) AND parent_id = 30342 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ledger parents");
    assert_eq!(ledger_parented, 2);
    let retired_cloud_center: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30341 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect retired cloud center");
    assert_eq!(retired_cloud_center, 0);
    rerun_migration_file(&pool, "0051_business_application_to_asset_center.sql").await;
    let biz_app_parented: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE id = 30251 AND parent_id = 30342 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect business application parent");
    assert_eq!(biz_app_parented, 1);
    let retired_biz_center: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30343 AND deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect retired business center");
    assert_eq!(retired_biz_center, 0);
    rerun_migration_file(&pool, "0052_application_ownership.sql").await;
    let ownership_fks: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_constraint WHERE conname IN (
            'infra_cloud_resource_application_tenant_fk',
            'infra_physical_resource_application_tenant_fk',
            'infra_ticket_application_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect application ownership foreign keys");
    assert_eq!(ownership_fks, 3);
    let unclaimed_by_name: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_cloud_resource r
         WHERE r.deleted = 0 AND r.application_id IS NULL
           AND EXISTS (SELECT 1 FROM infra_business_application a
                       WHERE a.tenant_id = r.tenant_id AND a.deleted = 0
                         AND a.name = r.application_name)",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect claim backfill");
    assert_eq!(unclaimed_by_name, 0, "按名称可认领的存量必须全部绑定");
    rerun_migration_file(&pool, "0053_application_lifecycle.sql").await;
    let app_status_column: String = sqlx::query_scalar(
        "SELECT data_type FROM information_schema.columns
         WHERE table_schema='public' AND table_name='infra_business_application'
           AND column_name='status'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect application status column");
    assert_eq!(app_status_column, "smallint");
    let policy_application_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint
         WHERE conrelid='infra_network_policy'::regclass
           AND conname='infra_network_policy_application_tenant_fk')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect policy application foreign key");
    assert!(policy_application_fk);
    rerun_migration_file(&pool, "0054_network_ticket_menu.sql").await;
    let network_ticket_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE id = 30360 AND parent_id = 30344 AND deleted = 0 AND component = 'asset-ops/network-ticket/index'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect network ticket menu");
    assert_eq!(network_ticket_menu, 1);
    rerun_migration_file(&pool, "0055_network_ticket_menu_order.sql").await;
    let order_check: String = sqlx::query_scalar(
        "SELECT string_agg(name, ',' ORDER BY sort) FROM system_menu WHERE parent_id=30344 AND deleted=0",
    )
    .fetch_one(&pool)
    .await
    .expect("read ops-center menu order");
    assert_eq!(
        order_check,
        "终端设备工单,资源工单,网络策略工单,审批规则,自动化配置,流程定义,流程实例",
        "0069 起运营流程最前是自服务工单页（0101 更名终端设备工单）"
    );
    rerun_migration_file(&pool, "0056_automation_config.sql").await;
    let automation_types: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_automation_config WHERE deleted=0 AND tenant_id=1",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect automation config");
    assert_eq!(automation_types, 2);
    let automation_audit_table: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='infra_automation_audit')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect audit table");
    assert!(automation_audit_table);
    rerun_migration_file(&pool, "0057_automation_config_menu.sql").await;
    rerun_migration_file(&pool, "0058_firewall_credential.sql").await;
    let credential_table: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='infra_automation_credential')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect credential table");
    assert!(credential_table);

    // 0024 renames the API documentation page from swagger to api-docs.
    let swagger_paths: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND (path = 'swagger' OR component = 'infra/swagger/index')",
    )
    .fetch_one(&pool)
    .await
    .expect("read legacy swagger menu paths");
    assert_eq!(swagger_paths, 0, "swagger path must be renamed to api-docs");
    let api_docs_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND path = 'api-docs' AND component = 'infra/api-docs/index'",
    )
    .fetch_one(&pool)
    .await
    .expect("read api-docs menu");
    assert_eq!(api_docs_menu, 1);

    // 0023 retires the upstream codegen demo showcase; nothing under
    // 代码生成案例 may stay visible or authorized.
    let demo_menus: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0
           AND (component LIKE 'infra/demo%'
                OR component LIKE 'infra/testDemo%'
                OR (parent_id = 2 AND name = '代码生成案例' AND path = 'demo'))",
    )
    .fetch_one(&pool)
    .await
    .expect("read demo showcase menus");
    assert_eq!(demo_menus, 0, "demo showcase menus must be retired");

    // 0022 asset inspection: approved TCP baselines, per-target results and a
    // dedicated page that reuses scan/risk/asset permissions.
    for inspection_table in ["infra_inspection_baseline", "infra_inspection_result"] {
        let exists: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='{inspection_table}')"
        )))
        .fetch_one(&pool)
        .await
        .expect("inspect inspection table");
        assert!(exists, "expected table {inspection_table}");
    }
    let inspection_page: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND component = 'asset-ops/inspection/index' AND type = 2",
    )
    .fetch_one(&pool)
    .await
    .expect("read inspection page");
    assert_eq!(inspection_page, 1);
    let inspection_page_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu grant_page
         JOIN system_menu page ON page.id = grant_page.menu_id
              AND page.component = 'asset-ops/inspection/index' AND page.deleted = 0
         WHERE grant_page.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read inspection page grants");
    let scan_page_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu grant_page
         JOIN system_menu page ON page.id = grant_page.menu_id
              AND page.component = 'asset-ops/task/index' AND page.deleted = 0
         WHERE grant_page.deleted = 0",
    )
    .fetch_one(&pool)
    .await
    .expect("read scan task page grants");
    assert!(
        inspection_page_grants >= scan_page_grants,
        "every role that can run scans must also see the inspection page"
    );

    // 0016 removes unsupported BPM and scopes network zones by tenant;
    // 0017 removes user-visible upstream branding from baseline data;
    // 0018 moves internals to 国密 (SM3 identity UUIDs, SM3 password hash,
    // SM4-seeded secrets) and clears the last naming residue.
    let bpm_menus: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND (path = '/bpm' OR permission LIKE 'bpm:%')",
    )
    .fetch_one(&pool)
    .await
    .expect("read BPM menus");
    assert_eq!(bpm_menus, 0, "BPM must not remain visible or authorized");
    // 0021 splits the mixed ledger table into typed cloud/physical tables.
    for split_table in ["infra_cloud_resource", "infra_physical_resource"] {
        let exists: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='{split_table}')"
        )))
        .fetch_one(&pool)
        .await
        .expect("inspect split resource table");
        assert!(exists, "expected table {split_table}");
    }
    let old_ledger_exists: bool =
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='infra_business_resource')",
        )
            .fetch_one(&pool)
            .await
            .expect("inspect retired ledger table");
    assert!(
        !old_ledger_exists,
        "infra_business_resource must be retired after the 0021 split"
    );

    // 0020 splits 业务资源 into 云资源（0088 改名云资产）+ 物理资源 pages.
    let split_resource_menus: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND parent_id = 30342
           AND path IN ('cloud-resource', 'physical-resource')
           AND component IN (
               'asset-ops/business-resource/cloud/index',
               'asset-ops/business-resource/physical/index')",
    )
    .fetch_one(&pool)
    .await
    .expect("read split business-resource menus");
    assert_eq!(
        split_resource_menus, 2,
        "0050 起云资产/物理资源台账归资产中心（30342）"
    );

    let demo_analytics_menu: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND path = '/analytics'",
    )
    .fetch_one(&pool)
    .await
    .expect("read demo analytics menu");
    assert_eq!(
        demo_analytics_menu, 0,
        "the Vben playground demo analytics page must not stay visible"
    );

    let net_zone_page: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND component = 'cmdb/net-zone/index'",
    )
    .fetch_one(&pool)
    .await
    .expect("read standalone network-zone page");
    assert_eq!(
        net_zone_page, 0,
        "network zones live inside tenant management"
    );
    let tenant_scoped_net_zones: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM information_schema.columns
           WHERE table_schema = 'public'
             AND table_name = 'cmdb_net_zone'
             AND column_name = 'tenant_id'
             AND is_nullable = 'NO'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect tenant-scoped network zones");
    assert!(tenant_scoped_net_zones);

    // 0015 splits 资产运营 into five top-level modules; components and
    // grants are unchanged, only the menu tree moves.
    let old_root: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND parent_id = 0 AND path = '/asset-ops'",
    )
    .fetch_one(&pool)
    .await
    .expect("read old asset-ops root");
    assert_eq!(old_root, 0, "the old 资产运营 root must be retired");
    let new_roots: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND parent_id = 0
           AND path IN ('/asset-center','/infra-center','/ops-center')",
    )
    .fetch_one(&pool)
    .await
    .expect("read new module roots");
    assert_eq!(new_roots, 3);
    let orphaned_pages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu page
         WHERE page.deleted = 0 AND page.type = 2
           AND page.component LIKE 'asset-ops/%'
           AND NOT EXISTS (
               SELECT 1 FROM system_menu parent
               WHERE parent.id = page.parent_id AND parent.deleted = 0 AND parent.type = 1
           )",
    )
    .fetch_one(&pool)
    .await
    .expect("check reparented pages");
    assert_eq!(
        orphaned_pages, 0,
        "every moved page must have a live parent"
    );

    // 0014 repaired the truncated cmdb:* codes seeded by 0009.
    let truncated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND type = 3
           AND permission IN ('cmdb:query','cmdb:create','cmdb:update','cmdb:delete')",
    )
    .fetch_one(&pool)
    .await
    .expect("read truncated cmdb codes");
    assert_eq!(
        truncated, 0,
        "truncated cmdb permission codes must be renamed"
    );
    let model_query: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE deleted = 0 AND permission = 'cmdb:model:query'",
    )
    .fetch_one(&pool)
    .await
    .expect("read cmdb:model:query");
    assert_eq!(model_query, 1);

    // 0013 CMDB default roles + organization net-zone tree.
    for role_code in ["cmdb_admin", "cmdb_user"] {
        let exists: i64 =
            sqlx::query_scalar("SELECT count(*) FROM system_role WHERE code = $1 AND deleted = 0")
                .bind(role_code)
                .fetch_one(&pool)
                .await
                .unwrap_or_else(|_| panic!("read role {role_code}"));
        assert_eq!(exists, 1, "role {role_code} must exist");
    }
    let cmdb_admin_grants: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_role_menu rm
         JOIN system_role r ON r.id = rm.role_id AND r.code = 'cmdb_admin' AND r.deleted = 0
         JOIN system_menu m ON m.id = rm.menu_id AND m.deleted = 0
         WHERE m.permission LIKE 'cmdb:%'",
    )
    .fetch_one(&pool)
    .await
    .expect("read cmdb_admin grants");
    let cmdb_total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE deleted = 0 AND permission LIKE 'cmdb:%' AND type = 3",
    )
    .fetch_one(&pool)
    .await
    .expect("count cmdb permissions");
    assert_eq!(
        cmdb_admin_grants, cmdb_total,
        "cmdb_admin must hold every cmdb permission"
    );
    let net_zone_table: bool =
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='cmdb_net_zone')",
        )
            .fetch_one(&pool)
            .await
            .expect("inspect net zone table");
    assert!(net_zone_table);

    // 0012 approval-rule management page.
    let approval_rule_pages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND component = 'asset-ops/approval-rule/index' AND type = 2",
    )
    .fetch_one(&pool)
    .await
    .expect("read approval rule page");
    assert_eq!(approval_rule_pages, 1);
    let approval_rule_perms: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND permission LIKE 'infra:approval-rule:%' AND type = 3",
    )
    .fetch_one(&pool)
    .await
    .expect("read approval rule permissions");
    assert_eq!(approval_rule_perms, 4);

    // 0011 ops agent: five Rust-executed tools and the preset 运维助理 role.
    let ops_tools: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ai.tools WHERE name IN
            ('cmdb_model_list','cmdb_instance_query','asset_query','ticket_query','ticket_create')",
    )
    .fetch_one(&pool)
    .await
    .expect("read ops agent tools");
    assert_eq!(ops_tools, 5);
    let chat_models: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ai.model_configs WHERE type='chat'")
            .fetch_one(&pool)
            .await
            .expect("read chat models");
    let agent_role: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ai.chat_roles
         WHERE name='运维助理' AND public_status = true AND array_length(tool_ids, 1) = 5",
    )
    .fetch_one(&pool)
    .await
    .expect("read ops agent role");
    assert_eq!(
        agent_role,
        if chat_models > 0 { 1 } else { 0 },
        "agent role is preset iff a chat model row exists"
    );

    // 0010 OpenTofu provision tracking + auto-approval rules.
    let apply_status_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM information_schema.columns
           WHERE table_schema='public'
             AND table_name='infra_resource_ticket'
             AND column_name='apply_status'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ticket apply tracking");
    assert!(apply_status_exists);
    let approval_rules_table: bool =
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='infra_approval_rule')",
        )
            .fetch_one(&pool)
            .await
            .expect("inspect approval rule table");
    assert!(approval_rules_table);

    // 0009 CMDB core: dynamic models, attributes, JSONB instances, relations.
    for cmdb_table in [
        "public.cmdb_model",
        "public.cmdb_attribute",
        "public.cmdb_instance",
        "public.cmdb_relation",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE (n.nspname || '.' || c.relname) = CASE WHEN $1 LIKE '%.%' THEN $1 ELSE 'public.' || $1 END)",
        )
            .bind(cmdb_table)
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|_| panic!("inspect {cmdb_table}"));
        assert!(exists, "expected table {cmdb_table}");
    }
    let cmdb_permissions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu WHERE deleted = 0 AND permission LIKE 'cmdb:%' AND type = 3",
    )
    .fetch_one(&pool)
    .await
    .expect("read cmdb permission menus");
    assert_eq!(
        cmdb_permissions, 15,
        "cmdb permissions = 0009 set + net-zone (0013)"
    );

    // 0008 drops the whole Toonflow media business.
    for removed_schema in ["toonflow", "toon", "media"] {
        let schema_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)",
        )
            .bind(removed_schema)
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|_| panic!("inspect removed schema {removed_schema}"));
        assert!(!schema_exists, "schema {removed_schema} must be dropped");
    }
    let toon_menus: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND (permission LIKE 'toon:%' OR path = '/toonflow')",
    )
    .fetch_one(&pool)
    .await
    .expect("read toonflow menus");
    assert_eq!(toon_menus, 0, "0008 must remove the 短剧工厂 menu subtree");

    let network_policy_exists: bool =
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname='public' AND c.relname='infra_network_policy')",
        )
            .fetch_one(&pool)
            .await
            .expect("inspect network policy table");
    assert!(
        network_policy_exists,
        "0007 must create infra_network_policy"
    );

    let asset_inventory_column_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM information_schema.columns
           WHERE table_schema='public'
             AND table_name='infra_asset'
             AND column_name='classified_protection_level'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect asset inventory columns");
    assert!(
        asset_inventory_column_exists,
        "0007 must extend infra_asset with inventory columns"
    );

    let network_policy_permissions: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM system_menu
         WHERE deleted = 0
           AND permission LIKE 'infra:network-policy:%'
           AND type = 3",
    )
    .fetch_one(&pool)
    .await
    .expect("read network policy permission menus");
    assert_eq!(
        network_policy_permissions, 4,
        "0007 must seed query/create/update/delete permissions for network policies"
    );

    let ticket_type_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM information_schema.columns
           WHERE table_schema='public'
             AND table_name='infra_resource_ticket'
             AND column_name='ticket_type'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect Kairos ticket workflow fields");
    assert!(ticket_type_exists);

    for table in [
        "ai.model_configs",
        "ai.chat_roles",
        "ai.knowledge_segments",
        "ai.images",
        "ai.music",
        "system_users",
        "system_role",
        "system_menu",
        "system_oauth2_access_token",
        "infra_config",
        "infra_job",
        "infra_job_log",
        "infra_api_access_log",
        "infra_api_error_log",
        "infra_codegen_table",
        "infra_codegen_column",
        "yudao_demo01_contact",
        "yudao_demo02_category",
        "yudao_demo03_student",
        "yudao_demo03_course",
        "yudao_demo03_grade",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE (n.nspname || '.' || c.relname) = CASE WHEN $1 LIKE '%.%' THEN $1 ELSE 'public.' || $1 END)",
        )
            .bind(table)
            .fetch_one(&pool)
            .await
            .expect("inspect expected table");
        assert!(exists, "expected table {table}");
    }
    for removed in ["toonflow.vendor_configs", "toonflow.model_prompts"] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE (n.nspname || '.' || c.relname) = CASE WHEN $1 LIKE '%.%' THEN $1 ELSE 'public.' || $1 END)",
        )
            .bind(removed)
            .fetch_one(&pool)
            .await
            .expect("inspect removed table");
        assert!(!exists, "legacy table {removed} must be removed");
    }
    let menu = sqlx::query("SELECT component,deleted FROM system_menu WHERE id=30006")
        .fetch_one(&pool)
        .await
        .expect("AI model menu exists");
    assert_eq!(menu.get::<String, _>("component"), "ai/model/model/index");
    assert_eq!(menu.get::<i16, _>("deleted"), 1);

    let duplicate_route_names: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM (
             SELECT CASE
                    WHEN coalesce(component_name, '') <> '' THEN component_name
                    ELSE name
                    END AS route_name
             FROM system_menu
             WHERE deleted = 0 AND status = 0 AND type <> 3
             GROUP BY route_name
             HAVING count(*) > 1
         ) duplicate_routes",
    )
    .fetch_one(&pool)
    .await
    .expect("read duplicate route names");
    assert_eq!(
        duplicate_route_names, 0,
        "active route menus must not generate duplicate frontend route names"
    );

    let asset_ops_pages: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND component LIKE 'asset-ops/%' AND type = 2",
    )
    .fetch_one(&pool)
    .await
    .expect("read Kairos asset operations pages");
    // 16 pages after 0021 + 资产核查 (0022) + 网络策略工单 (0054) + 流程引擎两页 (0062)
    // + 办公网IP申报独立页 (0069) + 终端设备台账页 (0070) + VLAN 配置页 (0078，0098
    // 页面退役归口终端页) + 资产网段页 (0094，0097 页面退役归口 VLAN 页).
    assert_eq!(asset_ops_pages, 22);

    let asset_ops_permissions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND permission LIKE 'infra:%' AND parent_id IN (
             SELECT id FROM system_menu
             WHERE deleted = 0 AND component LIKE 'asset-ops/%' AND type = 2
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("read Kairos asset operations permissions");
    // 0021 adds the four infra:physical-resource:* buttons; 0062 adds the
    // five infra:flow-* buttons; 0064 adds two more flow-definition buttons;
    // 0073 adds the terminal edit/delete buttons; 0078 adds four infra:vlan:* buttons
    // (0098 retires the vlan page menu — its buttons re-parent to 30386).
    // The four infra:asset-segment:* buttons (0094) now live under the asset
    // center root 30342 (0098), outside this page-parented count.
    assert_eq!(asset_ops_permissions, 76);

    let missing_super_admin_asset_links: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM system_role role
         CROSS JOIN system_menu menu
         WHERE role.deleted = 0 AND role.status = 0 AND role.code = 'super_admin'
           AND menu.deleted = 0
           AND (
             menu.path = '/asset-ops'
             OR menu.component LIKE 'asset-ops/%'
             OR menu.parent_id IN (
               SELECT id FROM system_menu
               WHERE deleted = 0 AND component LIKE 'asset-ops/%'
             )
           )
           AND NOT EXISTS (
             SELECT 1 FROM system_role_menu link
             WHERE link.deleted = 0
               AND link.role_id = role.id
               AND link.menu_id = menu.id
           )",
    )
    .fetch_one(&pool)
    .await
    .expect("verify super administrator asset menu grants");
    assert_eq!(missing_super_admin_asset_links, 0);

    let active_menu_links: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_menu
         WHERE deleted = 0 AND visible = false AND active_menu_id IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("read hidden-page business menu links");
    assert!(active_menu_links >= 8);

    let administrators: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM system_users u
         JOIN system_user_role ur ON ur.user_id = u.id AND ur.deleted = 0
         JOIN system_role r ON r.id = ur.role_id AND r.deleted = 0
         WHERE u.deleted = 0 AND u.status = 0 AND r.status = 0
           AND r.code = 'super_admin'",
    )
    .fetch_one(&pool)
    .await
    .expect("read seeded administrators");
    assert!(administrators > 0);

    let baseline_tenants: i64 =
        sqlx::query_scalar("SELECT count(*) FROM system_tenant WHERE deleted = 0")
            .fetch_one(&pool)
            .await
            .expect("read baseline tenants");
    assert_eq!(
        baseline_tenants, 3,
        "fresh migration bootstrap must restore the current baseline tenants, not synthesize a default company"
    );

    let current_baseline_tenant_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM system_tenant
            WHERE id = 1 AND name = 'RustSet' AND deleted = 0
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect current baseline tenant");
    assert!(
        current_baseline_tenant_exists,
        "fresh migration bootstrap must expose the RustSet baseline tenant"
    );

    let visible_upstream_branding: i64 = sqlx::query_scalar(
        "SELECT
            (SELECT count(*) FROM system_tenant
             WHERE deleted = 0 AND (name ILIKE '%芋道%' OR contact_name ILIKE '%芋道%'))
          + (SELECT count(*) FROM system_notice
             WHERE deleted = 0 AND (title ILIKE '%芋道%' OR content ILIKE '%yudao.iocoder.cn%'))
          + (SELECT count(*) FROM system_oauth2_client
             WHERE deleted = 0 AND (name ILIKE '%芋道%' OR logo ILIKE '%yudao.iocoder.cn%'))",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect user-visible baseline branding");
    assert_eq!(visible_upstream_branding, 0);

    let legacy_schema_exists: bool =
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'system')",
        )
            .fetch_one(&pool)
            .await
            .expect("inspect legacy schema");
    assert!(!legacy_schema_exists);

    for runtime_table in [
        "system_oauth2_access_token",
        "system_oauth2_refresh_token",
        "system_login_log",
        "system_operate_log",
        "system_notify_message",
    ] {
        let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {runtime_table}")))
            .fetch_one(&pool)
            .await
            .expect("read runtime table");
        assert_eq!(rows, 0, "{runtime_table} must start empty");
    }

    let codex_test_users: i64 =
        sqlx::query_scalar("SELECT count(*) FROM system_users WHERE username='codex_excel_user'")
            .fetch_one(&pool)
            .await
            .expect("read test users");
    assert_eq!(
        codex_test_users, 0,
        "transient test users must not be seeded"
    );

    let users_with_login_traces: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_users WHERE login_ip <> '' OR login_date IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("read user login traces");
    assert_eq!(
        users_with_login_traces, 0,
        "seed users must not carry login traces"
    );

    let users_with_remote_yudao_avatar: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_users
         WHERE avatar LIKE 'http://test.yudao.iocoder.cn/%'
            OR avatar LIKE 'https://test.yudao.iocoder.cn/%'",
    )
    .fetch_one(&pool)
    .await
    .expect("read user avatars");
    assert_eq!(
        users_with_remote_yudao_avatar, 0,
        "seed users must not depend on remote Yudao avatar assets"
    );

    let plain_mail_passwords: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_mail_account
         WHERE password IS NOT NULL AND password <> '' AND password NOT LIKE 'enc:sm4:v2:%'",
    )
    .fetch_one(&pool)
    .await
    .expect("read mail secrets");
    assert_eq!(
        plain_mail_passwords, 0,
        "mail account passwords must be SM4-sealed (国密), not the retired XOR format"
    );

    let plain_sms_secrets: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM system_sms_channel
         WHERE api_key NOT LIKE 'enc:sm4:v2:%'
            OR (api_secret IS NOT NULL AND api_secret <> '' AND api_secret NOT LIKE 'enc:sm4:v2:%')",
    )
    .fetch_one(&pool)
    .await
    .expect("read sms secrets");
    assert_eq!(
        plain_sms_secrets, 0,
        "sms channel secrets must be SM4-sealed (国密), not the retired XOR format"
    );

    let users_without_identity_uuid: i64 =
        sqlx::query_scalar("SELECT count(*) FROM system_users WHERE identity_uuid IS NULL")
            .fetch_one(&pool)
            .await
            .expect("read user identity uuids");
    assert_eq!(
        users_without_identity_uuid, 0,
        "every user must carry an SM3-derived identity_uuid"
    );

    let legacy_identity_duplicates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (
            SELECT identity_uuid FROM system_users
            WHERE identity_uuid IS NOT NULL
            GROUP BY identity_uuid HAVING count(*) > 1
         ) duplicates",
    )
    .fetch_one(&pool)
    .await
    .expect("read duplicate identity uuids");
    assert_eq!(legacy_identity_duplicates, 0);

    let admin_uses_gm_password: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM system_users
            WHERE id = 1 AND username = 'admin' AND password LIKE '$sm3$%'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("read admin password format");
    assert!(
        admin_uses_gm_password,
        "the seeded admin must verify via PBKDF2-HMAC-SM3 after 0018"
    );

    let user_level_branding_residue: i64 = sqlx::query_scalar(
        "SELECT
            (SELECT count(*) FROM system_users
             WHERE deleted = 0
               AND (username = 'yudao' OR nickname IN ('芋艿', '芋道', '芋道1', '源码')
                    OR email IN ('yudao@iocoder.cn', 'yuanma@iocoder.cn')))
          + (SELECT count(*) FROM system_dept
             WHERE deleted = 0 AND email = 'ry@qq.com')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect user-level naming residue");
    assert_eq!(user_level_branding_residue, 0);
}

/// 四方言迁移目录一致性（§4.1.8、AGENTS.md「四目录同交」）。
///
/// `sql/postgresql` 是唯一手写源头；`sql/{kingbase,opengauss,dm}` 由翻译
/// 工具产出 + 人工评审。目录尚未产出（仅有 README）时允许为空；一旦出现
/// `.sql` 文件，编号集合必须与 `sql/postgresql` 完全一致——多迁移、少
/// 迁移或改号都在此测试阻断。
#[test]
fn flavor_migration_directories_stay_in_sync_with_postgresql() {
    let sql_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sql");
    let source = migration_versions(&sql_root.join("postgresql"));
    assert!(
        !source.is_empty(),
        "sql/postgresql must contain the hand-written migration chain"
    );

    for flavor in ["kingbase", "opengauss", "dm"] {
        let directory = sql_root.join(flavor);
        let versions = migration_versions(&directory);
        if versions.is_empty() {
            continue; // 翻译链尚未产出；README 记录翻译规则与验证流程
        }
        assert_eq!(
            versions, source,
            "sql/{flavor} migration set is out of sync with sql/postgresql"
        );
    }
}

fn migration_versions(directory: &std::path::Path) -> Vec<i64> {
    let mut versions: Vec<i64> = std::fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.ends_with(".sql") {
                return None;
            }
            name.split('_').next()?.parse().ok()
        })
        .collect();
    versions.sort_unstable();
    versions
}
