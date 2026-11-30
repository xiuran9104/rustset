-- VLAN 配置页退役、办公网网段管理归口终端页（0098，硬删除版本）：
-- 终端设备页部门树节点自带编辑入口（铅笔 → 按部门管理绑定的办公网 VLAN），
-- 独立 VLAN 页不再需要；资产网段页（0097 已软删）的配置入口同步归口
-- 各台账页（云/物理页弹窗），页面菜单一并硬删除。
-- 1) 两组权限按钮重挂存活菜单：infra:vlan:* → 终端设备菜单 30386
--    （终端页弹窗鉴权载体）；infra:asset-segment:* → 资产中心目录 30342
--    （云/物理台账页弹窗鉴权载体）；
-- 2) 清理两个页面菜单的角色授权与租户套餐引用（避免悬空 id）；
-- 3) 硬删除页面菜单行 30390、30395。
-- 幂等：删除/重挂均天然可重放。

-- 1) 权限按钮重挂存活菜单（权限载体保留）。
UPDATE public.system_menu
   SET parent_id = 30386, update_time = CURRENT_TIMESTAMP
 WHERE id IN (30391, 30392, 30393, 30394)
   AND parent_id = 30390 AND deleted = 0;

UPDATE public.system_menu
   SET parent_id = 30342, update_time = CURRENT_TIMESTAMP
 WHERE id IN (30396, 30397, 30398, 30399)
   AND parent_id = 30390 AND deleted = 0;

-- 2) 页面菜单的角色授权清理。
DELETE FROM public.system_role_menu
 WHERE menu_id IN (30390, 30395);

-- 3) 租户套餐 menu_ids 数组摘除两个页面 id。
UPDATE public.system_tenant_package
   SET menu_ids = (
       SELECT COALESCE(jsonb_agg(to_jsonb(el.value::bigint)), '[]'::jsonb)::text
       FROM jsonb_array_elements_text(menu_ids::jsonb) AS el(value)
       WHERE el.value NOT IN ('30390', '30395')
   ),
   update_time = CURRENT_TIMESTAMP
 WHERE menu_ids LIKE '%30390%'
    OR menu_ids LIKE '%30395%';

-- 4) 硬删除页面菜单行。
DELETE FROM public.system_menu
 WHERE id IN (30390, 30395);
