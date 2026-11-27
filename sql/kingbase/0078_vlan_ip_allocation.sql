-- VLAN 配置与终端 IP 按部门自动分配：
-- 1) infra_vlan：VLAN 登记（网段/网关/保留段），infra_vlan_dept 部门多对多绑定；
-- 2) infra_ip_allocation：地址池台账（reserved → active → released），部分唯一
--    索引硬保证「同租户同 VLAN 内在用地址不重复」；
-- 3) 办公网IP申报流程在主管审批与人工配置之间插入 allocate_ip 自动分配步骤
--    （审批后预分配，配置步人工确认或改同网段空闲地址），整串覆盖 + 守卫幂等；
-- 4) 资产中心新增「VLAN 配置」页面与按钮权限（super_admin）。

CREATE SEQUENCE IF NOT EXISTS public.infra_vlan_seq
    START WITH 1 INCREMENT BY 1 NO MINVALUE NO MAXVALUE CACHE 1;

CREATE TABLE IF NOT EXISTS public.infra_vlan (
    id bigint DEFAULT nextval('public.infra_vlan_seq'::regclass) NOT NULL,
    name character varying(64) NOT NULL,
    vlan_id integer NOT NULL,
    cidr character varying(64) NOT NULL,
    gateway character varying(64) DEFAULT ''::character varying NOT NULL,
    -- 保留地址/地址段，逗号分隔：192.168.1.1,192.168.1.100-192.168.1.150
    reserved_ranges character varying(256) DEFAULT ''::character varying NOT NULL,
    -- 0=启用 1=停用
    status smallint DEFAULT 0 NOT NULL,
    remarks character varying(256),
    creator character varying(64) DEFAULT ''::character varying NOT NULL,
    create_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updater character varying(64) DEFAULT ''::character varying NOT NULL,
    update_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    deleted smallint DEFAULT 0 NOT NULL,
    tenant_id bigint,
    CONSTRAINT infra_vlan_pkey PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_infra_vlan_tenant
    ON public.infra_vlan(tenant_id) WHERE deleted = 0;

CREATE SEQUENCE IF NOT EXISTS public.infra_vlan_dept_seq
    START WITH 1 INCREMENT BY 1 NO MINVALUE NO MAXVALUE CACHE 1;

CREATE TABLE IF NOT EXISTS public.infra_vlan_dept (
    id bigint DEFAULT nextval('public.infra_vlan_dept_seq'::regclass) NOT NULL,
    vlan_id bigint NOT NULL,
    dept_id bigint NOT NULL,
    creator character varying(64) DEFAULT ''::character varying NOT NULL,
    create_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updater character varying(64) DEFAULT ''::character varying NOT NULL,
    update_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    deleted smallint DEFAULT 0 NOT NULL,
    tenant_id bigint,
    CONSTRAINT infra_vlan_dept_pkey PRIMARY KEY (id)
);

-- 绑定唯一：同租户内一个 VLAN 对同一部门只绑一次（幂等重建依赖）。
CREATE UNIQUE INDEX IF NOT EXISTS uk_infra_vlan_dept
    ON public.infra_vlan_dept(tenant_id, vlan_id, dept_id) WHERE deleted = 0;

CREATE SEQUENCE IF NOT EXISTS public.infra_ip_allocation_seq
    START WITH 1 INCREMENT BY 1 NO MINVALUE NO MAXVALUE CACHE 1;

CREATE TABLE IF NOT EXISTS public.infra_ip_allocation (
    id bigint DEFAULT nextval('public.infra_ip_allocation_seq'::regclass) NOT NULL,
    vlan_id bigint NOT NULL,
    ip_address character varying(64) NOT NULL,
    -- reserved=审批后预分配 active=终端入账在用 released=已释放（可复用）
    status character varying(16) DEFAULT 'reserved'::character varying NOT NULL,
    flow_instance_id bigint,
    terminal_id bigint,
    mac_address character varying(64) DEFAULT ''::character varying NOT NULL,
    applicant_name character varying(64) DEFAULT ''::character varying NOT NULL,
    department character varying(128) DEFAULT ''::character varying NOT NULL,
    allocated_at timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    released_at timestamp without time zone,
    creator character varying(64) DEFAULT ''::character varying NOT NULL,
    create_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    updater character varying(64) DEFAULT ''::character varying NOT NULL,
    update_time timestamp without time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    deleted smallint DEFAULT 0 NOT NULL,
    tenant_id bigint,
    CONSTRAINT infra_ip_allocation_pkey PRIMARY KEY (id)
);

-- 在用地址唯一：reserved/active 不得重复（并发分配与人工改址的硬保证）。
CREATE UNIQUE INDEX IF NOT EXISTS uk_infra_ip_allocation_in_use
    ON public.infra_ip_allocation(tenant_id, vlan_id, ip_address)
    WHERE status IN ('reserved', 'active') AND deleted = 0;

CREATE INDEX IF NOT EXISTS idx_infra_ip_allocation_instance
    ON public.infra_ip_allocation(tenant_id, flow_instance_id) WHERE deleted = 0;

-- 资产中心「VLAN 配置」页面（排在风险管理之后，sort=10，不动既有排序）+ 按钮。
INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT 30390, 'VLAN 配置', '', 2, 10, 30342, 'vlan', 'lucide:network',
       'asset-ops/vlan/index', 'VlanConfig',
       0, true, true, true, 'system', 'system'
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_menu WHERE id = 30390 AND deleted = 0
);

INSERT INTO public.system_menu
    (id, name, permission, type, sort, parent_id, path, icon, component, component_name,
     status, visible, keep_alive, always_show, creator, updater)
SELECT m.id, m.name, m.permission, 3, m.sort, 30390, '', '', '', NULL,
       0, true, true, true, 'system', 'system'
FROM (VALUES
    (30391, 'VLAN 查询', 'infra:vlan:query', 1),
    (30392, 'VLAN 新增', 'infra:vlan:create', 2),
    (30393, 'VLAN 编辑', 'infra:vlan:update', 3),
    (30394, 'VLAN 删除', 'infra:vlan:delete', 4)
) AS m(id, name, permission, sort)
WHERE NOT EXISTS (SELECT 1 FROM public.system_menu WHERE id = m.id AND deleted = 0);

INSERT INTO public.system_role_menu (id, role_id, menu_id, creator, updater, deleted, tenant_id)
SELECT nextval('public.system_role_menu_seq'), r.id, m.menu_id, 'system', 'system', 0, 1
FROM public.system_role r
CROSS JOIN (VALUES (30390),(30391),(30392),(30393),(30394)) AS m(menu_id)
WHERE r.deleted = 0 AND r.status = 0 AND r.code = 'super_admin'
  AND NOT EXISTS (
      SELECT 1 FROM public.system_role_menu
      WHERE role_id = r.id AND menu_id = m.menu_id AND deleted = 0
  );

-- 办公网IP申报流程 v3：主管审批通过后自动预分配（allocate_terminal_ip），
-- 人工配置步确认/改址，后续步骤不变。守卫幂等：定义已含 allocate_ip 时跳过
-- （JSON 整串覆盖，与种子同步演进）。0070 的守卫以 register_terminal 为准，
-- 本迁移先行时 0070 守卫仍命中（v2 定义无 register_terminal 的库不适用——
-- 0070 必已先行），0001 直建库按迁移链顺序执行 0070 → 0078。
UPDATE public.infra_flow_definition
   SET definition = '{
         "steps": [
           {"key":"fill_context","name":"登记申报信息","type":"auto",
            "config":{"action":"set_context",
                      "params":{"key":"supervisor_username","fromPayloadField":"supervisorUsername"}}},
           {"key":"dept_approve","name":"部门主管审批","type":"approval",
            "config":{"assignee":{"role":"super_admin"},
                      "fromContext":"supervisor_username",
                      "timeoutHours":48,"onTimeout":"escalate_notify"}},
           {"key":"allocate_ip","name":"自动分配IP","type":"auto",
            "config":{"action":"allocate_terminal_ip","params":{}}},
           {"key":"assign_ip","name":"配置-分配IP","type":"manual",
            "config":{"assignee":{"role":"super_admin"},
                      "timeoutHours":72,"onTimeout":"escalate_notify"}},
           {"key":"confirm_open","name":"交付-开通确认","type":"manual",
            "config":{"assignee":{"role":"super_admin"}}},
           {"key":"register_terminal","name":"终端入账","type":"auto",
            "config":{"action":"register_terminal","params":{}}},
           {"key":"notify_result","name":"申报结果通知","type":"notification",
            "config":{"assignee":{"role":"super_admin"},
                      "templateCode":"office_ip_apply_notice",
                      "params":{
                        "applicantName":"{{payload.applicantName}}",
                        "department":"{{payload.department}}",
                        "macAddress":"{{payload.macAddress}}",
                        "requestedIp":"{{payload.requestedIp}}"
                      }}}
         ]
       }'::jsonb,
       description = '办公网终端 IP 申报：登记 → 主管动态审批（fromContext）→ 按部门 VLAN 自动分配空闲地址 → 配置（确认/改址）→ 开通交付确认 → 终端自动入账（资产中心-终端设备）→ 申报结果通知',
       version = version + 1, update_time = now(), updater = 'system'
 WHERE name = '办公网IP申报流程' AND tenant_id = 1 AND deleted = 0
   AND NOT (definition -> 'steps' @> '[{"key":"allocate_ip"}]'::jsonb);
