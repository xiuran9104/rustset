-- 资产网段配置（0094）：云资产/物理资产各自独立的网段池，与 VLAN 按
-- 部门绑定模式无关。扫描任务发现的新 IP（台账匹配不到时）按最长前缀
-- 匹配这里的 CIDR 判定归属：命中云段→自动建「未分配」云资产行；命中
-- 物理段→建「未分配」物理资产行；都未命中→不建行（仅计扫描计数）。
-- 一个网段只归属一类资产；同租户同类型下 CIDR 唯一（软删行不占位）。

CREATE SEQUENCE IF NOT EXISTS public.infra_asset_segment_seq
    START WITH 1 INCREMENT BY 1 NO MINVALUE NO MAXVALUE CACHE 1;

CREATE TABLE IF NOT EXISTS public.infra_asset_segment (
    id bigint DEFAULT nextval('public.infra_asset_segment_seq') NOT NULL,
    tenant_id bigint,
    -- 'cloud' | 'physical'：该网段内的 IP 视为哪类资产
    asset_type character varying(16) NOT NULL,
    name character varying(128) DEFAULT ''::character varying NOT NULL,
    -- IPv4 CIDR，如 10.40.0.0/16（前缀匹配仅支持 IPv4，与 CMDB 网络区域一致）
    cidr character varying(64) NOT NULL,
    gateway character varying(64) DEFAULT ''::character varying NOT NULL,
    remark character varying(256),
    creator character varying(64) DEFAULT ''::character varying NOT NULL,
    create_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updater character varying(64) DEFAULT ''::character varying NOT NULL,
    update_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    deleted smallint DEFAULT 0 NOT NULL,
    CONSTRAINT infra_asset_segment_pkey PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_infra_asset_segment
    ON public.infra_asset_segment(tenant_id, asset_type, cidr)
    WHERE deleted = 0;

CREATE INDEX IF NOT EXISTS idx_infra_asset_segment_tenant
    ON public.infra_asset_segment(tenant_id, asset_type) WHERE deleted = 0;

-- 资产中心「资产网段」页面（排在 VLAN 配置之后，sort=11）+ 按钮 + 超管授权。
INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT 30395, '资产网段', '', 2, 11, 30342, 'asset-segment', 'lucide:gantt-chart',
       'asset-ops/asset-segment/index', 'AssetOpsAssetSegment',
       0, true, true, true, 'system', 'system'
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_menu WHERE id = 30395 AND deleted = 0
);

INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT m.id, m.name, m.permission, 3, m.sort, 30395, '', '', '', NULL,
       0, true, true, true, 'system', 'system'
FROM (VALUES
    (30396, '资产网段查询', 'infra:asset-segment:query', 1),
    (30397, '资产网段新增', 'infra:asset-segment:create', 2),
    (30398, '资产网段编辑', 'infra:asset-segment:update', 3),
    (30399, '资产网段删除', 'infra:asset-segment:delete', 4)
) AS m(id, name, permission, sort)
WHERE NOT EXISTS (SELECT 1 FROM public.system_menu WHERE id = m.id AND deleted = 0);

INSERT INTO public.system_role_menu (id, role_id, menu_id, creator, updater, deleted, tenant_id)
SELECT nextval('public.system_role_menu_seq'), r.id, m.menu_id, 'system', 'system', 0, 1
FROM public.system_role r
CROSS JOIN (VALUES (30395),(30396),(30397),(30398),(30399)) AS m(menu_id)
WHERE r.deleted = 0 AND r.status = 0 AND r.code = 'super_admin'
  AND NOT EXISTS (
      SELECT 1 FROM public.system_role_menu
      WHERE role_id = r.id AND menu_id = m.menu_id AND deleted = 0
  );
