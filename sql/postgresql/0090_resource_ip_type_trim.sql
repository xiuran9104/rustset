-- 资源 IP 类型收敛（0090）：主表 ip_address 已表达服务器/主用 IP，清单里的
-- 「服务器IP」与之重复、语义含混——下线该默认类型，默认保留 NAT 双平面
-- （NAT公网IP / NAT政务网IP）+ 内网IP / 其他，其余平面走字典自助扩展。
-- 存量 ip_type='server' 行（若有）保留原值不回改；列默认值改为空串，
-- 插入路径必须显式携带 ip_type。软删字典行保审计，幂等可重放。

DELETE FROM public.system_dict_data
 WHERE dict_type = 'infra_resource_ip_type' AND value = 'server' AND deleted = 0;

ALTER TABLE public.infra_resource_ip
    ALTER COLUMN ip_type SET DEFAULT '';
