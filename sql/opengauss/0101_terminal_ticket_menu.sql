-- 办公网IP申报页改版为终端设备工单页（0071/0087 之后该页同时承载
-- 办公网IP申报流程与终端变更申请流程）：菜单名改「终端设备工单」，
-- 路由 office-ip → terminal，图标对齐终端台账（monitor-smartphone）。
-- 页面组件 asset-ops/office-ip/index 与组件名 OfficeIpApply 保持不变
-- （keep-alive 依赖），流程定义名与通知模板不受影响。
-- 纯可移植 SQL（单表 UPDATE），PG 系 / KingbaseES / openGauss 同文。

UPDATE public.system_menu
   SET name = '终端设备工单',
       path = 'terminal',
       icon = 'lucide:monitor-smartphone',
       update_time = CURRENT_TIMESTAMP
 WHERE id = 30385
   AND deleted = 0
   AND (name <> '终端设备工单' OR path <> 'terminal' OR icon <> 'lucide:monitor-smartphone');
