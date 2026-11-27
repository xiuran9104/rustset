-- 角色挂载部门树：system_role 加 dept_id（0 = 全局/未挂载，维持存量行为）。
-- 挂载后两条分配规则（Rust 侧 role_binding 校验）：
--   1) 角色只能分配给「挂载节点子树内」的用户；
--   2) 非公司级管理员（super_admin / 任一角色 data_scope=1）只能发放
--      「挂载节点落在自己部门子树内」的角色——发放权不逆向流。
-- 数据权限（data_scope 1-5）语义不变，仍相对用户自己的部门解析。
-- 仅 ADD COLUMN，纯可移植 SQL，无需方言翻译规则（og：ADD COLUMN IF NOT
-- EXISTS 改 DO 块幂等，同 0081/0083）。

DO $$ BEGIN ALTER TABLE public.system_role ADD COLUMN dept_id bigint NOT NULL DEFAULT 0; EXCEPTION WHEN duplicate_column THEN NULL; END $$;

CREATE INDEX IF NOT EXISTS idx_system_role_dept
    ON public.system_role(tenant_id, dept_id) WHERE deleted = 0;
