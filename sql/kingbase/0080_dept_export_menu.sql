-- 部门 Excel 导出按钮权限（excel.rs dept_export，与「角色导出」1012 同做法）。

INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT 1272, '部门导出', 'system:dept:export', 3, 6, 103, '', '', '', NULL,
       0, true, true, true, 'system', 'system'
WHERE NOT EXISTS (SELECT 1 FROM public.system_menu WHERE id = 1272 AND deleted = 0);

INSERT INTO public.system_role_menu (id, role_id, menu_id, creator, updater, deleted, tenant_id)
SELECT nextval('public.system_role_menu_seq'), r.id, 1272, 'system', 'system', 0, 1
FROM public.system_role r
WHERE r.deleted = 0 AND r.status = 0 AND r.code = 'super_admin'
  AND NOT EXISTS (
      SELECT 1 FROM public.system_role_menu
      WHERE role_id = r.id AND menu_id = 1272 AND deleted = 0
  );
