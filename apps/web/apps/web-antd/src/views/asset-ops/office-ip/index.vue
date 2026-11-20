<script lang="ts" setup>
/**
 * 办公网IP申报独立页（普通员工自服务入口，UI 与资源工单页同构）：
 * - 操作区：发起申报 + 关键字搜索 + 刷新
 * - 页签：全部申报 / 待我审批 / 待配置 / 待交付 / 已完成（带计数徽章）
 * - 富表格：申报人/部门/设备 MAC/申请 IP/接入区域等 payload 字段直出
 * - 详情弹窗：a-steps 生命周期步骤条 + a-descriptions 申报字段 + 步骤
 *   时间线（处理人/时间/备注留痕，同资源工单审批记录）
 * 待我审批 ← 我的待办（approval 步骤）；待配置/待交付 ← 实例当前步骤
 * （配置-分配IP / 交付-开通确认，步骤名与 0066 种子定义固定对应）。
 */
import { computed, onActivated, onMounted, reactive, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { getFlowInstance, getFlowInstancePage } from '#/api/asset-ops/flow';
import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import FlowActionModal from '../components/FlowActionModal.vue';
import { useFlowTicket } from '../composables/useFlowTicket';
import OfficeIpForm from './office-ip-form.vue';

const FLOW_NAME = '办公网IP申报流程';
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

/* ---------- 流程操作（审批/配置/交付）：状态机见 composables/useFlowTicket ----------
 * 实例行不携带 stepKey：审批动作从待办取，assign/deliver 由 composable
 * 提交时动态解析 active manual 步骤（旧实现直接取 row.stepKey 会打到
 * /step/undefined/complete）。 */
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
    t.type === 'approval' && String(t.title ?? '').includes('办公网IP申报'),
  getInstanceId: (row) => row.id,
  getRowTitle: (row) => row.title ?? '',
  onChanged: () => gridApi.query(),
  manualActions: {
    assign: {
      label: '完成配置',
      placeholder:
        '分配的 IP 与配置说明（如 192.168.1.101 / 交换机端口 G1/0/12）',
    },
    deliver: { label: '确认开通', placeholder: '开通确认说明' },
  },
});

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
  const [page] = await Promise.all([
      getFlowInstancePage({ pageNo: 1, pageSize: 100 }),
      // 待办独立拉取（内部 catch，失败不阻塞列表）
      loadFlowTodos(),
    ]);
    instances.value = (page?.list ?? []).map((i: any) => ({
      ...i,
      applicant: i.payload?.applicantName ?? i.starter,
      department: i.payload?.department ?? '',
      macAddress: i.payload?.macAddress ?? '',
      requestedIp: i.payload?.requestedIp || '自动分配',
      networkZone: i.payload?.networkZone ?? '',
      deviceType: i.payload?.deviceType ?? '',
      hostname: i.payload?.hostname ?? '',
    })).filter((i: any) => i.definitionName === FLOW_NAME);
}

const tabs = computed(() => [
  { count: instances.value.length, key: 'all', label: '全部申报' },
  { count: todos.value.length, key: 'approval', label: '待我审批' },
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
      { field: 'title', title: '申报', minWidth: 180 },
      { field: 'applicant', title: '申报人', width: 100, slots: { default: 'applicant' } },
      { field: 'department', title: '部门', width: 110 },
      { field: 'macAddress', title: '设备 MAC', width: 160, slots: { default: 'mac' } },
      { field: 'requestedIp', title: '申请 IP', width: 110 },
      { field: 'networkZone', title: '接入区域', width: 90 },
      { field: 'currentStepName', title: '当前步骤', width: 130, slots: { default: 'step' } },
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

onMounted(() => gridApi.query());
onActivated(() => gridApi.query());
</script>

<template>
  <Page auto-content-height>
    <div style="padding: 16px">
      <a-page-header
        title="办公网 IP 申报"
        sub-title="终端入网登记 · 审批 → 配置（分配IP）→ 交付（开通确认）"
        style="margin-bottom: 12px; padding: 0"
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

      <Grid table-title="办公网 IP 申报">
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
              @click="openFlowAction(row, 'assign')"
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

      <!-- 操作弹窗（审批 / 配置 / 交付） -->
      <FlowActionModal
        v-model:comment="flowAction.comment"
        v-model:open="flowAction.visible"
        :placeholder="actionPlaceholder(flowAction.mode)"
        :required="flowAction.mode === 'reject'"
        :title="`${actionLabel(flowAction.mode)}：${flowAction.title}`"
        @ok="submitFlowAction"
      />

      <!-- 详情：步骤条 + 申报字段 + 处理时间线 -->
      <a-modal
        v-model:open="detailVisible"
        :title="detail.instance ? `F${detail.instance.id} ${detail.instance.title}` : '申报详情'"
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
    </div>
  </Page>
</template>
