-- 资源 IP 子表（0089）：一台资产的多个网络平面地址台账（动态行 + 字典驱动类型）。
-- 1) infra_resource_ip：按 (tenant_id, resource_type, resource_id) 挂在云资产/
--    物理资产名下，一资产多行；ip_type 引用字典 infra_resource_ip_type，
--    默认五类：服务器IP / NAT公网IP / NAT政务网IP / 内网IP / 其他——NAT
--    双平面（公网、政务网）内置，后续新平面（专线/IPv6 等）后台加字典即可，
--    不再动 schema；
-- 2) NAT 公网 IP 常被多台资产共用（端口段复用），故不做全局唯一，仅在
--    (tenant_id, resource_type, resource_id, ip, ip_type) 上幂等唯一；
-- 3) 主表 infra_cloud_resource.ip_address 保留（主用/管理 IP），工单交付、
--    Excel 导入导出、CMDB 同步链路不变，本表纯增量；
-- 4) 仅用可移植 SQL（无 jsonb/数组/方言分支），四库翻译目录同文。

CREATE SEQUENCE IF NOT EXISTS public.infra_resource_ip_seq
    START WITH 1 INCREMENT BY 1 NO MINVALUE NO MAXVALUE CACHE 1;

CREATE TABLE IF NOT EXISTS public.infra_resource_ip (
    id bigint DEFAULT nextval('public.infra_resource_ip_seq') NOT NULL,
    tenant_id bigint,
    -- 'cloud' | 'physical'，与资源工单 target_resource_type 对齐
    resource_type character varying(16) NOT NULL,
    resource_id bigint NOT NULL,
    ip character varying(64) NOT NULL,
    ip_type character varying(32) DEFAULT 'server'::character varying NOT NULL,
    remark character varying(256),
    creator character varying(64) DEFAULT ''::character varying NOT NULL,
    create_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updater character varying(64) DEFAULT ''::character varying NOT NULL,
    update_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    deleted smallint DEFAULT 0 NOT NULL,
    CONSTRAINT infra_resource_ip_pkey PRIMARY KEY (id)
);

-- 同租户同资产下 (ip, ip_type) 幂等唯一（软删行不占位，替换式保存依赖）。
CREATE UNIQUE INDEX IF NOT EXISTS uk_infra_resource_ip
    ON public.infra_resource_ip(tenant_id, resource_type, resource_id, ip, ip_type)
    WHERE deleted = 0;

CREATE INDEX IF NOT EXISTS idx_infra_resource_ip_resource
    ON public.infra_resource_ip(tenant_id, resource_type, resource_id)
    WHERE deleted = 0;

CREATE INDEX IF NOT EXISTS idx_infra_resource_ip_ip
    ON public.infra_resource_ip(tenant_id, ip)
    WHERE deleted = 0;

-- 字典类型：资产IP类型（后台「系统管理 → 字典」可自助扩展新平面）。
INSERT INTO public.system_dict_type
    (id, name, type, status, remark, creator, updater)
SELECT nextval('public.system_dict_type_seq'), '资产IP类型', 'infra_resource_ip_type', 0,
       '资源IP子表的地址类型（infra_resource_ip.ip_type）', '', ''
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_dict_type
    WHERE type = 'infra_resource_ip_type' AND deleted = 0
);

-- 字典数据：默认 NAT 双平面（公网 / 政务网）+ 服务器/内网/其他。
INSERT INTO public.system_dict_data
    (id, sort, label, value, dict_type, status, color_type, remark, creator, updater)
SELECT nextval('public.system_dict_data_seq'), 1, '服务器IP', 'server',
       'infra_resource_ip_type', 0, 'primary', '主用/管理 IP（与主表 ip_address 同源）', '', ''
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_dict_data
    WHERE dict_type = 'infra_resource_ip_type' AND value = 'server' AND deleted = 0
);

INSERT INTO public.system_dict_data
    (id, sort, label, value, dict_type, status, color_type, remark, creator, updater)
SELECT nextval('public.system_dict_data_seq'), 2, 'NAT公网IP', 'nat_public',
       'infra_resource_ip_type', 0, 'blue', '经 NAT 发布到互联网的公网地址', '', ''
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_dict_data
    WHERE dict_type = 'infra_resource_ip_type' AND value = 'nat_public' AND deleted = 0
);

INSERT INTO public.system_dict_data
    (id, sort, label, value, dict_type, status, color_type, remark, creator, updater)
SELECT nextval('public.system_dict_data_seq'), 3, 'NAT政务网IP', 'nat_gov',
       'infra_resource_ip_type', 0, 'cyan', '经 NAT 发布到政务外网的地址', '', ''
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_dict_data
    WHERE dict_type = 'infra_resource_ip_type' AND value = 'nat_gov' AND deleted = 0
);

INSERT INTO public.system_dict_data
    (id, sort, label, value, dict_type, status, color_type, remark, creator, updater)
SELECT nextval('public.system_dict_data_seq'), 4, '内网IP', 'intranet',
       'infra_resource_ip_type', 0, 'default', '政务内网/专线等内网平面地址', '', ''
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_dict_data
    WHERE dict_type = 'infra_resource_ip_type' AND value = 'intranet' AND deleted = 0
);

INSERT INTO public.system_dict_data
    (id, sort, label, value, dict_type, status, color_type, remark, creator, updater)
SELECT nextval('public.system_dict_data_seq'), 5, '其他', 'other',
       'infra_resource_ip_type', 0, 'default', NULL, '', ''
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_dict_data
    WHERE dict_type = 'infra_resource_ip_type' AND value = 'other' AND deleted = 0
);
