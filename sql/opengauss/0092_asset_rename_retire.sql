-- 物理资产改名 + 发现资产页面退役（0092）：
-- 1) 「物理资源」→「物理资产」（菜单 30345 + 按钮 30346-30349），与 0088
--    「云资源→云资产」同模式，纯展示层改名，权限码 infra:physical-resource:* 不变；
-- 2) 「发现资产」（菜单 30243 + infra:asset:* 按钮）随页面退役软删：
--    等保/密评/端口指纹并入台账（0093），扫描结果改写台账（应用层），
--    infra_asset 表保留归档、停止读写。软删可恢复，幂等可重放。

UPDATE public.system_menu
   SET name = '物理资产', update_time = CURRENT_TIMESTAMP
 WHERE id = 30345 AND name = '物理资源' AND deleted = 0;

UPDATE public.system_menu
   SET name = REPLACE(name, '物理资源', '物理资产'), update_time = CURRENT_TIMESTAMP
 WHERE parent_id = 30345 AND name LIKE '%物理资源%' AND deleted = 0;

UPDATE public.system_menu
   SET deleted = 1, update_time = CURRENT_TIMESTAMP
 WHERE id = 30243 AND deleted = 0;

UPDATE public.system_menu
   SET deleted = 1, update_time = CURRENT_TIMESTAMP
 WHERE parent_id = 30243
   AND permission LIKE 'infra:asset:%' AND deleted = 0;
