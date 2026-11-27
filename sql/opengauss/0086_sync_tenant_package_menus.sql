-- 存量租户的 tenant_admin 角色菜单是建租户时的套餐快照，不随套餐演进
-- （历史租户 121/122 授权 141 项，普通套餐现为 257 项）。一次性按当前
-- 套餐增量补齐；只加不删——套餐裁剪由 authorized_menus 的运行时交集
-- 即时生效。此后套餐更新/租户换套餐由 Rust 侧同步（tenant_package_update
-- / tenant_update 调 sync_tenant_admin_package_menus）。

INSERT INTO public.system_role_menu
    (id, role_id, menu_id, creator, updater, deleted, tenant_id)
SELECT nextval('public.system_role_menu_seq'), r.id, m.menu_id::bigint,
       'system', 'system', 0, r.tenant_id
FROM public.system_role r
JOIN public.system_tenant t ON t.id = r.tenant_id AND t.deleted = 0
JOIN public.system_tenant_package p
  ON p.id = t.package_id AND p.deleted = 0 AND p.status = 0
CROSS JOIN LATERAL jsonb_array_elements_text(p.menu_ids::jsonb) m(menu_id)
WHERE r.code = 'tenant_admin' AND r.deleted = 0
  AND NOT EXISTS (
      SELECT 1 FROM public.system_role_menu rm
      WHERE rm.role_id = r.id AND rm.menu_id = m.menu_id::bigint AND rm.deleted = 0
  );
