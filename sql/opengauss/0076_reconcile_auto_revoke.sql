-- 对账自动撤除开关（二期）：对账发现的孤儿策略（AUTO-T 托管前缀、
-- 对应工单已终结/已撤除）在开关开启时自动调用 remove_policy 撤除。
-- 默认关闭：策略组内无前缀策略可能是管理员手工配置，永远不自动动。
-- 幂等，可重复执行。

DO $$ BEGIN ALTER TABLE public.infra_automation_config ADD COLUMN auto_revoke_orphans smallint DEFAULT 0 NOT NULL; EXCEPTION WHEN duplicate_column THEN NULL; END $$;

COMMENT ON COLUMN public.infra_automation_config.auto_revoke_orphans IS
    '0 = reconcile only alerts (default), 1 = auto-revoke managed-prefix orphans whose ticket is terminal/revoked';
