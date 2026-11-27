-- 业务应用部门绑定（0081 同款）：infra_business_application 加 dept_id，
-- 页面按部门树（含子树）筛选。写入路径（Rust）：app_create/app_update 按
-- ownerUserId → 用户部门解析（缺省回退创建人用户名）；工单交付自动建户
-- 沿用工单的部门。存量回填只用可靠键（归属人部门），无归属留空。

DO $$ BEGIN ALTER TABLE public.infra_business_application ADD COLUMN dept_id bigint; EXCEPTION WHEN duplicate_column THEN NULL; END $$;

CREATE INDEX IF NOT EXISTS idx_infra_business_application_dept
    ON public.infra_business_application(tenant_id, dept_id) WHERE deleted = 0;

-- 回填：归属人 → 部门。
UPDATE public.infra_business_application a
   SET dept_id = u.dept_id
  FROM public.system_users u
 WHERE a.owner_user_id = u.id
   AND u.deleted = 0
   AND u.dept_id IS NOT NULL
   AND a.deleted = 0
   AND a.dept_id IS NULL;
