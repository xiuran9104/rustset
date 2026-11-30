-- 资产网段页退役、配置归口 VLAN 页（0097）：
-- 云资产/物理资产网段的配置入口移到 VLAN 配置页（两个独立按钮 + 弹窗，
-- 与办公网 VLAN 同页管理，天然区分终端/云/物理三个平面）。
-- 1) 页面菜单 30395 软删（路由组件 asset-ops/asset-segment/index 随前端删除）；
-- 2) 四个权限按钮 30396-30399 重挂到 VLAN 菜单 30390（权限码
--    infra:asset-segment:* 保留——VLAN 页的网段管理弹窗仍按此鉴权，
--    既有角色授权继续生效）。幂等可重放。

UPDATE public.system_menu
   SET deleted = 1, update_time = CURRENT_TIMESTAMP
 WHERE id = 30395 AND deleted = 0;

UPDATE public.system_menu
   SET parent_id = 30390, update_time = CURRENT_TIMESTAMP
 WHERE id IN (30396, 30397, 30398, 30399)
   AND parent_id = 30395 AND deleted = 0;
