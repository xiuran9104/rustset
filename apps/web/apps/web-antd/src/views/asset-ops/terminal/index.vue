<script lang="ts" setup>
/**
 * 终端设备台账（资产中心）：办公网IP申报交付后由流程 register_terminal
 * 动作自动入账（MAC/人员/分配IP/部门），左树按部门（含子树）筛选（0081）。
 */
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { SystemDeptApi } from '#/api/system/dept';

import { computed, onActivated, reactive, ref } from 'vue';

import { Page } from '@vben/common-ui';
import { downloadFileFromBlobPart, handleTree } from '@vben/utils';

import { Card, message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  deleteTerminalList,
  exportTerminal,
  importTerminal,
  importTerminalTemplate,
} from '#/api/scan/terminal';
import { getDeptList } from '#/api/system/dept';
import { router } from '#/router';
import { requestClient } from '#/api/request';
import { DeptTreeSelect } from '#/views/system/dept/components';
import ExcelImportModal from '../components/ExcelImportModal.vue';
import IpSegmentConfigModal from '../components/IpSegmentConfigModal.vue';
import { useDeptTreeFilter } from '../composables/useDeptTreeFilter';

interface Terminal {
  accessPeriod?: string;
  applicantName?: string;
  createTime?: string;
  department?: string;
  deptId?: number;
  deviceType?: string;
  employeeId?: string;
  hostname?: string;
  id: number;
  ipAddress?: string;
  macAddress: string;
  networkZone?: string;
  phone?: string;
  reason?: string;
  status: string;
}

const activeTab = ref('active');
const tabs = [
  { key: 'active', label: '在用' },
  { key: 'unregistered', label: '未申报' },
  { key: 'retired', label: '已退役' },
  { key: 'all', label: '全部' },
];
const statusLabel: Record<string, string> = {
  active: '在用',
  unregistered: '未申报',
  retired: '已退役',
};

/* ---------- 部门树筛选（0081，同用户管理交互：本部门 + 子孙） ---------- */
const {
  getDeptPath,
  matchesDept,
  selectDept,
  selectUnassigned,
  unassignedOnly,
} = useDeptTreeFilter();
async function handleDeptSelect(dept?: SystemDeptApi.Dept) {
  await selectDept(dept);
  gridApi.query();
}

/* ---------- Excel 导入导出（MAC upsert；分配 IP 导入不触碰） ---------- */
const importVisible = ref(false);

async function handleExport() {
  const data = await exportTerminal();
  downloadFileFromBlobPart({ fileName: '终端设备.xlsx', source: data });
}

// terminal/page 为分页接口但无服务端过滤参数：沿用 pageSize 上限 200 拉取
// 后本地过滤（部门子树 + 状态 + 关键字）+ 切片分页，行为与迁移前一致。
async function queryTerminals(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, any>,
) {
  const result = await requestClient.get('/infra/terminal/page', {
    params: { pageNo: 1, pageSize: 200 },
  });
  const all = ((result as any)?.list ?? []) as Terminal[];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = all.filter((row) => {
    if (!matchesDept(row, 'deptId')) {
      return false;
    }
    if (activeTab.value !== 'all' && row.status !== activeTab.value) {
      return false;
    }
    if (!keyword) return true;
    return [
      row.macAddress,
      row.hostname,
      row.ipAddress,
      row.applicantName,
      row.department,
    ]
      .filter(Boolean)
      .some((value) => String(value).toLowerCase().includes(keyword));
  });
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
        componentProps: {
          allowClear: true,
          placeholder: '搜索 MAC、主机名、IP、使用人或部门',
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
      { field: 'macAddress', title: 'MAC 地址', width: 170, slots: { default: 'mac' } },
      { field: 'hostname', title: '主机名', width: 130 },
      { field: 'deviceType', title: '设备类型', width: 90 },
      { field: 'ipAddress', title: '分配 IP', width: 120 },
      { field: 'networkZone', title: '接入区域', width: 90 },
      { field: 'accessPeriod', title: '使用期限', width: 90 },
      { field: 'applicantName', title: '使用人', width: 90 },
      { field: 'department', title: '部门', width: 130, slots: { default: 'department' } },
      { field: 'employeeId', title: '工号', width: 90 },
      { field: 'status', title: '状态', width: 85, slots: { default: 'status' } },
      { field: 'createTime', title: '入账时间', width: 170, slots: { default: 'createTime' } },
      { field: 'reason', title: '用途', minWidth: 140 },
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
    proxyConfig: { ajax: { query: queryTerminals } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Terminal>,
  gridEvents: {
    checkboxAll: handleRowCheckboxChange,
    checkboxChange: handleRowCheckboxChange,
  },
});

/* ---------- 批量删除：勾选行 + 工具栏按钮（权限同单行删除） ---------- */
const checkedIds = ref<number[]>([]);
function handleRowCheckboxChange({
  records,
}: {
  records: any[];
}) {
  checkedIds.value = records.map((row) => row.id).filter((id) => !!id);
}
async function handleDeleteBatch() {
  if (checkedIds.value.length === 0) return;
  await deleteTerminalList(checkedIds.value);
  message.success('已删除');
  checkedIds.value = [];
  gridApi.query();
}

onActivated(() => {
  gridApi.query();
});

/* ---------- 工单（和云资产一致）：跳资源工单页预填变更工单 ---------- */
function openTicket(record: any) {
  router.push({
    path: '/ops-center/terminal',
    query: { mac: record.macAddress, source: 'terminal-change' },
  });
}

/* ---------- 部门树（编辑表单的部门选择：id 即绝对部门，0082） ---------- */
const deptTree = ref<any[]>([]);
const deptFlat = ref<any[]>([]);
async function loadDeptTree() {
  try {
    const list = await getDeptList();
    deptFlat.value = list as any[];
    deptTree.value = handleTree(list);
  } catch {
    deptFlat.value = [];
    deptTree.value = [];
  }
}

loadDeptTree();

/* ---------- 编辑（低风险字段直改）/ 删除（误入账清理） ---------- */
const editVisible = ref(false);
const editForm = reactive({
  accessPeriod: '',
  applicantName: '',
  deptId: undefined as number | undefined,
  deviceType: '',
  employeeId: '',
  hostname: '',
  id: 0,
  ipAddress: '',
  networkZone: '',
  phone: '',
  reason: '',
});

function openEdit(record: any) {
  Object.assign(editForm, {
    id: record.id,
    hostname: record.hostname ?? '',
    deviceType: record.deviceType ?? '',
    ipAddress: record.ipAddress ?? '',
    applicantName: record.applicantName ?? '',
    deptId: record.deptId ?? undefined,
    employeeId: record.employeeId ?? '',
    phone: record.phone ?? '',
    networkZone: record.networkZone ?? '',
    accessPeriod: record.accessPeriod ?? '',
    reason: record.reason ?? '',
  });
  editVisible.value = true;
}

async function submitEdit() {
  try {
    // 分配 IP 不随直改提交：地址池归属绑定，换 IP 一律走「工单」变更申请。
    // 部门按 deptId 提交（名字后端由 id 反查）；未选部门时键被丢弃保留原值。
    await requestClient.put('/infra/terminal/update', {
      accessPeriod: editForm.accessPeriod,
      applicantName: editForm.applicantName,
      deptId: editForm.deptId,
      deviceType: editForm.deviceType,
      employeeId: editForm.employeeId,
      hostname: editForm.hostname,
      id: editForm.id,
      networkZone: editForm.networkZone,
      phone: editForm.phone,
      reason: editForm.reason,
    });
    message.success('终端信息已更新');
    editVisible.value = false;
    gridApi.query();
  } catch (error: any) {
    message.error(error?.message ?? '更新失败');
  }
}

async function handleDelete(record: any) {
  try {
    await requestClient.delete('/infra/terminal/delete', {
      params: { id: record.id },
    });
    message.success('已删除');
    gridApi.query();
  } catch (error: any) {
    message.error(error?.message ?? '删除失败');
  }
}
/* ---------- 部门办公网网段管理（树节点铅笔 → 共用 IpSegmentConfigModal：
 * 文本框按行展示本部门、子树切块及上级沿用的段，保存按最终内容同步） ---------- */
const vlanDialogDept = ref<SystemDeptApi.Dept | undefined>(undefined);
const vlanDeptPath = computed(() =>
  getDeptPath(vlanDialogDept.value?.id, vlanDialogDept.value?.name ?? ''),
);
const vlanModalOpen = ref(false);

function handleDeptEdit(dept: SystemDeptApi.Dept) {
  vlanDialogDept.value = dept;
  vlanModalOpen.value = true;
}
</script>

<template>
  <Page auto-content-height>
    <div class="flex h-full w-full">
      <Card class="mr-6 h-full w-1/6">
        <DeptTreeSelect editable @edit="handleDeptEdit" @select="handleDeptSelect" />
        <a-tag
          v-if="unassignedOnly"
          class="mt-2"
          closable
          color="orange"
          @close="handleDeptSelect()"
        >
          未分配部门
        </a-tag>
        <a-button
          v-else
          block
          class="mt-2"
          size="small"
          @click="selectUnassigned(); gridApi.query()"
        >
          只看未分配
        </a-button>
      </Card>
      <div class="w-5/6">
        <a-page-header
          title="终端设备"
          sub-title="办公网 IP 申报交付后自动入账（MAC / 人员 / 分配 IP）"
          style="background: var(--ant-color-bg-container); border-radius: 8px; margin-bottom: 16px; padding: 16px 24px"
        />
        <div
          style="background: var(--ant-color-bg-container); border-radius: 8px; margin-bottom: 16px; padding: 12px 16px"
        >
          <a-radio-group
            v-model:value="activeTab"
            button-style="solid"
            @change="gridApi.query()"
          >
            <a-radio-button v-for="tab in tabs" :key="tab.key" :value="tab.key">
              {{ tab.label }}
            </a-radio-button>
          </a-radio-group>
        </div>
        <Grid table-title="终端台账">
        <template #toolbar-tools>
          <TableAction
            :actions="[
              {
                label: 'Excel 导入',
                type: 'primary',
                icon: ACTION_ICON.UPLOAD,
                auth: ['infra:terminal:update'],
                onClick: () => (importVisible = true),
              },
              {
                label: '导出',
                type: 'primary',
                icon: ACTION_ICON.DOWNLOAD,
                auth: ['infra:terminal:query'],
                onClick: handleExport,
              },
              {
                label: '批量删除',
                type: 'primary',
                danger: true,
                icon: ACTION_ICON.DELETE,
                disabled: checkedIds.length === 0,
                auth: ['infra:terminal:delete'],
                popConfirm: {
                  title: `确认删除选中的 ${checkedIds.length} 台终端?`,
                  confirm: handleDeleteBatch,
                },
              },
            ]"
          />
        </template>
      <template #mac="{ row }">
        <a-typography-text copyable style="font-family: monospace">
          {{ row.macAddress }}
        </a-typography-text>
      </template>
      <template #createTime="{ row }">
        {{ String(row.createTime ?? '').slice(0, 19) }}
      </template>
      <!-- 部门列与筛选同源：deptId 命中树内节点显示节点名（可筛选）；
           仅有旧自由文本的显示灰字并标注，提示走「编辑/变更」补挂部门 -->
      <template #department="{ row }">
        <span v-if="row.deptId">{{ row.department }}</span>
        <a-tooltip v-else-if="row.department">
          <template #title>旧数据未绑定部门节点，筛选需先在编辑中补挂部门</template>
          <span style="color: var(--ant-color-text-quaternary, #bfbfbf)">
            {{ row.department }}（未绑定）
          </span>
        </a-tooltip>
        <span v-else style="color: var(--ant-color-text-quaternary, #bfbfbf)">-</span>
      </template>
      <template #status="{ row }">
        <a-tag
          :color="
            row.status === 'active'
              ? 'green'
              : row.status === 'unregistered'
                ? 'orange'
                : 'default'
          "
        >
          {{ statusLabel[row.status] || row.status }}
        </a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '工单',
              type: 'link',
              icon: ACTION_ICON.VIEW,
              auth: ['infra:flow-instance:start'],
              disabled: row.status !== 'active',
              onClick: openTicket.bind(null, row),
            },
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:terminal:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:terminal:delete'],
              popConfirm: {
                title: '确认删除该终端记录？（误入账清理；退役请走工单）',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>
      </div>
    </div>

        <!-- 部门办公网 IP 段配置（三处共用的 IpSegmentConfigModal） -->
    <IpSegmentConfigModal
      v-model:open="vlanModalOpen"
      asset-type="office"
      :dept="vlanDialogDept"
      :dept-path="vlanDeptPath"
      @saved="gridApi.query()"
    />

    <!-- Excel 导入（MAC upsert；分配 IP 导入不触碰） -->
    <ExcelImportModal
      v-model:open="importVisible"
      title="导入终端设备"
      :load-template="importTerminalTemplate"
      :submit="importTerminal"
      template-name="终端设备导入模板.xlsx"
      @success="gridApi.query()"
    />

    <!-- 编辑（低风险字段直改；MAC 只读） -->
    <a-modal v-model:open="editVisible" title="编辑终端信息" @ok="submitEdit">
      <a-form layout="vertical">
        <a-row :gutter="16">
          <a-col :span="12">
            <a-form-item label="主机名">
              <a-input v-model:value="editForm.hostname" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="设备类型">
              <a-input v-model:value="editForm.deviceType" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="分配 IP" extra="地址与 VLAN 池绑定，换 IP 请走「工单」变更申请">
              <a-input v-model:value="editForm.ipAddress" readonly />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="接入区域">
              <a-input v-model:value="editForm.networkZone" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="使用人">
              <a-input v-model:value="editForm.applicantName" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="部门">
              <a-tree-select
                v-model:value="editForm.deptId"
                :tree-data="deptTree"
                :field-names="{ children: 'children', label: 'name', value: 'id' }"
                allow-clear
                placeholder="选择部门"
                tree-default-expand-all
                tree-line
              />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="工号">
              <a-input v-model:value="editForm.employeeId" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="联系电话">
              <a-input v-model:value="editForm.phone" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="使用期限">
              <a-input v-model:value="editForm.accessPeriod" />
            </a-form-item>
          </a-col>
          <a-col :span="24">
            <a-form-item label="用途说明">
              <a-textarea v-model:value="editForm.reason" :rows="2" />
            </a-form-item>
          </a-col>
        </a-row>
      </a-form>
    </a-modal>

  </Page>
</template>
