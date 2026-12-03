<script lang="ts" setup>
/**
 * 终端设备工单页（0101 由办公网IP申报页改版，普通员工自服务入口，
 * UI 与资源工单页同构）：
 * - 操作区：发起申报 + 关键字搜索 + 刷新
 * - 页签：全部申报 / 待我审批 / 待配置 / 待交付 / 已完成（带计数徽章）
 * - 富表格：申报人/部门/设备 MAC/申请 IP/接入区域等 payload 字段直出
 * - 详情弹窗：a-steps 生命周期步骤条 + a-descriptions 申报字段 + 步骤
 *   时间线（处理人/时间/备注留痕，同资源工单审批记录）
 * 待我审批 ← 我的待办（approval 步骤）；待配置/待交付 ← 实例当前步骤
 * （配置-分配IP / 交付-开通确认，步骤名与 0066 种子定义固定对应）。
 */
import { computed, onActivated, onMounted, reactive, ref } from 'vue';
import { useRoute, useRouter } from 'vue-router';

import { Page } from '@vben/common-ui';
import { handleTree } from '@vben/utils';

import { message } from 'ant-design-vue';

import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import {
  completeFlowStep,
  getFlowInstance,
  getFlowInstancePage,
  startFlowInstance,
} from '#/api/asset-ops/flow';
import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { updateIpAllocation } from '#/api/scan/vlan';
import { getDeptList } from '#/api/system/dept';
import { requestClient } from '#/api/request';
import FlowActionModal from '../components/FlowActionModal.vue';
import { resolveFlowDefinitionByName, useFlowTicket } from '../composables/useFlowTicket';
import OfficeIpForm from './office-ip-form.vue';

const FLOW_NAME = '办公网IP申报流程';
// 终端变更申请流程：终端页「工单」跳转过来在此页发起与跟踪（同页签）
const CHANGE_FLOW_NAME = '终端变更申请流程';
const STEP_ASSIGN = '配置-分配IP';
const STEP_DELIVER = '交付-开通确认';

const STATUS_MAP: Record<string, { color: string; label: string }> = {
  cancelled: { color: 'default', label: '已取消' },
  completed: { color: 'green', label: '已完成' },
  failed: { color: 'red', label: '已失败' },
  running: { color: 'blue', label: '进行中' },
};

const instances = ref<any[]>([]);
const activeTab = ref('all');

const applyVisible = ref(false);

/* ---------- 流程操作（审批/交付）：状态机见 composables/useFlowTicket ----------
 * 实例行不携带 stepKey：审批动作从待办取，deliver 由 composable 提交时
 * 动态解析 active manual 步骤；「完成配置」是专用弹窗（见下方 assign）。 */
const {
  actionLabel,
  actionPlaceholder,
  flowAction,
  flowTodos: todos,
  loadFlowTodos,
  openFlowAction,
  submitFlowAction,
} = useFlowTicket<any>({
  filterTodo: (t) =>
    t.type === 'approval' &&
    (String(t.title ?? '').includes('办公网IP申报') ||
      String(t.title ?? '').includes('终端变更')),
  getInstanceId: (row) => row.id,
  getRowTitle: (row) => row.title ?? '',
  onChanged: () => gridApi.query(),
  manualActions: {
    deliver: { label: '确认开通', placeholder: '开通确认说明' },
  },
});

/* ---------- 完成配置（0078）：预分配地址确认或改址 ----------
 * allocate_ip 自动步骤把分配结果落在 result.output；改址先调
 * ip-allocation/update（同网段校验 + 占用检查），再 complete 配置步骤。 */
const assignStageCache = new Map<number, any>();

async function loadAssignStageDetails(rows: any[]) {
  const targets = rows
    .filter((i) => i.currentStepName === STEP_ASSIGN && i.status === 'running')
    .slice(0, 50);
  await Promise.all(
    targets.map(async (row) => {
      try {
        assignStageCache.set(row.id, await readAssignStage(row.id));
        row.preallocatedIp =
          assignStageCache.get(row.id)?.ip ?? '';
      } catch {
        /* 详情失败不影响列表 */
      }
    }),
  );
}

async function readAssignStage(instanceId: number) {
  const data = await getFlowInstance(instanceId);
  const allocate = (data.steps ?? []).find(
    (s: any) => s.stepKey === 'allocate_ip' && s.status === 'done',
  );
  const output = allocate?.result?.output ?? {};
  const manual = (data.steps ?? []).find(
    (s: any) => s.status === 'active' && s.type === 'manual',
  );
  return {
    allocationId: output.allocationId ?? 0,
    cidr: output.cidr ?? '',
    gateway: output.gateway ?? '',
    ip: output.ipAddress ?? '',
    stepKey: manual?.stepKey ?? '',
  };
}

const assign = reactive({
  allocationId: 0,
  cidr: '',
  comment: '',
  gateway: '',
  instanceId: 0,
  ip: '',
  loading: false,
  originalIp: '',
  stepKey: '',
  title: '',
  visible: false,
});

async function openAssign(row: any) {
  let detail = assignStageCache.get(row.id);
  if (!detail?.stepKey) {
    try {
      detail = await readAssignStage(row.id);
      assignStageCache.set(row.id, detail);
    } catch {
      message.error('详情加载失败');
      return;
    }
  }
  if (!detail.stepKey) {
    message.error('未找到待办理的配置步骤');
    return;
  }
  Object.assign(assign, {
    allocationId: detail.allocationId ?? 0,
    cidr: detail.cidr ?? '',
    comment: '',
    gateway: detail.gateway ?? '',
    instanceId: row.id,
    ip: detail.ip ?? '',
    loading: false,
    originalIp: detail.ip ?? '',
    stepKey: detail.stepKey,
    title: row.title ?? '',
    visible: true,
  });
}

async function submitAssign() {
  const ip = assign.ip.trim();
  if (!/^(\d{1,3}\.){3}\d{1,3}$/.test(ip)) {
    message.error('分配 IP 格式无效');
    return;
  }
  assign.loading = true;
  try {
    if (assign.allocationId && ip !== assign.originalIp) {
      await updateIpAllocation(assign.allocationId, ip);
    }
    await completeFlowStep(assign.instanceId, assign.stepKey, {
      comment: assign.comment.trim(),
      result: { ipAddress: ip, portNote: assign.comment.trim() },
    });
    message.success('配置已完成');
    assign.visible = false;
    gridApi.query();
  } catch (error: any) {
    message.error(error?.message ?? '配置提交失败');
  } finally {
    assign.loading = false;
  }
}

/** 行归一：待办行与实例行统一字段（payload 直出申报明细）。 */
function todoRow(t: any) {
  const payload = t.payload ?? {};
  return {
    applicant: payload.applicantName ?? '',
    currentStepName: t.stepName,
    department: payload.department ?? '',
    deviceType: payload.deviceType ?? '',
    hostname: payload.hostname ?? '',
    id: t.instanceId,
    macAddress: payload.macAddress ?? '',
    networkZone: payload.networkZone ?? '',
    payload,
    requestedIp: payload.requestedIp || '自动分配',
    starter: '',
    status: 'running',
    stepKey: t.stepKey,
    title: t.title,
    todoType: t.type,
  };
}

async function load() {
  const [page, changePage] = await Promise.all([
      // 办公网IP申报 + 终端变更申请（终端页「工单」跳来的变更单）两类实例
      getFlowInstancePage({ pageNo: 1, pageSize: 100, definitionName: FLOW_NAME }),
      getFlowInstancePage({ pageNo: 1, pageSize: 100, definitionName: CHANGE_FLOW_NAME }),
      // 待办独立拉取（内部 catch，失败不阻塞列表）
      loadFlowTodos(),
    ]);
    instances.value = [
      ...(page?.list ?? []),
      ...(changePage?.list ?? []),
    ].map((i: any) => ({
      ...i,
      applicant: i.payload?.applicantName ?? i.starter,
      department: i.payload?.department ?? '',
      macAddress: i.payload?.macAddress ?? '',
      requestedIp: i.payload?.newIpAddress || i.payload?.requestedIp || '-',
      networkZone: i.payload?.networkZone ?? '',
      deviceType: i.payload?.deviceType ?? '',
      hostname: i.payload?.hostname ?? '',
      preallocatedIp: '',
    }));
    // 待配置行回填预分配 IP（allocate_ip 自动步骤的输出）。
    await loadAssignStageDetails(instances.value);
}

const tabs = computed(() => [
  { count: instances.value.length, key: 'all', label: '全部工单' },
  { count: todos.value.length, key: 'approval', label: '待我审批' },
  {
    count: instances.value.filter(
      (i) => i.definitionName === CHANGE_FLOW_NAME,
    ).length,
    key: 'terminal',
    label: '终端变更',
  },
  {
    count: instances.value.filter((i) => i.currentStepName === STEP_ASSIGN)
      .length,
    key: 'assign',
    label: '待配置',
  },
  {
    count: instances.value.filter((i) => i.currentStepName === STEP_DELIVER)
      .length,
    key: 'deliver',
    label: '待交付',
  },
  {
    count: instances.value.filter((i) => i.status !== 'running').length,
    key: 'done',
    label: '已完成',
  },
]);

const tabRows = computed(() => {
  switch (activeTab.value) {
    case 'approval': {
      return todos.value.map(todoRow);
    }
    case 'terminal': {
      return instances.value.filter(
        (i) => i.definitionName === CHANGE_FLOW_NAME,
      );
    }
    case 'assign': {
      return instances.value.filter(
        (i) => i.currentStepName === STEP_ASSIGN && i.status === 'running',
      );
    }
    case 'deliver': {
      return instances.value.filter(
        (i) => i.currentStepName === STEP_DELIVER && i.status === 'running',
      );
    }
    case 'done': {
      return instances.value.filter((i) => i.status !== 'running');
    }
    default: {
      return instances.value;
    }
  }
});

/* ---------- 表格（数据 = 页签行 + 本地关键字过滤 + 切片分页） ---------- */
async function queryRows(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, any>,
) {
  // 每次查询都重拉数据（实例 + 待办），工具栏刷新/搜索/页签切换同源。
  await load();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const rows = tabRows.value.filter((row: any) =>
    keyword
      ? [row.title, row.applicant, row.department, row.macAddress, row.status]
          .filter(Boolean)
          .some((value) => String(value).toLowerCase().includes(keyword))
      : true,
  );
  const start = (page.currentPage - 1) * page.pageSize;
  return {
    list: rows.slice(start, start + page.pageSize),
    total: rows.length,
  };
}

const [Grid, gridApi] = useVbenVxeGrid({
  formOptions: {
    schema: [
      {
        component: 'Input',
        componentProps: {
          allowClear: true,
          placeholder: '搜索申报、申请人、部门或 MAC',
        },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'checkbox', width: 40 },
      { type: 'seq', width: 50, title: '序号' },
      { field: 'title', title: '工单', minWidth: 180 },
      { field: 'applicant', title: '申报人', width: 100, slots: { default: 'applicant' } },
      { field: 'department', title: '部门', minWidth: 110 },
      { field: 'macAddress', title: '设备 MAC', minWidth: 160, slots: { default: 'mac' } },
      { field: 'requestedIp', title: '申请 IP', minWidth: 110 },
      { field: 'preallocatedIp', title: '预分配 IP', minWidth: 120, slots: { default: 'preallocated' } },
      { field: 'networkZone', title: '接入区域', width: 90 },
      { field: 'currentStepName', title: '当前步骤', minWidth: 130, slots: { default: 'step' } },
      { field: 'status', title: '状态', width: 85, slots: { default: 'status' } },
      { field: 'start_time', title: '发起时间', width: 165, slots: { default: 'startTime' } },
      {
        field: 'action',
        title: '操作',
        width: 200,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryRows } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<any>,
  gridEvents: {},
});


/* ---------- 详情弹窗（步骤条 + 字段 + 时间线，同资源工单审批详情） ---------- */
const detailVisible = ref(false);
const detail = reactive<{
  instance: null | any;
  steps: any[];
}>({ instance: null, steps: [] });

async function openDetail(row: any) {
  try {
    const data = await getFlowInstance(row.id);
    detail.instance = data.instance;
    detail.steps = data.steps ?? [];
    detailVisible.value = true;
  } catch {
    message.error('详情加载失败');
  }
}

/** 生命周期步骤条：提交→审批→配置→交付→完成（failed 终态红）。 */
const stepIndex = computed(() => {
  const i = detail.instance;
  if (!i) return 0;
  if (i.status === 'completed') return 4;
  if (i.status === 'failed') return 1;
  switch (i.currentStepName) {
    case '部门主管审批': return 1;
    case STEP_ASSIGN: return 2;
    case STEP_DELIVER: return 3;
    default: return 1;
  }
});

onMounted(async () => {
  await load();
  await handleRoutePrefill();
});
onActivated(() => gridApi.query());

/* ---------- 终端变更（终端页「工单」跳转过来）：预填目标终端，提交走
 * 终端变更申请流程；提交后在本页「终端变更」页签跟踪审批进度 ---------- */
const route = useRoute();
const router = useRouter();
const changeVisible = ref(false);
const changeSubmitting = ref(false);
const changeTarget = ref<any>(null);
const changeForm = reactive({
  operation: 'update' as 'retire' | 'update',
  newApplicantName: '',
  newDeptId: undefined as number | undefined,
  newIpAddress: '',
  newAccessPeriod: '',
  supervisorUsername: '',
  reason: '',
});
const deptTree = ref<any[]>([]);
async function loadDeptTree() {
  try {
    deptTree.value = handleTree(await getDeptList());
  } catch {
    deptTree.value = [];
  }
}

async function handleRoutePrefill() {
  if (route.query.source !== 'terminal-change') return;
  const mac = String(route.query.mac ?? '').toUpperCase();
  if (!mac) return;
  await loadDeptTree();
  const terminals = await requestClient.get<any[]>('/infra/terminal/list');
  const terminal = terminals.find((item) => item.macAddress === mac) ?? {
    macAddress: mac,
  };
  changeTarget.value = terminal;
  changeForm.newDeptId = terminal.deptId ?? undefined;
  changeVisible.value = true;
  // 清掉查询参数，刷新后不会重复弹窗
  router.replace({ query: {} });
}

async function submitChange() {
  const terminal = changeTarget.value;
  if (!terminal?.macAddress) return;
  if (!changeForm.supervisorUsername.trim()) {
    message.error('部门主管账号为必填项（动态审批人）');
    return;
  }
  const definitionId = await resolveFlowDefinitionByName(CHANGE_FLOW_NAME);
  if (!definitionId) return;
  changeSubmitting.value = true;
  try {
    await startFlowInstance({
      definitionId,
      title: `终端变更 ${terminal.macAddress}`,
      payload: {
        supervisorUsername: changeForm.supervisorUsername.trim(),
        macAddress: terminal.macAddress,
        operation: changeForm.operation,
        newApplicantName: changeForm.newApplicantName.trim(),
        newDeptId: changeForm.newDeptId,
        newIpAddress: changeForm.newIpAddress.trim(),
        newAccessPeriod: changeForm.newAccessPeriod.trim(),
        reason: changeForm.reason.trim(),
      },
    });
    message.success('变更申请已提交，等待部门主管审批');
    changeVisible.value = false;
    gridApi.query();
  } catch (error: any) {
    message.error(error?.message ?? '提交失败');
  } finally {
    changeSubmitting.value = false;
  }
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header
      title="终端设备工单"
      sub-title="终端入网登记 · 审批 → 配置（分配IP）→ 交付（开通确认）"
      style="padding: 0; margin-bottom: 16px"
    />
      <a-tabs v-model:active-key="activeTab" @change="gridApi.query()">
        <a-tab-pane v-for="tab in tabs" :key="tab.key">
          <template #tab>
            {{ tab.label }}
            <a-badge
              :count="tab.count"
              :number-style="{ backgroundColor: '#8c8c8c' }"
              style="margin-left: 4px"
            />
          </template>
        </a-tab-pane>
      </a-tabs>

      <Grid table-title="终端设备工单">
        <template #toolbar-tools>
          <TableAction
            :actions="[
              {
                label: '发起申报',
                type: 'primary',
                icon: ACTION_ICON.ADD,
                auth: ['infra:flow-instance:start'],
                onClick: () => (applyVisible = true),
              },
            ]"
          />
        </template>
        <template #applicant="{ row }">
          {{ row.applicant || row.starter || '-' }}
        </template>
        <template #mac="{ row }">
          <a-typography-text
            :copyable="!!row.macAddress"
            style="font-family: monospace"
          >
            {{ row.macAddress || '-' }}
          </a-typography-text>
        </template>
        <template #preallocated="{ row }">
          <span v-if="row.preallocatedIp" style="font-family: monospace">
            {{ row.preallocatedIp }}
          </span>
          <span v-else>-</span>
        </template>
        <template #step="{ row }">
          <a-tag v-if="row.currentStepName" color="processing">
            {{ row.currentStepName }}
          </a-tag>
          <span v-else>-</span>
        </template>
        <template #status="{ row }">
          <a-tag :color="STATUS_MAP[row.status]?.color || 'default'">
            {{ STATUS_MAP[row.status]?.label || row.status }}
          </a-tag>
        </template>
        <template #startTime="{ row }">
          {{ String(row.start_time ?? '').slice(0, 19) }}
        </template>
        <template #action="{ row }">
          <a-space :size="4" wrap>
            <a-button size="small" @click="openDetail(row)">详情</a-button>
            <template v-if="activeTab === 'approval'">
              <a-button danger size="small" @click="openFlowAction(row, 'reject')">
                拒绝
              </a-button>
              <a-button size="small" type="primary" @click="openFlowAction(row, 'approve')">
                通过
              </a-button>
            </template>
            <a-button
              v-else-if="activeTab === 'assign'"
              size="small"
              type="primary"
              @click="openAssign(row)"
            >
              完成配置
            </a-button>
            <a-button
              v-else-if="activeTab === 'deliver'"
              size="small"
              type="primary"
              @click="openFlowAction(row, 'deliver')"
            >
              确认开通
            </a-button>
          </a-space>
        </template>
      </Grid>

      <!-- 发起申报 -->
      <a-modal
        v-model:open="applyVisible"
        title="办公网 IP 申报"
        :footer="null"
        width="760px"
      >
        <OfficeIpForm @submitted="applyVisible = false; gridApi.query()" />
      </a-modal>

      <!-- 操作弹窗（审批 / 交付） -->
      <FlowActionModal
        v-model:comment="flowAction.comment"
        v-model:open="flowAction.visible"
        :placeholder="actionPlaceholder(flowAction.mode)"
        :required="flowAction.mode === 'reject'"
        :title="`${actionLabel(flowAction.mode)}：${flowAction.title}`"
        @ok="submitFlowAction"
      />

      <!-- 完成配置弹窗：预分配地址确认 / 改址（同网段校验在后端） -->
      <a-modal
        v-model:open="assign.visible"
        :confirm-loading="assign.loading"
        :title="`完成配置：${assign.title}`"
        width="560px"
        @ok="submitAssign"
      >
        <a-form layout="vertical">
          <a-form-item
            label="分配 IP"
            required
            :extra="
              assign.cidr
                ? `系统预分配（网段 ${assign.cidr}${assign.gateway ? `，网关 ${assign.gateway} 已保留` : ''}）；可改为同网段其他空闲地址`
                : '系统预分配地址，可改为同网段其他空闲地址'
            "
          >
            <a-input v-model:value="assign.ip" placeholder="192.168.1.101" />
          </a-form-item>
          <a-form-item label="端口/配置说明">
            <a-textarea
              v-model:value="assign.comment"
              :rows="2"
              placeholder="如交换机端口 G1/0/12"
            />
          </a-form-item>
        </a-form>
      </a-modal>

      <!-- 详情：步骤条 + 申报字段 + 处理时间线 -->
      <a-modal
        v-model:open="detailVisible"
        :title="detail.instance ? `F${detail.instance.id} ${detail.instance.title}` : '工单详情'"
        width="760px"
        :footer="null"
      >
        <template v-if="detail.instance">
          <a-steps :current="stepIndex" size="small" style="margin-bottom: 24px">
            <a-step title="提交申请" />
            <a-step title="部门主管审批" />
            <a-step title="配置（分配IP）" />
            <a-step title="交付（开通确认）" />
            <a-step title="完成" />
          </a-steps>
          <a-descriptions bordered size="small" :column="2">
            <a-descriptions-item label="申报人">
              {{ detail.instance.payload?.applicantName || detail.instance.starter }}
            </a-descriptions-item>
            <a-descriptions-item label="部门">
              {{ detail.instance.payload?.department || '-' }}
            </a-descriptions-item>
            <a-descriptions-item label="设备 MAC" span="2">
              <span style="font-family: monospace">
                {{ detail.instance.payload?.macAddress || '-' }}
              </span>
            </a-descriptions-item>
            <a-descriptions-item label="设备类型">
              {{ detail.instance.payload?.deviceType || '-' }}
            </a-descriptions-item>
            <a-descriptions-item label="主机名">
              {{ detail.instance.payload?.hostname || '-' }}
            </a-descriptions-item>
            <a-descriptions-item label="申请 IP">
              {{ detail.instance.payload?.requestedIp || '自动分配' }}
            </a-descriptions-item>
            <a-descriptions-item label="接入区域">
              {{ detail.instance.payload?.networkZone || '-' }}
            </a-descriptions-item>
            <a-descriptions-item label="使用期限">
              {{ detail.instance.payload?.accessPeriod || '-' }}
            </a-descriptions-item>
            <a-descriptions-item label="联系电话">
              {{ detail.instance.payload?.phone || '-' }}
            </a-descriptions-item>
            <a-descriptions-item label="用途说明" span="2">
              {{ detail.instance.payload?.reason || '-' }}
            </a-descriptions-item>
          </a-descriptions>
          <a-divider orientation="left">处理记录</a-divider>
          <a-timeline>
            <a-timeline-item
              v-for="step in detail.steps"
              :key="step.id"
              :color="
                step.status === 'done'
                  ? 'green'
                  : step.status === 'failed'
                    ? 'red'
                    : step.status === 'active'
                      ? 'blue'
                      : 'gray'
              "
            >
              <div class="flex items-center justify-between">
                <div>
                  <span class="font-medium">{{ step.name }}</span>
                  <span class="ml-2 text-xs text-gray-400">{{ step.status }}</span>
                  <div v-if="step.operator" class="text-xs text-gray-500">
                    {{ step.operator }}
                    <template v-if="step.finishedAt">
                      ｜ {{ String(step.finishedAt).slice(0, 19) }}
                    </template>
                    <template v-if="step.comment">｜ {{ step.comment }}</template>
                  </div>
                  <div v-if="step.result?.lastError" class="text-xs text-red-500">
                    {{ step.result.lastError }}
                  </div>
                </div>
              </div>
            </a-timeline-item>
          </a-timeline>
        </template>
      </a-modal>

    <!-- 终端变更申请（终端页「工单」跳转过来，预填目标终端） -->
    <a-modal
      v-model:open="changeVisible"
      title="终端变更申请"
      :confirm-loading="changeSubmitting"
      width="640px"
      @ok="submitChange"
    >
      <div class="mb-3 text-xs text-gray-400">
        目标终端：{{ changeTarget?.macAddress }}（{{ changeTarget?.hostname || '-' }}，
        当前使用人 {{ changeTarget?.applicantName || '-' }}）；申请人为当前登录人（部门自动带出），提交后由部门主管审批，通过后自动更新台账。
      </div>
      <a-form layout="vertical">
        <a-row :gutter="16">
          <a-col :span="8">
            <a-form-item label="变更类型" required>
              <a-select v-model:value="changeForm.operation">
                <a-select-option value="retire">退役（停用）</a-select-option>
                <a-select-option value="update">信息更新（换人/换IP/换部门）</a-select-option>
              </a-select>
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="部门主管账号" required>
              <a-input v-model:value="changeForm.supervisorUsername" />
            </a-form-item>
          </a-col>
          <template v-if="changeForm.operation === 'update'">
            <a-col :span="8">
              <a-form-item label="新使用人">
                <a-input v-model:value="changeForm.newApplicantName" placeholder="留空不变" />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="新部门" extra="树中选中即绝对部门（同名部门在不同公司下是不同节点）">
                <a-tree-select
                  v-model:value="changeForm.newDeptId"
                  :tree-data="deptTree"
                  :field-names="{ children: 'children', label: 'name', value: 'id' }"
                  allow-clear
                  placeholder="留空不变"
                  tree-default-expand-all
                  tree-line
                />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="新 IP">
                <a-input v-model:value="changeForm.newIpAddress" placeholder="留空不变" />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="新使用期限">
                <a-input v-model:value="changeForm.newAccessPeriod" placeholder="留空不变" />
              </a-form-item>
            </a-col>
          </template>
          <a-col :span="24">
            <a-form-item label="变更原因">
              <a-textarea v-model:value="changeForm.reason" :rows="2" />
            </a-form-item>
          </a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Page>
</template>
