-- 资产台账部门绑定：终端 / 云资源 / 物理资源三表加 dept_id，
-- 供资产中心页面按部门树（含子树）筛选。
-- 写入路径（Rust）：终端 register_terminal 取流程 payload.deptId（回退发起人
-- 部门）；云/物理 insert_delivered_ledger_row 取 customerUserId → 用户部门。
-- 存量回填只用可靠键，匹配不上留空（部门名不唯一，按名匹配不可靠）：
--   终端 ← 流程实例 payload->>'deptId'（normalize_applicant 写入，必为数字）；
--   云/物理 ← customer_user_id → system_users.dept_id（0046 索引覆盖）。

DO $$ BEGIN ALTER TABLE public.infra_terminal ADD COLUMN dept_id bigint; EXCEPTION WHEN duplicate_column THEN NULL; END $$;
DO $$ BEGIN ALTER TABLE public.infra_cloud_resource ADD COLUMN dept_id bigint; EXCEPTION WHEN duplicate_column THEN NULL; END $$;
DO $$ BEGIN ALTER TABLE public.infra_physical_resource ADD COLUMN dept_id bigint; EXCEPTION WHEN duplicate_column THEN NULL; END $$;

CREATE INDEX IF NOT EXISTS idx_infra_terminal_dept
    ON public.infra_terminal(tenant_id, dept_id) WHERE deleted = 0;
CREATE INDEX IF NOT EXISTS idx_infra_cloud_resource_dept
    ON public.infra_cloud_resource(tenant_id, dept_id) WHERE deleted = 0;
CREATE INDEX IF NOT EXISTS idx_infra_physical_resource_dept
    ON public.infra_physical_resource(tenant_id, dept_id) WHERE deleted = 0;

-- 终端回填：流程实例 payload 的 deptId（仅数字串才转换，脏数据留空）。
UPDATE public.infra_terminal t
   SET dept_id = (i.payload ->> 'deptId')::bigint
  FROM public.infra_flow_instance i
 WHERE t.flow_instance_id = i.id
   AND t.deleted = 0
   AND t.dept_id IS NULL
   AND i.payload ->> 'deptId' ~ '^[0-9]+$';

-- 云资源回填：使用人 → 部门。
UPDATE public.infra_cloud_resource r
   SET dept_id = u.dept_id
  FROM public.system_users u
 WHERE r.customer_user_id = u.id
   AND u.deleted = 0
   AND u.dept_id IS NOT NULL
   AND r.deleted = 0
   AND r.dept_id IS NULL;

-- 物理资源回填：同上。
UPDATE public.infra_physical_resource r
   SET dept_id = u.dept_id
  FROM public.system_users u
 WHERE r.customer_user_id = u.id
   AND u.deleted = 0
   AND u.dept_id IS NOT NULL
   AND r.deleted = 0
   AND r.dept_id IS NULL;
