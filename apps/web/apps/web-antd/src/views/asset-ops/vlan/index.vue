<script lang="ts" setup>
/**
 * VLAN 配置（0078）：按部门绑定的网段台账，办公网IP申报按此自动分配地址。
 * - 列表：网段/网关/保留段/绑定部门/在用地址数（后端聚合直出）
 * - 编辑弹窗：部门多选（a-tree-select，数据源 system_dept）
 * - 使用明细弹窗：地址池台账（reserved/active 明细 + 空闲数），预留可人工释放
 */
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { VlanConfig, VlanDeptBinding, VlanUsage } from '#/api/scan/vlan';

import { ref } from 'vue';

import { Page } from '@vben/common-ui';
import { handleTree } from '@vben/utils';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { getDeptList } from '#/api/system/dept';
import {
  createVlan,
  deleteVlan,
  getVlanDeptList,
  getVlans,
  getVlanUsage,
  releaseIpAllocation,
  updateVlan,
} from '#/api/scan/vlan';

const modalVisible = ref(false);
const editingId = ref<number>();
const form = ref<VlanConfig>(defaultForm());
const deptTree = ref<any[]>([]);

function defaultForm(): VlanConfig {
  return {
    cidr: '',
    deptIds: [],
    gateway: '',
    name: '',
    remarks: '',
    reservedRanges: '',
    status: 0,
    vlanId: 100,
  };
}

function extractMessage(error: unknown, fallback: string) {
  return error instanceof Error && error.message ? error.message : fallback;
}

async function loadDeptTree() {
  try {
    const data = await getDeptList();
    deptTree.value = handleTree(data);
  } catch {
    deptTree.value = [];
  }
}

// 后端 /infra/vlan/page 仅接受 pageNo/pageSize：query 内做关键字过滤 + 切片分页。
async function queryVlans(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const pageResult = await getVlans();
  const all = pageResult.list ?? [];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((vlan) =>
        `${vlan.name} ${vlan.cidr} ${vlan.vlanId} ${vlan.remarks ?? ''}`
          .toLowerCase()
          .includes(keyword),
      )
    : all;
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
        componentProps: { allowClear: true, placeholder: '搜索名称、网段或 VLAN ID' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'name', title: '名称', minWidth: 140 },
      { field: 'vlanId', title: 'VLAN ID', width: 90 },
      { field: 'cidr', title: '网段', minWidth: 150, slots: { default: 'cidr' } },
      { field: 'gateway', title: '网关', width: 130 },
      { field: 'reservedRanges', title: '保留段', minWidth: 170 },
      { field: 'deptNames', title: '绑定部门', minWidth: 180, slots: { default: 'depts' } },
      { field: 'usedCount', title: '在用地址', width: 90, slots: { default: 'usedCount' } },
      { field: 'status', title: '状态', width: 80, slots: { default: 'status' } },
      {
        field: 'action',
        title: '操作',
        width: 190,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryVlans } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<VlanConfig>,
  gridEvents: {},
});

async function openCreate() {
  await loadDeptTree();
  editingId.value = undefined;
  form.value = defaultForm();
  modalVisible.value = true;
}

async function openEdit(row: VlanConfig) {
  await loadDeptTree();
  editingId.value = row.id;
  form.value = { ...row };
  // 绑定以 dept-list 为准（列表行只带部门名）。
  try {
    const bindings: VlanDeptBinding[] = await getVlanDeptList(row.id!);
    form.value.deptIds = bindings.map((item) => item.deptId);
  } catch {
    form.value.deptIds = [];
  }
  modalVisible.value = true;
}

async function handleSubmit() {
  const value = form.value;
  if (!value.name.trim() || !value.cidr.trim()) {
    message.warning('请填写名称和网段');
    return;
  }
  try {
    if (editingId.value) {
      await updateVlan(editingId.value, value);
      message.success('VLAN 已更新');
    } else {
      await createVlan(value);
      message.success('VLAN 已创建');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch (error) {
    message.error(extractMessage(error, '保存失败'));
  }
}

async function handleDelete(row: VlanConfig) {
  try {
    await deleteVlan(row.id!);
    message.success('已删除');
    gridApi.query();
  } catch (error) {
    message.error(extractMessage(error, '删除失败'));
  }
}

/* ---------- 使用明细 ---------- */
const usageVisible = ref(false);
const usage = ref<VlanUsage | null>(null);

async function openUsage(row: VlanConfig) {
  try {
    usage.value = await getVlanUsage(row.id!);
    usageVisible.value = true;
  } catch (error) {
    message.error(extractMessage(error, '加载使用明细失败'));
  }
}

async function handleRelease(allocationId: number) {
  try {
    await releaseIpAllocation(allocationId);
    message.success('已释放，地址回池可复用');
    if (usage.value) {
      usage.value = await getVlanUsage(usage.value.id);
    }
    gridApi.query();
  } catch (error) {
    message.error(extractMessage(error, '释放失败'));
  }
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header
      title="VLAN 配置"
      sub-title="部门网段台账：办公网IP申报按申请人部门（含上级）绑定的 VLAN 自动分配空闲地址"
      style="margin-bottom:12px;padding:0"
    />
    <Grid table-title="VLAN 配置">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建 VLAN',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:vlan:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #cidr="{ row }">
        <span style="font-family: monospace">{{ row.cidr }}</span>
      </template>
      <template #depts="{ row }">
        <a-tag v-for="name in row.deptNames ?? []" :key="name" color="blue">{{ name }}</a-tag>
        <span v-if="!(row.deptNames ?? []).length">-</span>
      </template>
      <template #usedCount="{ row }">
        <a-button size="small" type="link" @click="openUsage(row)">
          {{ row.usedCount }}
        </a-button>
      </template>
      <template #status="{ row }">
        <a-tag :color="row.status === 0 ? 'green' : 'red'">{{ row.status === 0 ? '启用' : '停用' }}</a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:vlan:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '使用明细',
              type: 'link',
              icon: ACTION_ICON.VIEW,
              auth: ['infra:vlan:query'],
              onClick: openUsage.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:vlan:delete'],
              popConfirm: {
                title: '确认删除该 VLAN？（有在用地址时会被拒绝）',
                okText: '删除',
                cancelText: '取消',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <!-- 新建/编辑 -->
    <a-modal v-model:open="modalVisible" :title="editingId ? '编辑 VLAN' : '新建 VLAN'" @ok="handleSubmit" width="680px">
      <a-form v-if="form" layout="vertical">
        <a-row :gutter="16">
          <a-col :span="12"><a-form-item label="名称" required><a-input v-model:value="form.name" placeholder="例如：研发办公网" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="VLAN ID" required><a-input-number v-model:value="form.vlanId" :min="1" :max="4094" style="width:100%" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="网段 (CIDR)" required extra="前缀 /8 - /30，例如 192.168.1.0/24"><a-input v-model:value="form.cidr" placeholder="192.168.1.0/24" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="网关" extra="留空表示未登记"><a-input v-model:value="form.gateway" placeholder="192.168.1.1" /></a-form-item></a-col>
          <a-col :span="24"><a-form-item label="保留地址/段" extra="逗号分隔，单个 IP 或 起-止 区间，例如 192.168.1.1,192.168.1.100-192.168.1.150"><a-input v-model:value="form.reservedRanges" /></a-form-item></a-col>
          <a-col :span="24">
            <a-form-item label="绑定部门" extra="多选；下属部门未绑定时沿用上级部门的 VLAN">
              <a-tree-select
                v-model:value="form.deptIds"
                :tree-data="deptTree"
                :field-names="{ children: 'children', label: 'name', value: 'id' }"
                :max-tag-count="4"
                allow-clear
                multiple
                placeholder="选择部门"
                tree-checkable
                tree-default-expand-all
              />
            </a-form-item>
          </a-col>
          <a-col :span="8"><a-form-item label="状态"><a-select v-model:value="form.status"><a-select-option :value="0">启用</a-select-option><a-select-option :value="1">停用</a-select-option></a-select></a-form-item></a-col>
          <a-col :span="16"><a-form-item label="备注"><a-input v-model:value="form.remarks" /></a-form-item></a-col>
        </a-row>
      </a-form>
    </a-modal>

    <!-- 使用明细 -->
    <a-modal v-model:open="usageVisible" :title="usage ? `地址使用明细：${usage.name}（${usage.cidr}）` : '地址使用明细'" :footer="null" width="760px">
      <template v-if="usage">
        <a-descriptions bordered size="small" :column="3" class="mb-3">
          <a-descriptions-item label="可用地址数">{{ usage.total }}</a-descriptions-item>
          <a-descriptions-item label="已用">{{ usage.used }}</a-descriptions-item>
          <a-descriptions-item label="空闲">{{ usage.free }}</a-descriptions-item>
        </a-descriptions>
        <a-table
          :data-source="usage.allocations"
          :columns="[
            { title: 'IP 地址', dataIndex: 'ipAddress', width: 140 },
            { title: '状态', dataIndex: 'status', width: 100 },
            { title: 'MAC', dataIndex: 'macAddress', width: 170 },
            { title: '使用人', dataIndex: 'applicantName', width: 110 },
            { title: '部门', dataIndex: 'department' },
            { title: '操作', key: 'op', width: 90 },
          ]"
          :pagination="false"
          row-key="id"
          size="small"
        >
          <template #bodyCell="{ column, record }">
            <template v-if="column.key === 'op'">
              <a-popconfirm
                v-if="record.status === 'reserved'"
                title="确认释放该预留地址？"
                @confirm="handleRelease(record.id)"
              >
                <a-button danger size="small" v-access:code="['infra:vlan:update']">释放</a-button>
              </a-popconfirm>
              <a-tag v-else-if="record.status === 'active'" color="green">在用</a-tag>
            </template>
            <template v-else-if="column.dataIndex === 'status'">
              <a-tag :color="record.status === 'reserved' ? 'orange' : 'green'">
                {{ record.status === 'reserved' ? '预留' : '在用' }}
              </a-tag>
            </template>
          </template>
        </a-table>
      </template>
    </a-modal>
  </Page>
</template>
