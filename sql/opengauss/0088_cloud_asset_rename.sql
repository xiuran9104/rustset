-- 云资源 → 云资产 展示层改名（表名/API 路径/组件名不动，纯 UPDATE，幂等）：
-- 1) 资产中心菜单 30252「云资源」及按钮 30292-30295；基础设施菜单 30246
--    「云资源区」及按钮 30268-30271；
-- 2) 申请流程定义「云资源申请流程」→「云资产申请流程」（前端资源工单页按名
--    查找 resolveFlowDefinitionByName，须与本迁移同批发布）；
-- 3) 通知模板 resource_apply_notice 名称/内容/备注。
-- 已改名的行被 WHERE 守卫跳过，重复执行无副作用。仅用可移植 SQL
-- （无 jsonb 函数、无数组列、无方言分支），四库翻译目录同文。

UPDATE public.system_menu
   SET name = '云资产', update_time = CURRENT_TIMESTAMP
 WHERE id = 30252 AND name = '云资源' AND deleted = 0;

UPDATE public.system_menu
   SET name = REPLACE(name, '云资源', '云资产'), update_time = CURRENT_TIMESTAMP
 WHERE parent_id = 30252 AND name LIKE '%云资源%' AND deleted = 0;

UPDATE public.system_menu
   SET name = '云资产区', update_time = CURRENT_TIMESTAMP
 WHERE id = 30246 AND name = '云资源区' AND deleted = 0;

UPDATE public.system_menu
   SET name = REPLACE(name, '云资源', '云资产'), update_time = CURRENT_TIMESTAMP
 WHERE parent_id = 30246 AND name LIKE '%云资源%' AND deleted = 0;

UPDATE public.infra_flow_definition
   SET name = '云资产申请流程', update_time = CURRENT_TIMESTAMP
 WHERE name = '云资源申请流程' AND deleted = 0;

UPDATE public.system_notify_template
   SET name = '云资产申请通知',
       content = REPLACE(content, '云资源申请', '云资产申请'),
       remark = '云资产申请流程通知',
       update_time = CURRENT_TIMESTAMP
 WHERE code = 'resource_apply_notice' AND deleted = 0
   AND (name = '云资源申请通知' OR content LIKE '%云资源%' OR remark LIKE '%云资源%');
