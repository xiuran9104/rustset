-- 部门/角色 Excel 导入按钮权限（excel.rs dept_import / role_import）。
-- handler 侧 require() 对 super_admin 直通；按钮行让普通角色也能被授予导入权限，
-- 与「用户导入」(1006) 的做法一致。

INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT m.id, m.name, m.permission, 3, m.sort, m.parent_id, '', '', '', NULL,
       0, true, true, true, 'system', 'system'
FROM (VALUES
    (1270, '部门导入', 'system:dept:import', 5, 103),
    (1271, '角色导入', 'system:role:import', 6, 101)
) AS m(id, name, permission, sort, parent_id)
WHERE NOT EXISTS (SELECT 1 FROM public.system_menu WHERE id = m.id AND deleted = 0);

INSERT INTO public.system_role_menu (id, role_id, menu_id, creator, updater, deleted, tenant_id)
SELECT nextval('public.system_role_menu_seq'), r.id, m.menu_id, 'system', 'system', 0, 1
FROM public.system_role r
CROSS JOIN (VALUES (1270),(1271)) AS m(menu_id)
WHERE r.deleted = 0 AND r.status = 0 AND r.code = 'super_admin'
  AND NOT EXISTS (
      SELECT 1 FROM public.system_role_menu
      WHERE role_id = r.id AND menu_id = m.menu_id AND deleted = 0
  );
