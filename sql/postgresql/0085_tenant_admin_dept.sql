-- 租户管理员部门绑定（对齐 0085 后的租户创建链路）：
-- 1) 存量租户没有顶级部门的，以租户名补建（tenant_id = 租户）；
-- 2) 租户管理员（tenant_admin 最早持有人）dept_id 为空的，绑到本租户
--    最早的顶级部门——管理员成为普通用户，出现在本租户用户管理部门树中；
-- 3) 「租户管理员密码重置」按钮权限（平台救援通道，compat.rs
--    tenant_admin_reset_password 使用的 system:tenant:update-password）。

INSERT INTO public.system_dept
    (id, name, parent_id, sort, phone, email, status, creator, updater, tenant_id)
SELECT nextval('public.system_dept_seq'), t.name, 0, 0, '', '', 0, 'system', 'system', t.id
FROM public.system_tenant t
WHERE t.deleted = 0
  AND NOT EXISTS (
      SELECT 1 FROM public.system_dept d
      WHERE d.tenant_id = t.id AND d.parent_id = 0 AND d.deleted = 0
  );

WITH admins AS (
    SELECT u.tenant_id, MIN(u.id) AS admin_id
    FROM public.system_users u
    JOIN public.system_user_role ur ON ur.user_id = u.id AND ur.deleted = 0
    JOIN public.system_role r ON r.id = ur.role_id AND r.deleted = 0
         AND r.code = 'tenant_admin' AND r.tenant_id = u.tenant_id
    WHERE u.deleted = 0
    GROUP BY u.tenant_id
), roots AS (
    SELECT tenant_id, MIN(id) AS dept_id
    FROM public.system_dept
    WHERE parent_id = 0 AND deleted = 0
    GROUP BY tenant_id
)
UPDATE public.system_users u
   SET dept_id = roots.dept_id, updater = 'system', update_time = now()
  FROM admins
  JOIN roots ON roots.tenant_id = admins.tenant_id
 WHERE u.id = admins.admin_id
   AND u.tenant_id = admins.tenant_id
   AND u.dept_id IS NULL
   AND u.deleted = 0;

INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT 1273, '租户管理员密码重置', 'system:tenant:update-password', 3, 7, 1138, '', '', '', NULL,
       0, true, true, true, 'system', 'system'
WHERE NOT EXISTS (SELECT 1 FROM public.system_menu WHERE id = 1273 AND deleted = 0);

INSERT INTO public.system_role_menu (id, role_id, menu_id, creator, updater, deleted, tenant_id)
SELECT nextval('public.system_role_menu_seq'), r.id, 1273, 'system', 'system', 0, 1
FROM public.system_role r
WHERE r.deleted = 0 AND r.status = 0 AND r.code = 'super_admin'
  AND NOT EXISTS (
      SELECT 1 FROM public.system_role_menu
      WHERE role_id = r.id AND menu_id = 1273 AND deleted = 0
  );
