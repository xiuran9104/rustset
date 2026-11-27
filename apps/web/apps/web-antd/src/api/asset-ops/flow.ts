import type { PageParam, PageResult } from '@vben/request';

import { requestClient } from '#/api/request';

export namespace AssetOpsFlowApi {
  /** 流程定义 */
  export interface FlowDefinition {
    id: number;
    name: string;
    description: string;
    /** 0=启用 1=停用 */
    status: number;
    definition: { steps: FlowStep[] };
    version?: number;
    stepCount?: number;
    createTime?: string;
    updateTime?: string;
  }

  /** 步骤定义 */
  export interface FlowStep {
    key: string;
    name: string;
    type:
      | 'agent'
      | 'approval'
      | 'auto'
      | 'http'
      | 'knowledge'
      | 'llm'
      | 'manual'
      | 'notification'
      | 'ticket_wait';
    config: {
      action?: string;
      params?: Record<string, any>;
      assignee?: {
        role?: string;
        userIds?: number[];
        usernames?: string[];
        /** any=任一人通过（默认）；all=全员会签 */
        multi?: 'all' | 'any';
      };
      timeoutHours?: number;
      onTimeout?: 'auto_reject' | 'escalate_notify';
      templateCode?: string;
      ticketId?: number;
      [key: string]: any;
    };
    condition?: null | { field: string; op: string; value: any };
  }

  /** 流程实例 */
  export interface FlowInstance {
    id: number;
    definitionId: number;
    definitionName?: string;
    title: string;
    bizType?: string;
    bizId?: string;
    payload: Record<string, any>;
    status: 'cancelled' | 'completed' | 'failed' | 'running';
    currentIndex: number;
    currentStepName?: string;
    starter: string;
    startTime: string;
    finishTime?: string | null;
  }

  /** 步骤实例 */
  export interface FlowStepInstance {
    id: number;
    instanceId: number;
    stepKey: string;
    stepIndex: number;
    name: string;
    type: string;
    status: 'active' | 'cancelled' | 'done' | 'failed' | 'pending' | 'skipped';
    config: Record<string, any>;
    result: Record<string, any>;
    operator: string;
    comment: string;
    timeoutAt?: string | null;
    startedAt?: string | null;
    finishedAt?: string | null;
  }

  /** 我的待办步骤 */
  export interface FlowTodo {
    instanceId: number;
    stepId: number;
    stepKey: string;
    stepIndex: number;
    stepName: string;
    title: string;
    type: string;
    timeoutAt?: string | null;
    payload: Record<string, any>;
  }

  /** 节点类型注册表字段定义（GET /infra/flow-node-types 返回项的 fields 元素） */
  export interface FlowNodeTypeField {
    key: string;
    label?: string;
    widget?: string;
    required?: boolean;
    options?: Array<{ label?: string; value?: unknown } | string>;
    placeholder?: string;
    default?: unknown;
    min?: number;
    max?: number;
    step?: number;
  }

  /** 节点类型注册表条目（前端校验本地清单并追加漂移类型用） */
  export interface FlowNodeTypeDef {
    type: string;
    name?: string;
    icon?: string;
    color?: string;
    fields?: FlowNodeTypeField[];
  }
}

/** 流程定义 CRUD */
export function getFlowDefinitionPage(params: PageParam) {
  return requestClient.get<PageResult<AssetOpsFlowApi.FlowDefinition>>(
    '/infra/flow-definition/page',
    { params },
  );
}
export function getFlowDefinition(id: number) {
  return requestClient.get<AssetOpsFlowApi.FlowDefinition>(
    `/infra/flow-definition/get?id=${id}`,
  );
}
/** 按名称精确查启用中的定义 id（同名取最新）；发起实例前解析 definitionId 用 */
export function getFlowDefinitionIdByName(name: string) {
  return requestClient.get<number>('/infra/flow-definition/get-by-name', {
    params: { name },
  });
}
export function createFlowDefinition(data: AssetOpsFlowApi.FlowDefinition) {
  return requestClient.post('/infra/flow-definition/create', data);
}
export function updateFlowDefinition(data: AssetOpsFlowApi.FlowDefinition) {
  return requestClient.put('/infra/flow-definition/update', data);
}
export function deleteFlowDefinition(id: number) {
  return requestClient.get(`/infra/flow-definition/delete?id=${id}`);
}

/** 流程实例 */
export function getFlowInstancePage(
  params: PageParam & { definitionName?: string },
) {
  return requestClient.get<PageResult<AssetOpsFlowApi.FlowInstance>>(
    '/infra/flow-instance/page',
    { params },
  );
}

/** 节点类型注册表：新增节点类型只需后端注册 schema，前端追加渲染 */
export function getFlowNodeTypes() {
  return requestClient.get<AssetOpsFlowApi.FlowNodeTypeDef[]>(
    '/infra/flow-node-types',
  );
}
export function getFlowInstance(id: number) {
  return requestClient.get<{
    instance: AssetOpsFlowApi.FlowInstance;
    steps: AssetOpsFlowApi.FlowStepInstance[];
  }>(`/infra/flow-instance/get?id=${id}`);
}
export function startFlowInstance(data: {
  definitionId: number;
  payload?: Record<string, any>;
  title?: string;
}) {
  return requestClient.post<number>('/infra/flow-instance/create', data);
}
export function cancelFlowInstance(id: number) {
  return requestClient.post(`/infra/flow-instance/cancel?id=${id}`);
}
export function getFlowTodo() {
  return requestClient.get<AssetOpsFlowApi.FlowTodo[]>(
    '/infra/flow-instance/todo',
  );
}
export function approveFlowStep(
  instanceId: number,
  stepKey: string,
  data?: { comment?: string },
) {
  return requestClient.post(
    `/infra/flow-instance/${instanceId}/step/${stepKey}/approve`,
    data ?? {},
  );
}
export function rejectFlowStep(
  instanceId: number,
  stepKey: string,
  data: { comment: string },
) {
  return requestClient.post(
    `/infra/flow-instance/${instanceId}/step/${stepKey}/reject`,
    data,
  );
}
export function completeFlowStep(
  instanceId: number,
  stepKey: string,
  data?: { comment?: string; result?: any },
) {
  return requestClient.post(
    `/infra/flow-instance/${instanceId}/step/${stepKey}/complete`,
    data ?? {},
  );
}
export function retryFlowStep(instanceId: number, stepKey: string) {
  return requestClient.post(
    `/infra/flow-instance/${instanceId}/step/${stepKey}/retry`,
    {},
  );
}
