import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import type { AssetOpsFlowApi } from '#/api/asset-ops/flow';

/** 步骤类型元数据（编辑器与列表共用） */
export const STEP_TYPES = [
  { value: 'llm', label: 'AI 处理' },
  { value: 'knowledge', label: '知识检索' },
  { value: 'agent', label: 'AI Agent' },
  { value: 'approval', label: '审批' },
  { value: 'manual', label: '人工执行' },
  { value: 'auto', label: '自动动作' },
  { value: 'http', label: 'HTTP 请求' },
  { value: 'notification', label: '通知' },
  { value: 'ticket_wait', label: '等待工单' },
] as const;

export const AUTO_ACTIONS = [
  { value: 'http_request', label: 'HTTP 请求（SSRF 防护）' },
  { value: 'start_flow', label: '启动子流程' },
  { value: 'firewall_push', label: '防火墙策略下发' },
  { value: 'trigger_scan', label: '触发扫描任务' },
  { value: 'create_ticket', label: '创建资源工单' },
  { value: 'set_context', label: '写流程上下文' },
  { value: 'ticket_approve', label: '工单审批' },
  { value: 'ticket_provision', label: '工单供应（Tofu）' },
  { value: 'ticket_deliver', label: '工单交付' },
  { value: 'check_risk_port', label: '高危端口检查' },
  { value: 'allocate_terminal_ip', label: '终端IP按部门VLAN分配' },
  { value: 'register_terminal', label: '终端入账' },
  { value: 'update_terminal', label: '终端变更' },
] as const;

export const CONDITION_OPS = [
  { value: 'eq', label: '等于' },
  { value: 'ne', label: '不等于' },
  { value: 'gt', label: '大于' },
  { value: 'gte', label: '大于等于' },
  { value: 'lt', label: '小于' },
  { value: 'lte', label: '小于等于' },
  { value: 'in', label: '属于' },
  { value: 'exists', label: '存在' },
] as const;

export function stepTypeLabel(type: string): string {
  return STEP_TYPES.find((t) => t.value === type)?.label ?? type;
}

/** 节点类型配色（画布节点边框与列表徽标共用） */
export const TYPE_COLORS: Record<string, string> = {
  agent: '#ff1493',
  approval: '#fa8c16',
  auto: '#1677ff',
  http: '#13c2c2',
  knowledge: '#20b2aa',
  llm: '#6a5acd',
  manual: '#52c41a',
  notification: '#8c8c8c',
  ticket_wait: '#722ed1',
};

/** HTTP 请求节点参数（与后端 http_request 动作 params 形状一致，供 actions 复用） */
export interface HttpRequestParams {
  body?: string;
  headers?: Record<string, unknown>;
  method?: string;
  /** 预期成功状态码；缺省按 2xx 语义 */
  successStatus?: number | number[];
  timeoutSeconds?: number;
  url?: string;
}

/** 出口草稿（nextText JSON 数组元素） */
export interface FlowEdgeDraft {
  /** 目标步骤 key */
  to: string;
  /** 条件说明（仅展示用） */
  when?: string;
}

/** 画布编辑器节点草稿 = FlowStep + 编辑器扩展字段 */
export interface FlowNodeDraft extends AssetOpsFlowApi.FlowStep {
  condField: string;
  condOp: string;
  condValue: string;
  /** 出口 JSON 文本（[{ to, when? }]），空串表示线性出口 */
  nextText: string;
  [key: string]: unknown;
}

/** 表格列 */
export function useGridColumns(): VxeTableGridOptions['columns'] {
  return [
    { type: 'seq', title: '序号', width: 50 },
    { field: 'name', title: '流程名称', minWidth: 180 },
    { field: 'description', title: '说明', minWidth: 200, showOverflow: 'tooltip' },
    { field: 'stepCount', title: '步骤数', width: 80 },
    {
      field: 'status',
      title: '状态',
      width: 90,
      slots: { default: 'status' },
    },
    { field: 'version', title: '版本', width: 70 },
    { field: 'updater', title: '更新人', width: 100 },
    { field: 'updateTime', title: '更新时间', width: 170 },
    {
      field: 'action',
      title: '操作',
      width: 160,
      fixed: 'right',
      slots: { default: 'action' },
    },
  ];
}
