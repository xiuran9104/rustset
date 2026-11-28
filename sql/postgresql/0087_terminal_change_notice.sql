-- 终端变更通知模板（0071 曾复用办公网IP申报的模板，通知文案误带
-- 「办公网IP申报」字样且指向 office-ip 页面，观感上终端变更被归到
-- office-ip 名下）：新增终端专用模板，「终端变更申请流程」通知步改用之。

INSERT INTO public.system_notify_template
    (id, name, code, nickname, content, type, params, status, remark, creator, updater)
SELECT nextval('public.system_notify_template_seq'), '终端变更通知', 'terminal_change_notice', '流程提醒',
       '终端变更「{title}」：MAC {macAddress}，当前步骤「{stepName}」已处理，请到 运营流程 → 流程实例 跟进。',
       2, '["flowName","stepName","title","macAddress"]', 0,
       '终端变更申请流程通知', 'system', 'system'
WHERE NOT EXISTS (
    SELECT 1 FROM public.system_notify_template
    WHERE code = 'terminal_change_notice' AND deleted = 0
);

-- 「终端变更申请流程」通知步换用终端专用模板（整串覆盖 + 守卫幂等）。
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
           {"key":"update_terminal","name":"更新终端台账","type":"auto",
            "config":{"action":"update_terminal",
                      "params":{
                        "macAddress":"{{payload.macAddress}}",
                        "operation":"{{payload.operation}}",
                        "newApplicantName":"{{payload.newApplicantName}}",
                        "newDeptId":"{{payload.newDeptId}}",
                        "newDepartment":"{{payload.newDepartment}}",
                        "newIpAddress":"{{payload.newIpAddress}}",
                        "newAccessPeriod":"{{payload.newAccessPeriod}}"
                      }}},
           {"key":"notify_done","name":"变更结果通知","type":"notification",
            "config":{"assignee":{"role":"super_admin"},
                      "templateCode":"terminal_change_notice",
                      "params":{
                        "applicantName":"{{payload.applicantName}}",
                        "macAddress":"{{payload.macAddress}}"
                      }}}
         ]
       }'::jsonb,
       version = version + 1, update_time = now(), updater = 'system'
 WHERE name = '终端变更申请流程' AND tenant_id = 1 AND deleted = 0
   AND definition::text NOT LIKE '%"terminal_change_notice"%';
