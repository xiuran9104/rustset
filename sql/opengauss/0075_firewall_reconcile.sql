-- 防火墙策略对账（automation reconcile）：
--   1. 审计记录策略名锚点（audit.policy_name）——推送/撤除/对账统一按策略名
--      追踪，解决"已撤除工单在期望集中误报"与"缺失检测无历史依据"
--   2. 对账开关与周期（config.reconcile_*）
--   3. 对账孤儿告警的通知模板种子
-- 全部幂等（IF NOT EXISTS / WHERE NOT EXISTS），可重复执行。

DO $$ BEGIN ALTER TABLE public.infra_automation_audit ADD COLUMN policy_name character varying(192); EXCEPTION WHEN duplicate_column THEN NULL; END $$;

COMMENT ON COLUMN public.infra_automation_audit.policy_name IS
    'firewall policy name anchor: AUTO-T{ticket}-{source}-{port} for push/revoke/reconcile tracing';

DO $$ BEGIN ALTER TABLE public.infra_automation_config ADD COLUMN reconcile_enabled smallint DEFAULT 0 NOT NULL; EXCEPTION WHEN duplicate_column THEN NULL; END $$;

DO $$ BEGIN ALTER TABLE public.infra_automation_config ADD COLUMN reconcile_interval_minutes integer DEFAULT 30 NOT NULL; EXCEPTION WHEN duplicate_column THEN NULL; END $$;

COMMENT ON COLUMN public.infra_automation_config.reconcile_enabled IS
    '0 = reconciliation disabled (default), 1 = periodic device-vs-ledger policy comparison';

COMMENT ON COLUMN public.infra_automation_config.reconcile_interval_minutes IS
    'minimum minutes between reconciliation runs (audit action=reconcile timestamps throttle the loop)';

INSERT INTO public.system_notify_template
    (id, name, code, nickname, content, type, params, status, remark, creator, updater)
SELECT nextval('public.system_notify_template_seq'), '防火墙策略对账告警', 'firewall_reconcile_alert', '自动化对账',
       '防火墙「{endpoint}」策略对账发现 {orphanCount} 条孤儿策略（设备侧存在、台账无对应有效工单）：{orphanList}。请核实是否为人工配置，确认多余后请通过回收工单或设备控制台撤除。',
       2, '["endpoint","orphanCount","orphanList"]', 0, '防火墙策略对账孤儿告警', 'system', 'system'
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_notify_template
    WHERE code = 'firewall_reconcile_alert' AND deleted = 0
);
