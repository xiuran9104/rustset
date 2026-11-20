-- 网络策略台账：删除源/目的「所属单位/所属项目」四个字段（2×2 组合）。
-- 理由：该维度仅存在于资产采集表导入的历史存量数据，网络策略申请流程
-- （0067 工单链路）从不收集——工单交付落台账时恒写空串，台账页手工表单
-- 却设为必填，三处行为不一致且新数据恒空，按用户决策彻底移除同步。
-- 幂等，可重复执行；历史存量值随列删除（审计意义由 CSV 原始表保留）。

ALTER TABLE public.infra_network_policy
    DROP COLUMN IF EXISTS source_organization;
ALTER TABLE public.infra_network_policy
    DROP COLUMN IF EXISTS source_project;
ALTER TABLE public.infra_network_policy
    DROP COLUMN IF EXISTS destination_organization;
ALTER TABLE public.infra_network_policy
    DROP COLUMN IF EXISTS destination_project;
