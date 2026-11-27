import type { PageParam, PageResult } from '@vben/request';

import { requestClient } from '#/api/request';

export namespace AiAgentPresetApi {
  /** Agent 预设：可复用的 AI 代理配置（模型+提示词+工具+知识库） */
  export interface AgentPreset {
    description?: string;
    id?: number;
    knowledgeIds?: number[];
    maxTokens?: number;
    modelId: number;
    name: string;
    status: number;
    systemPrompt?: string;
    temperature?: number;
    toolIds?: number[];
  }
}

/** 查询 Agent 预设分页 */
export function getAgentPresetPage(params: PageParam) {
  return requestClient.get<PageResult<AiAgentPresetApi.AgentPreset>>(
    '/ai/agent-preset/page',
    { params },
  );
}

/** 查询 Agent 预设详情 */
export function getAgentPreset(id: number) {
  return requestClient.get<AiAgentPresetApi.AgentPreset>(
    `/ai/agent-preset/get?id=${id}`,
  );
}

/** 新增 Agent 预设 */
export function createAgentPreset(data: AiAgentPresetApi.AgentPreset) {
  return requestClient.post('/ai/agent-preset/create', data);
}

/** 修改 Agent 预设 */
export function updateAgentPreset(data: AiAgentPresetApi.AgentPreset) {
  return requestClient.put('/ai/agent-preset/update', data);
}

/** 删除 Agent 预设（后端为 GET 语义） */
export function deleteAgentPreset(id: number) {
  return requestClient.get(`/ai/agent-preset/delete?id=${id}`);
}
