<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanTaskApi } from '#/api/scan/task';

import { onActivated, onMounted, onUnmounted, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  cancelTask,
  createTask,
  deleteTask,
  deleteTaskList,
  getTaskList,
  retryTask,
} from '#/api/scan/task';

type Task = ScanTaskApi.ScanTask;

// 扫描任务后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
const visibleTasks = ref<Task[]>([]);
async function queryTasks(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = await getTaskList();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((row) =>
        `${row.name} ${row.target}`.toLowerCase().includes(keyword),
      )
    : all;
  visibleTasks.value = filtered; // 供 3s 轮询判断是否有进行中的任务
  const start = (page.currentPage - 1) * page.pageSize;
  return {
    list: filtered.slice(start, start + page.pageSize),
    total: filtered.length,
  };
}

const [Grid, gridApi] = useVbenVxeGrid({
  formOptions: {
    schema: [
      {
        component: 'Input',
        componentProps: { allowClear: true, placeholder: '搜索任务或目标' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'checkbox', width: 40 },
      { type: 'seq', title: '序号', width: 50 },
      { field: 'name', title: '名称', minWidth: 180 },
      { field: 'target', title: '目标', minWidth: 180 },
      { field: 'status', title: '状态', width: 105, slots: { default: 'status' } },
      { field: 'portPolicy', title: '策略', width: 80 },
      {
        field: 'attemptCount',
        title: '尝试',
        width: 70,
        slots: { default: 'attempts' },
      },
      { field: 'foundAssets', title: '资产', width: 60 },
      { field: 'foundRisks', title: '风险', width: 60 },
      { field: 'startTime', title: '时间', width: 160 },
      {
        field: 'action',
        title: '操作',
        width: 170,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    pagerConfig: { pageSize: 15 },
    proxyConfig: { ajax: { query: queryTasks } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Task>,
  gridEvents: {
    checkboxAll: handleRowCheckboxChange,
    checkboxChange: handleRowCheckboxChange,
  },
});

/* ---------- 批量删除：勾选行 + 工具栏按钮（权限同单行删除） ---------- */
const checkedIds = ref<string[]>([]);
function handleRowCheckboxChange({
  records,
}: {
  records: Task[];
}) {
  checkedIds.value = records.map((row) => row.id).filter((id) => !!id);
}
async function handleDeleteBatch() {
  if (checkedIds.value.length === 0) return;
  await deleteTaskList(checkedIds.value);
  message.success('已删除');
  checkedIds.value = [];
  gridApi.query();
}

// keep-alive 标签页切回时刷新列表
onActivated(() => {
  gridApi.query();
});

// 有排队/进行中的任务时每 3s 自动刷新
let refreshTimer: number | undefined;
onMounted(() => {
  refreshTimer = window.setInterval(() => {
    if (
      visibleTasks.value.some((task) =>
        ['queued', 'retrying', 'running'].includes(task.status),
      )
    ) {
      gridApi.query();
    }
  }, 3000);
});
onUnmounted(() => {
  if (refreshTimer) window.clearInterval(refreshTimer);
});

/* ---------- 行操作 ---------- */
async function handleCancel(row: Task) {
  await cancelTask(row.id);
  message.success('已请求取消任务');
  gridApi.query();
}
async function handleRetry(row: Task) {
  await retryTask(row.id);
  message.success('任务已重新排队');
  gridApi.query();
}
async function handleDelete(row: Task) {
  try {
    await deleteTask(row.id);
    message.success('删除成功');
    gridApi.query();
  } catch {
    message.error('删除失败');
  }
}

/* ---------- 新建任务弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
function defaultTaskForm(): Task {
  return {
    attemptCount: 0,
    cancelRequested: false,
    completedTargets: 0,
    createTime: '',
    domainBrute: false,
    foundAssets: 0,
    foundRisks: 0,
    id: '',
    maxAttempts: 3,
    name: '',
    nextAttemptAt: '',
    osDetection: false,
    portPolicy: 'COMMON',
    scanPorts: [],
    serviceDetection: true,
    siteIdentify: false,
    startTime: '',
    status: 'pending',
    target: '',
    taskKind: 'scan',
    timeoutSeconds: 300,
    totalTargets: 0,
    updateTime: '',
  };
}
const form = ref<Task>(defaultTaskForm());

function openCreate() {
  form.value = defaultTaskForm();
  modalVisible.value = true;
}

async function handleSubmit() {
  try {
    await createTask(form.value);
    message.success('创建成功');
    modalVisible.value = false;
    gridApi.query();
  } catch {
    message.error('保存失败');
  }
}

const statusColor: Record<string, string> = {
  cancelled: 'default',
  completed: 'green',
  failed: 'red',
  pending: 'default',
  queued: 'blue',
  retrying: 'orange',
  running: 'processing',
};
const statusLabel: Record<string, string> = {
  cancelled: '已取消',
  completed: '已完成',
  failed: '失败',
  pending: '待执行',
  queued: '排队中',
  retrying: '等待重试',
  running: '运行中',
};
</script>

<template>
  <Page auto-content-height>
    <Grid table-title="扫描任务">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '创建扫描任务',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:task:create'],
              onClick: openCreate,
            },
            {
              label: '批量删除',
              type: 'primary',
              danger: true,
              icon: ACTION_ICON.DELETE,
              disabled: checkedIds.length === 0,
              auth: ['infra:task:delete'],
              popConfirm: {
                title: `确认删除选中的 ${checkedIds.length} 个任务?`,
                confirm: handleDeleteBatch,
              },
            },
          ]"
        />
      </template>
      <template #status="{ row }">
        <a-tooltip :title="row.errorMessage">
          <a-badge
            :status="
              row.status === 'running'
                ? 'processing'
                : row.status === 'completed'
                  ? 'success'
                  : row.status === 'failed'
                    ? 'error'
                    : 'default'
            "
          />
          <a-tag :color="statusColor[row.status]" style="margin-left: 4px">
            {{ statusLabel[row.status] || row.status }}
          </a-tag>
        </a-tooltip>
      </template>
      <template #attempts="{ row }">
        {{ row.attemptCount || 0 }}/{{ row.maxAttempts || 3 }}
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '取消',
              type: 'link',
              ifShow: ['queued', 'retrying', 'running'].includes(row.status),
              auth: ['infra:task:execute'],
              popConfirm: {
                title: '确认取消任务?',
                confirm: handleCancel.bind(null, row),
              },
            },
            {
              label: '重试',
              type: 'link',
              ifShow: ['failed', 'cancelled'].includes(row.status),
              auth: ['infra:task:execute'],
              onClick: handleRetry.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:task:delete'],
              popConfirm: {
                title: '确认删除?',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal
      v-model:open="modalVisible"
      title="新建扫描任务"
      width="500px"
      @ok="handleSubmit"
    >
      <a-form layout="vertical">
        <a-form-item label="任务名称" required><a-input v-model:value="form.name" placeholder="例如：核心网段扫描" /></a-form-item>
        <a-form-item label="目标" required extra="每个任务最多 64 个明确 IP，使用逗号、分号或空格分隔"><a-textarea v-model:value="form.target" placeholder="192.168.1.10, 10.0.0.20" :rows="2" /></a-form-item>
        <a-row :gutter="16">
          <a-col :span="12"><a-form-item label="端口策略"><a-select v-model:value="form.portPolicy"><a-select-option value="COMMON">常用端口</a-select-option><a-select-option value="TOP1000">1-1000 + 常用高端口</a-select-option><a-select-option value="ALL">全端口</a-select-option></a-select></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="服务识别"><a-switch v-model:checked="form.serviceDetection" /></a-form-item></a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Page>
</template>
