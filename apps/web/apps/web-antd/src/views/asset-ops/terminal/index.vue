<script lang="ts" setup>
/**
 * 终端设备台账（资产中心）：办公网IP申报交付后由流程 register_terminal
 * 动作自动入账（MAC/人员/分配IP/部门），左树按部门（含子树）筛选（0081）。
 */
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { SystemDeptApi } from '#/api/system/dept';

import { onActivated, reactive, ref } from 'vue';

import { Page } from '@vben/common-ui';
import { downloadFileFromBlobPart, handleTree } from '@vben/utils';

import { Card, message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { startFlowInstance } from '#/api/asset-ops/flow';
import {
  exportTerminal,
  importTerminal,
  importTerminalTemplate,
} from '#/api/scan/terminal';
import { getDeptList } from '#/api/system/dept';
import { requestClient } from '#/api/request';
import { DeptTreeSelect } from '#/views/system/dept/components';
import ExcelImportModal from '../components/ExcelImportModal.vue';
import { useDeptTreeFilter } from '../composables/useDeptTreeFilter';
import { resolveFlowDefinitionByName } from '../composables/useFlowTicket';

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
  { key: 'retired', label: '已退役' },
  { key: 'all', label: '全部' },
];

/* ---------- 部门树筛选（0081，同用户管理交互：本部门 + 子孙） ---------- */
const { matchesDept, selectDept, selectUnassigned, unassignedOnly } = useDeptTreeFilter();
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
  gridEvents: {},
});

onActivated(() => {
  gridApi.query();
});

/* ---------- 部门树（变更/编辑表单的部门选择：id 即绝对部门，0082） ---------- */
const deptTree = ref<any[]>([]);
async function loadDeptTree() {
  try {
    deptTree.value = handleTree(await getDeptList());
  } catch {
    deptTree.value = [];
  }
}
loadDeptTree();

/* ---------- 申请变更（台账只读，退役/信息变更走「终端变更申请流程」） ---------- */
const changeVisible = ref(false);
const changeSubmitting = ref(false);
const changeTarget = ref<any>(null);
const changeForm = reactive({
  newAccessPeriod: '',
  newApplicantName: '',
  newDeptId: undefined as number | undefined,
  newIpAddress: '',
  operation: 'retire' as 'retire' | 'update',
  reason: '',
  supervisorUsername: '',
});

function openChange(record: any) {
  changeTarget.value = record;
  Object.assign(changeForm, {
    operation: 'retire',
    newApplicantName: '',
    newDeptId: undefined,
    newIpAddress: '',
    newAccessPeriod: '',
    supervisorUsername: '',
    reason: '',
  });
  changeVisible.value = true;
}

async function submitChange() {
  const record = changeTarget.value;
  if (!record) return;
  if (!changeForm.supervisorUsername.trim()) {
    message.error('部门主管账号为必填项（动态审批人）');
    return;
  }
  const definitionId = await resolveFlowDefinitionByName('终端变更申请流程');
  if (!definitionId) return;
  changeSubmitting.value = true;
  try {
    await startFlowInstance({
      definitionId,
      title: `终端变更 ${record.macAddress}`,
      payload: {
        supervisorUsername: changeForm.supervisorUsername.trim(),
        macAddress: record.macAddress,
        operation: changeForm.operation,
        newApplicantName: changeForm.newApplicantName.trim(),
        // 部门按 id 定位（不同公司同名部门是不同节点）；未选时键被
        // 序列化丢弃，后端保留原部门，名字由 id 反查。
        newDeptId: changeForm.newDeptId,
        newIpAddress: changeForm.newIpAddress.trim(),
        newAccessPeriod: changeForm.newAccessPeriod.trim(),
        reason: changeForm.reason.trim(),
      },
    });
    message.success('变更申请已提交，等待部门主管审批');
    changeVisible.value = false;
  } catch (error: any) {
    message.error(error?.message ?? '提交失败');
  } finally {
    changeSubmitting.value = false;
  }
}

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
</script>

<template>
  <Page auto-content-height>
    <div class="flex h-full w-full">
      <Card class="mr-4 h-full w-1/6">
        <DeptTreeSelect @select="handleDeptSelect" />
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
          style="margin-bottom: 12px; padding: 0"
        />
        <a-radio-group
          v-model:value="activeTab"
          button-style="solid"
          style="margin-bottom: 8px"
          @change="gridApi.query()"
        >
          <a-radio-button v-for="tab in tabs" :key="tab.key" :value="tab.key">
            {{ tab.label }}
          </a-radio-button>
        </a-radio-group>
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
        <a-tag :color="row.status === 'active' ? 'green' : 'default'">
          {{ row.status === 'active' ? '在用' : '已退役' }}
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
              onClick: openChange.bind(null, row),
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

    <!-- Excel 导入（MAC upsert；分配 IP 导入不触碰） -->
    <ExcelImportModal
      v-model:open="importVisible"
      title="导入终端设备"
      :load-template="importTerminalTemplate"
      :submit="importTerminal"
      template-name="终端设备导入模板.xlsx"
      @success="gridApi.query()"
    />

    <!-- 申请变更（退役 / 信息更新，走终端变更申请流程） -->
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
                <a-select-option value="update">信息更新（换人/换IP等）</a-select-option>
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
