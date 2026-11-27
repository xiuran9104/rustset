-- 终端变更申请流程（0071）：update_terminal 参数补 newDeptId。
-- 部门名在租户内可重复（不同公司同名部门是正常业务），唯一的是部门
-- 节点（绝对路径）；变更表单改为部门树选择，按 id 定位，名字由 id 反查。
-- 幂等：定义已含 newDeptId 参数时跳过（JSON 整串覆盖，与种子同步演进）。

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
                      "templateCode":"office_ip_apply_notice",
                      "params":{
                        "applicantName":"{{payload.applicantName}}",
                        "department":"{{payload.department}}",
                        "macAddress":"{{payload.macAddress}}",
                        "requestedIp":"{{payload.newIpAddress}}"
                      }}}
         ]
       }'::jsonb,
       description = '终端台账变更：登记 → 部门主管动态审批（fromContext）→ update_terminal 更新台账（退役/信息变更，部门按 id 定位）→ 结果通知',
       version = version + 1, update_time = now(), updater = 'system'
 WHERE name = '终端变更申请流程' AND tenant_id = 1 AND deleted = 0
   AND definition::text NOT LIKE '%"newDeptId"%';
