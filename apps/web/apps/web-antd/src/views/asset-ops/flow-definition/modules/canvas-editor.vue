<script lang="ts" setup>
import type { Connection, Edge, Node } from '@vue-flow/core';

import type { HttpRequestParams, FlowEdgeDraft, FlowNodeDraft } from '../data';

import { computed, nextTick, ref, watch } from 'vue';

import dagre from '@dagrejs/dagre';
import { Background } from '@vue-flow/background';
import { Controls } from '@vue-flow/controls';
import { MarkerType, VueFlow, useVueFlow } from '@vue-flow/core';

import { AUTO_ACTIONS, STEP_TYPES, TYPE_COLORS } from '../data';

/** simple-list 响应 DTO（仅声明面板所需字段） */
interface RoleSimpleItem {
  code: string;
  name: string;
}
interface AgentPresetSimpleItem {
  description?: string;
  id: number;
  name: string;
}
interface NotifyTemplateSimpleItem {
  code: string;
  name: string;
}
interface NotifyTemplatePageResult {
  list?: NotifyTemplateSimpleItem[];
}
interface ModelSimpleItem {
  id: number;
  model: string;
  name: string;
}
interface KnowledgeSimpleItem {
  id: number;
  name: string;
}
interface ToolSimpleItem {
  id: number;
  name: string;
}

interface TypeOption {
  label: string;
  value: string;
}

const props = defineProps<{ steps: FlowNodeDraft[] }>();
const emit = defineEmits(['update:steps']);

const { fitView, onConnect, onEdgeDoubleClick, onNodeDoubleClick } =
  useVueFlow();

const nodes = ref<Node[]>([]);
const edges = ref<Edge[]>([]);
const selectedStep = ref<FlowNodeDraft | null>(null);
const selectedKey = ref('');

// AI 资源选项（模型/知识库/工具/角色/Agent预设/通知模板）
const modelOptions = ref<{ label: string; value: number }[]>([]);
const knowledgeOptions = ref<{ label: string; value: number }[]>([]);
const toolOptions = ref<{ label: string; value: number }[]>([]);
const roleOptions = ref<{ label: string; value: string }[]>([]);
const agentPresetOptions = ref<{ label: string; value: number }[]>([]);
const notifyTemplateOptions = ref<{ label: string; value: string }[]>([]);

async function loadAIOptions() {
  const { requestClient } = await import('#/api/request');
  // 拉取系统角色列表
  requestClient
    .get<RoleSimpleItem[]>('/system/role/simple-list')
    .then((list) => {
      roleOptions.value = (list ?? []).map((r) => ({
        label: `${r.name}（${r.code}）`,
        value: r.code,
      }));
    })
    .catch(() => {});
  // 拉取 Agent 预设列表
  requestClient
    .get<AgentPresetSimpleItem[]>('/ai/agent-preset/simple-list')
    .then((list) => {
      agentPresetOptions.value = (list ?? []).map((a) => ({
        label: `${a.name}（${a.description?.slice(0, 20) ?? ''}）`,
        value: a.id,
      }));
    })
    .catch(() => {});
  // 拉取通知模板列表
  requestClient
    .get<NotifyTemplatePageResult>('/system/notify-template/page', {
      params: { pageNo: 1, pageSize: 100 },
    })
    .then((page) => {
      notifyTemplateOptions.value = (page?.list ?? []).map((t) => ({
        label: `${t.name}（${t.code}）`,
        value: t.code,
      }));
    })
    .catch(() => {});
  // 拉取 chat 模型列表
  requestClient
    .get<ModelSimpleItem[]>('/ai/model/simple-list', { params: { type: 'chat' } })
    .then((list) => {
      modelOptions.value = (list ?? []).map((m) => ({
        label: `${m.name}（${m.model}）`,
        value: m.id,
      }));
    })
    .catch(() => {});
  // 拉取知识库列表
  requestClient
    .get<KnowledgeSimpleItem[]>('/ai/knowledge/base/simple-list')
    .then((list) => {
      knowledgeOptions.value = (list ?? []).map((kb) => ({
        label: kb.name,
        value: kb.id,
      }));
    })
    .catch(() => {});
  // 拉取工具列表
  requestClient
    .get<ToolSimpleItem[]>('/ai/tool/simple-list')
    .then((list) => {
      toolOptions.value = (list ?? []).map((t) => ({
        label: t.name,
        value: t.id,
      }));
    })
    .catch(() => {});
}
loadAIOptions();

// ---- 节点类型注册表：本地清单为准渲染，注册表多出的类型在下拉尾部追加 ----
const registryStepTypes = ref<TypeOption[]>([]);
const registryAutoActions = ref<TypeOption[]>([]);

const stepTypeOptions = computed<TypeOption[]>(() => [
  ...STEP_TYPES,
  ...registryStepTypes.value.filter(
    (t) => !STEP_TYPES.some((local) => local.value === t.value),
  ),
]);

const autoActionOptions = computed<TypeOption[]>(() => [
  ...AUTO_ACTIONS,
  ...registryAutoActions.value.filter(
    (a) => !AUTO_ACTIONS.some((local) => local.value === a.value),
  ),
]);

async function loadNodeTypes() {
  try {
    const { getFlowNodeTypes } = await import('#/api/asset-ops/flow');
    const list = await getFlowNodeTypes();
    for (const def of list ?? []) {
      if (!def?.type) continue;
      if (def.color && !TYPE_COLORS[def.type]) {
        TYPE_COLORS[def.type] = def.color;
      }
      if (
        def.type !== 'auto' &&
        !STEP_TYPES.some((t) => t.value === def.type)
      ) {
        registryStepTypes.value.push({
          label: def.name || def.type,
          value: def.type,
        });
      }
      if (def.type === 'auto') {
        const actionField = (def.fields ?? []).find((f) => f.key === 'action');
        for (const option of actionField?.options ?? []) {
          const value =
            typeof option === 'string' ? option : String(option?.value ?? '');
          if (!value || AUTO_ACTIONS.some((a) => a.value === value)) continue;
          registryAutoActions.value.push({
            label: (typeof option === 'string' ? '' : option?.label) || value,
            value,
          });
        }
      }
    }
  } catch {
    // 注册表不可用时静默回退本地清单，保持编辑器可用
  }
}
loadNodeTypes();

/** 解析出口 JSON 文本，非法内容按无出口处理 */
function parseNextEdges(text: string): FlowEdgeDraft[] {
  if (!text) return [];
  try {
    const parsed: unknown = JSON.parse(text);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(isFlowEdgeDraft);
  } catch {
    return [];
  }
}

function isFlowEdgeDraft(value: unknown): value is FlowEdgeDraft {
  return (
    typeof value === 'object' &&
    value !== null &&
    'to' in value &&
    typeof (value as { to?: unknown }).to === 'string'
  );
}

// steps → nodes + edges
function syncToCanvas() {
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: 'LR', nodesep: 60, ranksep: 100 });
  g.setDefaultEdgeLabel(() => ({}));

  const nodeList: Node[] = props.steps.map((step, i) => ({
    id: step.key,
    position: { x: i * 200, y: 0 },
    data: { label: step.name || step.key, type: step.type },
    style: {
      background: '#fff',
      border: `2px solid ${TYPE_COLORS[step.type] || '#ccc'}`,
      borderRadius: '8px',
      padding: '8px 12px',
      fontSize: '12px',
      width: '140px',
    },
  }));
  nodeList.forEach((n) => g.setNode(n.id, { width: 140, height: 50 }));

  const edgeList: Edge[] = [];
  props.steps.forEach((step) => {
    for (const edge of parseNextEdges(step.nextText)) {
      if (edge.to && edge.to !== step.key) {
        edgeList.push({
          id: `${step.key}->${edge.to}`,
          source: step.key,
          target: edge.to,
          animated: true,
          markerEnd: MarkerType.ArrowClosed,
          label: edge.when ? '条件' : undefined,
          style: { stroke: '#999' },
        });
        g.setEdge(step.key, edge.to);
      }
    }
  });

  // dagre 自动布局
  dagre.layout(g);
  nodeList.forEach((node) => {
    const pos = g.node(node.id);
    if (pos) {
      node.position = { x: pos.x - 70, y: pos.y - 25 };
    }
  });

  nodes.value = nodeList;
  edges.value = edgeList;

  nextTick(() => fitView({ padding: 0.2 }));
}

// nodes + edges → steps
function syncFromCanvas(): FlowNodeDraft[] {
  const stepMap = new Map(props.steps.map((s) => [s.key, s]));
  const result: FlowNodeDraft[] = [];
  for (const node of nodes.value) {
    const step = stepMap.get(node.id);
    if (!step) continue;
    // 用循环收集出口（vue-flow Edge 为大型联合类型，避免在泛型回调里推导）
    const outgoing: { to: string }[] = [];
    for (const edge of edges.value) {
      if (edge.source === node.id) {
        outgoing.push({ to: edge.target });
      }
    }
    step.nextText =
      outgoing.length === 0 ? '' : JSON.stringify(outgoing);
    result.push(step);
  }
  return result;
}

// 连线 → 添加出口
onConnect((connection: Connection) => {
  const source = props.steps.find((s) => s.key === connection.source);
  const target = props.steps.find((s) => s.key === connection.target);
  if (!source || !target || source.key === target.key) return;
  const next = parseNextEdges(source.nextText);
  if (!next.some((n) => n.to === target.key)) {
    next.push({ to: target.key });
    source.nextText = JSON.stringify(next);
  }
  edges.value.push({
    id: `${connection.source}->${connection.target}`,
    source: connection.source,
    target: connection.target,
    animated: true,
    markerEnd: MarkerType.ArrowClosed,
  });
  emitUpdate();
});

// 双击边 → 删除出口
onEdgeDoubleClick(({ edge }) => {
  const source = props.steps.find((s) => s.key === edge.source);
  if (source) {
    const filtered = parseNextEdges(source.nextText).filter(
      (n) => n.to !== edge.target,
    );
    source.nextText = filtered.length ? JSON.stringify(filtered) : '';
  }
  const remaining: Edge[] = [];
  for (const item of edges.value) {
    if (item.id !== edge.id) {
      remaining.push(item);
    }
  }
  edges.value = remaining;
  emitUpdate();
});

// 双击节点 → 属性面板
onNodeDoubleClick(({ node }) => {
  selectedKey.value = node.id;
  selectedStep.value =
    props.steps.find((s) => s.key === node.id) ?? null;
});

function emitUpdate() {
  emit('update:steps', syncFromCanvas());
}

function addStep() {
  const index = props.steps.length;
  const key = `step_${index + 1}`;
  const newStep: FlowNodeDraft = {
    key,
    name: `新步骤 ${index + 1}`,
    type: 'approval',
    config: { assignee: { role: 'super_admin' } },
    condition: null,
    condField: '',
    condOp: 'eq',
    condValue: '',
    nextText: '',
  };
  props.steps.push(newStep);
  syncToCanvas();
}

function removeStep(key: string) {
  const idx = props.steps.findIndex((s) => s.key === key);
  if (idx >= 0) {
    props.steps.splice(idx, 1);
    // 清除所有指向该步骤的出口
    props.steps.forEach((s) => {
      const next = parseNextEdges(s.nextText);
      if (next.length === 0) return;
      const filtered = next.filter((n) => n.to !== key);
      s.nextText = filtered.length ? JSON.stringify(filtered) : '';
    });
    if (selectedKey.value === key) {
      selectedStep.value = null;
      selectedKey.value = '';
    }
    syncToCanvas();
    emitUpdate();
  }
}

function onStepTypeChange(value: unknown) {
  if (selectedStep.value) {
    selectedStep.value.type = value as FlowNodeDraft['type'];
  }
}

function onAssigneeRoleChange(value: unknown) {
  const step = selectedStep.value;
  if (!step) return;
  if (!step.config.assignee) step.config.assignee = {};
  step.config.assignee.role = typeof value === 'string' ? value : undefined;
}

function onTemplateCodeChange(value: unknown) {
  if (selectedStep.value) {
    selectedStep.value.config.templateCode =
      typeof value === 'string' ? value : undefined;
  }
}

/** JSON 文本框 change → 抛弃非法输入、合法时写回 params（非对象输入忽略） */
function onParamsJsonChange(e: Event) {
  const step = selectedStep.value;
  if (!step) return;
  const target = e.target;
  const text =
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
      ? target.value
      : '';
  try {
    const parsed: unknown = JSON.parse(text || '{}');
    if (typeof parsed === 'object' && parsed !== null) {
      step.config.params = parsed as Record<string, unknown>;
    }
  } catch {
    // 非法 JSON 忽略，保留上次合法值
  }
}

// ---- HTTP 请求节点（与后端 http_request 动作 params 形状一致，供 actions 复用） ----
const HTTP_METHODS = ['GET', 'POST', 'PUT', 'DELETE'] as const;

const httpParams = computed<HttpRequestParams>(() => {
  const params = selectedStep.value?.config.params;
  return (
    typeof params === 'object' && params !== null ? params : {}
  ) as HttpRequestParams;
});

const httpHeadersText = computed(() => {
  const headers = httpParams.value.headers;
  return headers && typeof headers === 'object'
    ? JSON.stringify(headers)
    : '';
});

const httpBodyText = computed(() => {
  const body = httpParams.value.body;
  return typeof body === 'string'
    ? body
    : body === undefined || body === null
      ? ''
      : JSON.stringify(body);
});

const httpSuccessStatusText = computed(() => {
  const status = httpParams.value.successStatus;
  if (typeof status === 'number') return String(status);
  return Array.isArray(status) ? status.join(',') : '';
});

function setHttpParam(key: keyof HttpRequestParams, value: unknown) {
  const step = selectedStep.value;
  if (!step) return;
  const base: Record<string, unknown> =
    typeof step.config.params === 'object' && step.config.params !== null
      ? { ...step.config.params }
      : {};
  if (value === '' || value === null || value === undefined) {
    delete base[key];
  } else {
    base[key] = value;
  }
  step.config.params = base;
}

function onHttpMethodChange(value: unknown) {
  setHttpParam('method', value);
}

function onHttpUrlChange(e: Event) {
  const target = e.target;
  setHttpParam(
    'url',
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
      ? target.value
      : '',
  );
}

function onHttpHeadersChange(e: Event) {
  const target = e.target;
  const text =
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
      ? target.value
      : '';
  if (!text.trim()) {
    setHttpParam('headers', '');
    return;
  }
  try {
    const parsed: unknown = JSON.parse(text);
    if (typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed)) {
      setHttpParam('headers', parsed as Record<string, unknown>);
    }
  } catch {
    // 非法 JSON 忽略，保留上次合法值
  }
}

function onHttpBodyChange(e: Event) {
  const target = e.target;
  setHttpParam(
    'body',
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
      ? target.value
      : '',
  );
}

function onHttpTimeoutChange(value: unknown) {
  if (value === '' || value === null || value === undefined) {
    setHttpParam('timeoutSeconds', '');
    return;
  }
  const seconds = Number(value);
  if (Number.isFinite(seconds)) {
    setHttpParam('timeoutSeconds', seconds);
  }
}

function onHttpSuccessStatusChange(e: Event) {
  const target = e.target;
  const text = (
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
      ? target.value
      : ''
  ).trim();
  if (!text) {
    setHttpParam('successStatus', '');
    return;
  }
  const statuses = text
    .split(/[,，\s]+/)
    .map((part) => Number(part))
    .filter((n) => Number.isFinite(n));
  if (statuses.length === 0) return;
  setHttpParam(
    'successStatus',
    statuses.length === 1 ? statuses[0] : statuses,
  );
}

watch(
  () => props.steps.map((s) => `${s.key}:${s.type}:${s.nextText}`).join('|'),
  () => syncToCanvas(),
  { immediate: true },
);
</script>

<template>
  <div class="flex h-[520px] gap-3">
    <!-- 画布 -->
    <div class="flex-1 rounded border border-gray-200 dark:border-gray-700">
      <VueFlow
        :nodes="nodes"
        :edges="edges"
        :default-viewport="{ zoom: 1 }"
        :min-zoom="0.3"
        :max-zoom="2"
        fit-view-on-init
      >
        <Background pattern-color="#aaa" :gap="16" />
        <Controls position="bottom-left" />
      </VueFlow>
    </div>

    <!-- 属性面板（宽面板 + 滚动，防溢出） -->
    <div
      v-if="selectedStep"
      class="w-96 max-h-[520px] overflow-y-auto rounded border border-gray-200 p-3 dark:border-gray-700"
    >
      <div class="mb-2 flex items-center justify-between">
        <span class="text-sm font-medium">节点属性</span>
        <a-button danger size="small" @click="removeStep(selectedStep.key)">
          删除节点
        </a-button>
      </div>
      <div class="space-y-2">
        <div>
          <div class="mb-1 text-xs text-gray-500">key</div>
          <a-input v-model:value="selectedStep.key" size="small" disabled />
        </div>
        <div>
          <div class="mb-1 text-xs text-gray-500">名称</div>
          <a-input v-model:value="selectedStep.name" size="small" />
        </div>
        <div>
          <div class="mb-1 text-xs text-gray-500">类型</div>
          <a-select
            :value="selectedStep.type"
            class="w-full"
            size="small"
            @change="onStepTypeChange"
          >
            <a-select-option
              v-for="t in stepTypeOptions"
              :key="t.value"
              :value="t.value"
            >
              {{ t.label }}
            </a-select-option>
          </a-select>
        </div>
        <div v-if="['approval', 'manual', 'notification'].includes(selectedStep.type)">
          <div class="mb-1 text-xs text-gray-500">办理角色</div>
          <a-select
            :value="selectedStep.config.assignee?.role"
            class="w-full"
            size="small"
            placeholder="选择角色"
            show-search
            :filter-option="(input: string, option?: { label?: string }) => option?.label?.toLowerCase().includes(input.toLowerCase()) ?? false"
            @change="onAssigneeRoleChange"
          >
            <a-select-option
              v-for="r in roleOptions"
              :key="r.value"
              :value="r.value"
              :label="r.label"
            >
              {{ r.label }}
            </a-select-option>
          </a-select>
        </div>
        <!-- 审批/人工节点：动态审批人（fromContext） -->
        <div v-if="['approval', 'manual'].includes(selectedStep.type)">
          <div class="mb-1 text-xs text-gray-500">动态办理人（可选）</div>
          <a-input
            v-model:value="selectedStep.config.fromContext"
            size="small"
            placeholder="context 中的用户名字段，如 risk_analysis.approver_username"
          />
          <div class="mt-1 text-xs text-gray-400">
            激活时从 context 按点路径取用户名，并入办理人（点路径不含花括号）
          </div>
        </div>
        <!-- 通知节点：模板选择 -->
        <div v-if="selectedStep.type === 'notification'">
          <div class="mb-1 text-xs text-gray-500">通知模板</div>
          <a-select
            :value="selectedStep.config.templateCode"
            class="w-full"
            size="small"
            placeholder="选择通知模板"
            show-search
            :filter-option="(input: string, option?: { label?: string }) => option?.label?.toLowerCase().includes(input.toLowerCase()) ?? false"
            @change="onTemplateCodeChange"
          >
            <a-select-option
              v-for="t in notifyTemplateOptions"
              :key="t.value"
              :value="t.value"
              :label="t.label"
            >
              {{ t.label }}
            </a-select-option>
          </a-select>
        </div>
        <!-- 通知节点：模板自定义参数（插值后做 {key} 占位符替换） -->
        <div v-if="selectedStep.type === 'notification'">
          <div class="mb-1 text-xs text-gray-500">
            模板参数 JSON
            <span class="text-blue-400" v-pre>（值可用 {{payload.x}} {{context.x}}）</span>
          </div>
          <a-textarea
            :rows="3"
            :value="JSON.stringify(selectedStep.config.params ?? {})"
            size="small"
            placeholder='{"ticketName":"{{payload.ecsName}}"}'
            @change="onParamsJsonChange"
          />
          <div class="mt-1 text-xs text-gray-400" v-pre>
            参数键对应模板里的 {key} 占位符，如 ticketName → {ticketName}
          </div>
        </div>
        <div v-if="selectedStep.type === 'auto'">
          <div class="mb-1 text-xs text-gray-500">自动动作</div>
          <a-select
            v-model:value="selectedStep.config.action"
            class="w-full"
            size="small"
          >
            <a-select-option
              v-for="a in autoActionOptions"
              :key="a.value"
              :value="a.value"
            >
              {{ a.label }}
            </a-select-option>
          </a-select>
        </div>
        <div v-if="selectedStep.type === 'auto'">
          <div class="mb-1 text-xs text-gray-500">
            参数 JSON
            <span class="text-blue-400" v-pre>（值可用 {{payload.x}} {{context.x}} {{steps.key.output.x}}，类型保留）</span>
          </div>
          <a-textarea
            :rows="3"
            :value="JSON.stringify(selectedStep.config.params ?? {})"
            size="small"
            placeholder='{"url":"https://api.example.com/host/{{payload.ecsName}}", "successStatus":[200,204]}'
            @change="onParamsJsonChange"
          />
        </div>
        <!-- HTTP 请求节点：params 形状与 http_request 动作一致，后端可直接复用 actions -->
        <template v-if="selectedStep.type === 'http'">
          <div class="flex gap-2">
            <div style="width: 110px">
              <div class="mb-1 text-xs text-gray-500">Method</div>
              <a-select
                :value="httpParams.method ?? 'GET'"
                class="w-full"
                size="small"
                @change="onHttpMethodChange"
              >
                <a-select-option v-for="m in HTTP_METHODS" :key="m" :value="m">
                  {{ m }}
                </a-select-option>
              </a-select>
            </div>
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">超时（秒）</div>
              <a-input-number
                :value="httpParams.timeoutSeconds ?? 30"
                :min="1"
                size="small"
                class="!w-full"
                @change="onHttpTimeoutChange"
              />
            </div>
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">
              URL
              <span class="text-blue-400" v-pre>（支持 {{payload.x}} {{context.x}}）</span>
            </div>
            <a-textarea
              :rows="2"
              :value="httpParams.url ?? ''"
              size="small"
              placeholder="https://api.example.com/host/{{payload.ecsName}}"
              @change="onHttpUrlChange"
            />
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">Headers JSON</div>
            <a-textarea
              :rows="2"
              :value="httpHeadersText"
              size="small"
              placeholder='{"Content-Type":"application/json"}'
              @change="onHttpHeadersChange"
            />
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">
              Body
              <span class="text-blue-400" v-pre>（支持 {{payload.x}} {{context.x}}）</span>
            </div>
            <a-textarea
              :rows="3"
              :value="httpBodyText"
              size="small"
              placeholder='{"name":"{{payload.ecsName}}"}'
              @change="onHttpBodyChange"
            />
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">成功状态码</div>
            <a-input
              :value="httpSuccessStatusText"
              size="small"
              placeholder="如 200 或 200,204，缺省 2xx"
              @change="onHttpSuccessStatusChange"
            />
          </div>
        </template>
        <!-- LLM 节点 -->
        <template v-if="selectedStep.type === 'llm'">
          <div>
            <div class="mb-1 text-xs text-gray-500">模型</div>
            <a-select
              :value="selectedStep.config.modelId"
              class="w-full"
              size="small"
              placeholder="选择 AI 模型"
              @change="(v: unknown) => (selectedStep!.config.modelId = v)"
            >
              <a-select-option v-for="m in modelOptions" :key="m.value" :value="m.value">
                {{ m.label }}
              </a-select-option>
            </a-select>
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">系统提示词</div>
            <a-textarea
              v-model:value="selectedStep.config.systemPrompt"
              :rows="3"
              size="small"
              placeholder="你是安全分析师..."
            />
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">
              用户提示词
              <span class="text-blue-400" v-pre>（可用 {{payload.x}} {{context.x}}）</span>
            </div>
            <a-textarea
              v-model:value="selectedStep.config.userPrompt"
              :rows="3"
              size="small"
              placeholder="分析 {{payload.ecsName}} 的风险"
            />
          </div>
          <div class="flex gap-2">
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">温度</div>
              <a-input-number
                v-model:value="selectedStep.config.temperature"
                :min="0" :max="2" :step="0.1"
                size="small" class="!w-full"
              />
            </div>
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">最大 Token</div>
              <a-input-number
                v-model:value="selectedStep.config.maxTokens"
                :min="100" :max="32000"
                size="small" class="!w-full"
              />
            </div>
          </div>
          <div class="flex gap-2">
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">输出格式</div>
              <a-select
                :value="selectedStep.config.outputFormat ?? 'text'"
                class="w-full" size="small"
                @change="(v: unknown) => (selectedStep!.config.outputFormat = v)"
              >
                <a-select-option value="text">文本</a-select-option>
                <a-select-option value="json">JSON 提取</a-select-option>
              </a-select>
            </div>
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">输出变量名</div>
              <a-input
                v-model:value="selectedStep.config.outputKey"
                size="small" placeholder="llm_output"
              />
            </div>
          </div>
        </template>
        <!-- 知识检索节点 -->
        <template v-if="selectedStep.type === 'knowledge'">
          <div>
            <div class="mb-1 text-xs text-gray-500">知识库</div>
            <a-select
              :value="selectedStep.config.knowledgeIds ?? []"
              mode="multiple"
              class="w-full"
              size="small"
              placeholder="选择知识库"
              @change="(v: unknown) => (selectedStep!.config.knowledgeIds = v)"
            >
              <a-select-option v-for="kb in knowledgeOptions" :key="kb.value" :value="kb.value">
                {{ kb.label }}
              </a-select-option>
            </a-select>
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">
              检索内容
              <span class="text-blue-400" v-pre>（支持 {{payload.x}}）</span>
            </div>
            <a-textarea
              v-model:value="selectedStep.config.query"
              :rows="2"
              size="small"
              placeholder="{{payload.resourceType}} {{payload.ecsName}}"
            />
          </div>
          <div class="flex gap-2">
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">Top K</div>
              <a-input-number
                v-model:value="selectedStep.config.topK"
                :min="1" :max="20"
                size="small" class="!w-full"
              />
            </div>
            <div class="flex-1">
              <div class="mb-1 text-xs text-gray-500">输出变量名</div>
              <a-input
                v-model:value="selectedStep.config.outputKey"
                size="small" placeholder="kb_context"
              />
            </div>
          </div>
        </template>
        <!-- Agent 节点：选择预配置的 Agent -->
        <template v-if="selectedStep.type === 'agent'">
          <div>
            <div class="mb-1 text-xs text-gray-500">Agent 预设</div>
            <a-select
              :value="selectedStep.config.agentPresetId"
              class="w-full"
              size="small"
              placeholder="选择已配置的 AI Agent"
              show-search
              :filter-option="(input: string, option?: { label?: string }) => option?.label?.toLowerCase().includes(input.toLowerCase()) ?? false"
              @change="(v: unknown) => (selectedStep!.config.agentPresetId = v)"
            >
              <a-select-option
                v-for="a in agentPresetOptions"
                :key="a.value"
                :value="a.value"
                :label="a.label"
              >
                {{ a.label }}
              </a-select-option>
            </a-select>
            <div class="mt-1 text-xs text-gray-400">
              在「AI 大模型 → AI Agent 管理」中配置模型/提示词/工具
            </div>
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">
              用户提示词
              <span class="text-blue-400" v-pre>（支持 {{payload.x}}）</span>
            </div>
            <a-textarea
              v-model:value="selectedStep.config.userPrompt"
              :rows="2"
              size="small"
              placeholder="工单：{{payload.ecsName}}"
            />
          </div>
          <div>
            <div class="mb-1 text-xs text-gray-500">输出变量名</div>
            <a-input
              v-model:value="selectedStep.config.outputKey"
              size="small" placeholder="agent_result"
            />
          </div>
        </template>
        <div>
          <div class="mb-1 text-xs text-gray-500">出口（JSON）</div>
          <a-textarea
            v-model:value="selectedStep.nextText"
            :rows="2"
            size="small"
            placeholder='[{"to":"s2"}] 或留空=线性'
          />
        </div>
      </div>
    </div>

    <!-- 未选中提示 -->
    <div
      v-else
      class="flex w-72 items-center justify-center rounded border border-dashed border-gray-300 text-sm text-gray-400 dark:border-gray-600"
    >
      双击节点编辑属性<br />拖拽连线创建出口<br />双击边删除出口
    </div>
  </div>

  <!-- 添加步骤按钮 -->
  <div class="mt-2 text-right">
    <a-button size="small" @click="addStep">+ 添加节点</a-button>
  </div>
</template>

<style>
/* Vue Flow 基础样式 */
@import '@vue-flow/core/dist/style.css';
@import '@vue-flow/core/dist/theme-default.css';
@import '@vue-flow/controls/dist/style.css';
</style>
