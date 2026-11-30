-- 资源 IP 类型更名（0091）：「内网IP」→「政务内网IP」。
-- 主表服务器 IP 本身多为内网地址，泛称「内网IP」与主表语义含混；点名
-- 「政务内网」后与 NAT公网/NAT政务网（外网出口）及主表服务器IP 各平面
-- 互不重叠（存储/备份/心跳等仍走「其他」或后台自增字典）。值 intranet
-- 不变，存量行不受影响；幂等可重放。

UPDATE public.system_dict_data
   SET label = '政务内网IP',
       remark = '政务内网专线等内网平面地址（主表服务器IP之外）',
       update_time = CURRENT_TIMESTAMP
 WHERE dict_type = 'infra_resource_ip_type'
   AND value = 'intranet'
   AND deleted = 0
   AND label = '内网IP';
