-- 审批流接入 AI 风险摘要节点（0100，选项①实现）：
-- 云资产申请流程 / 网络策略申请流程：登记申报信息之后插入 LLM 节点
-- （type=llm），审批前自动生成风险与合规摘要，写入 context.aiSummary
-- 并随步骤结果展示，供审批人参考。
-- 1) 节点不带 modelId：运行时由 ai_nodes 兜底解析首个启用的对话模型
--    （ai.model_configs type='chat' status=0，与 MCP 默认对话同款）；
-- 2) 仅当本环境存在启用对话模型时才插入（新环境未配 AI 不改变流程）；
-- 3) 在途实例步骤按 step_key 物化，不受定义变更影响；新申请实例生效；
-- 4) jsonb 函数为 PG 系（KingbaseES/openGauss 兼容）；DM 链尚未产出。
-- 幂等：已存在 ai_summary 节点的定义不重复插入。

UPDATE public.infra_flow_definition f
   SET definition = jsonb_set(
         f.definition,
         '{steps}',
         jsonb_insert(f.definition->'steps', '{1}', jsonb_build_object(
           'key', 'ai_summary',
           'name', 'AI 风险摘要',
           'type', 'llm',
           'config', jsonb_build_object(
             'systemPrompt', '你是政务云资产审批助手。基于申请信息生成简明的风险与合规摘要，供审批人参考。中文输出，不超过 200 字，分点陈述。',
             'userPrompt', '申请信息：名称 {{payload.ecsName}}；规格 {{payload.cpuCores}}核/{{payload.memoryGb}}GB；操作系统 {{payload.ecsOs}}；IP {{payload.ipAddress}}；归属应用 {{payload.applicationName}}；客户 {{payload.customerName}}；用途/备注 {{payload.remarks}}。请评估：1) 资源规格合理性；2) 潜在安全风险（暴露面/高危端口）；3) 合规注意事项（等保/数据敏感级）。',
             'outputKey', 'aiSummary',
             'temperature', 0.3
           )
         ))
       ),
       version = f.version + 1,
       update_time = CURRENT_TIMESTAMP
 WHERE f.name = '云资产申请流程' AND f.deleted = 0
   AND EXISTS (SELECT 1 FROM ai.model_configs mc WHERE mc.type='chat' AND mc.status=0)
   AND NOT EXISTS (
       SELECT 1 FROM jsonb_array_elements(f.definition->'steps') s
       WHERE s->>'key' = 'ai_summary');

UPDATE public.infra_flow_definition f
   SET definition = jsonb_set(
         f.definition,
         '{steps}',
         jsonb_insert(f.definition->'steps', '{1}', jsonb_build_object(
           'key', 'ai_summary',
           'name', 'AI 风险摘要',
           'type', 'llm',
           'config', jsonb_build_object(
             'systemPrompt', '你是政务网络策略审批助手。基于策略申请信息生成简明的安全风险与合规摘要，供审批人参考。中文输出，不超过 200 字，分点陈述。',
             'userPrompt', '策略信息：源 {{payload.fwSourceAddress}} → 目的 {{payload.fwDestAddress}}:{{payload.fwDestPort}}/{{payload.fwProtocol}}，方向 {{payload.fwDirection}}，有效期 {{payload.fwValidUntil}}，申请理由 {{payload.reason}}。请评估：暴露面风险、最小权限原则符合性、合规注意事项。',
             'outputKey', 'aiSummary',
             'temperature', 0.3
           )
         ))
       ),
       version = f.version + 1,
       update_time = CURRENT_TIMESTAMP
 WHERE f.name = '网络策略申请流程' AND f.deleted = 0
   AND EXISTS (SELECT 1 FROM ai.model_configs mc WHERE mc.type='chat' AND mc.status=0)
   AND NOT EXISTS (
       SELECT 1 FROM jsonb_array_elements(f.definition->'steps') s
       WHERE s->>'key' = 'ai_summary');
