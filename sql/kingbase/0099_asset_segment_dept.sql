-- 资产网段绑定部门（0099）：infra_asset_segment 加 dept_id（system_dept.id，
-- 可空 = 未绑定/公共池）。扫描命中带部门的网段时，自动建的台账行直接
-- 继承该部门（不再人工认领）；同一段同部门重复录入静默跳过，同段绑定
-- 到其他部门视为归属冲突拒绝。幂等可重放。

ALTER TABLE public.infra_asset_segment
    ADD COLUMN IF NOT EXISTS dept_id bigint;
