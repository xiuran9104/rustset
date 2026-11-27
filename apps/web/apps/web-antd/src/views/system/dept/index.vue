<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { SystemDeptApi } from '#/api/system/dept';

import { ref } from 'vue';

import { confirm, Page, useVbenModal } from '@vben/common-ui';
import { downloadFileFromBlobPart } from '@vben/utils';
import { isEmpty } from '@vben/utils';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  deleteDept,
  deleteDeptList,
  exportDept,
  getDeptList,
} from '#/api/system/dept';
import { getDeptEligibleVlans } from '#/api/scan/vlan';
import { $t } from '#/locales';

import { useGridColumns } from './data';
import ImportForm from './modules/import-form.vue';
import Form from './modules/form.vue';

const [FormModal, formModalApi] = useVbenModal({
  connectedComponent: Form,
  destroyOnClose: true,
});

const [ImportModal, importModalApi] = useVbenModal({
  connectedComponent: ImportForm,
  destroyOnClose: true,
});

/** 导入部门 */
function handleImport() {
  importModalApi.open();
}

/** 查看部门（含上级链）可用的 VLAN：只读视图，配置在 资产中心 → VLAN 配置 维护。 */
const vlanVisible = ref(false);
const vlanTarget = ref<SystemDeptApi.Dept | null>(null);
const vlanList = ref<Awaited<ReturnType<typeof getDeptEligibleVlans>>>([]);
const vlanLoading = ref(false);

async function handleViewVlans(row: SystemDeptApi.Dept) {
  vlanTarget.value = row;
  vlanVisible.value = true;
  vlanLoading.value = true;
  try {
    vlanList.value = await getDeptEligibleVlans(row.id!);
  } catch {
    vlanList.value = [];
  } finally {
    vlanLoading.value = false;
  }
}

/** 切换树形展开/收缩状态 */
const isExpanded = ref(true);
function handleExpand() {
  isExpanded.value = !isExpanded.value;
  gridApi.grid.setAllTreeExpand(isExpanded.value);
}

/** 刷新表格 */
function handleRefresh() {
  gridApi.query();
}

/** 导出部门（首列为部门路径，可编辑后直接再导入） */
async function handleExport() {
  const data = await exportDept();
  downloadFileFromBlobPart({ fileName: '部门.xlsx', source: data });
}

/** 创建部门 */
function handleCreate() {
  formModalApi.setData(null).open();
}

/** 添加下级部门 */
function handleAppend(row: SystemDeptApi.Dept) {
  formModalApi.setData({ parentId: row.id }).open();
}

/** 编辑部门 */
function handleEdit(row: SystemDeptApi.Dept) {
  formModalApi.setData(row).open();
}

/** 删除部门 */
async function handleDelete(row: SystemDeptApi.Dept) {
  const hideLoading = message.loading({
    content: $t('ui.actionMessage.deleting', [row.name]),
    duration: 0,
  });
  try {
    await deleteDept(row.id!);
    message.success($t('ui.actionMessage.deleteSuccess', [row.name]));
    handleRefresh();
  } finally {
    hideLoading();
  }
}

/** 批量删除部门 */
async function handleDeleteBatch() {
  await confirm($t('ui.actionMessage.deleteBatchConfirm'));
  const hideLoading = message.loading({
    content: $t('ui.actionMessage.deletingBatch'),
    duration: 0,
  });
  try {
    await deleteDeptList(checkedIds.value);
    checkedIds.value = [];
    message.success($t('ui.actionMessage.deleteSuccess'));
    handleRefresh();
  } finally {
    hideLoading();
  }
}

const checkedIds = ref<number[]>([]);
function handleRowCheckboxChange({
  records,
}: {
  records: SystemDeptApi.Dept[];
}) {
  checkedIds.value = records.map((item) => item.id!);
}

const [Grid, gridApi] = useVbenVxeGrid({
  gridOptions: {
    columns: useGridColumns(),
    height: 'auto',
    pagerConfig: {
      enabled: false,
    },
    proxyConfig: {
      ajax: {
        query: async () => {
          return await getDeptList();
        },
      },
    },
    rowConfig: {
      keyField: 'id',
      isHover: true,
    },
    toolbarConfig: {
      refresh: true,
      search: true,
    },
    treeConfig: {
      parentField: 'parentId',
      rowField: 'id',
      transform: true,
      expandAll: true,
      reserve: true,
    },
  } as VxeTableGridOptions<SystemDeptApi.Dept>,
  gridEvents: {
    checkboxAll: handleRowCheckboxChange,
    checkboxChange: handleRowCheckboxChange,
  },
});
</script>

<template>
  <Page auto-content-height>
    <FormModal @success="handleRefresh" />
    <ImportModal @success="handleRefresh" />
    <Grid table-title="部门列表">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: $t('ui.actionTitle.create', ['部门']),
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['system:dept:create'],
              onClick: handleCreate,
            },
            {
              label: 'Excel 导入',
              type: 'primary',
              icon: ACTION_ICON.UPLOAD,
              auth: ['system:dept:import'],
              onClick: handleImport,
            },
            {
              label: $t('ui.actionTitle.export'),
              type: 'primary',
              icon: ACTION_ICON.DOWNLOAD,
              auth: ['system:dept:export'],
              onClick: handleExport,
            },
            {
              label: isExpanded ? '收缩' : '展开',
              type: 'primary',
              onClick: handleExpand,
            },
            {
              label: $t('ui.actionTitle.deleteBatch'),
              type: 'primary',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['system:dept:delete'],
              disabled: isEmpty(checkedIds),
              onClick: handleDeleteBatch,
            },
          ]"
        />
      </template>
      <template #actions="{ row }">
        <TableAction
          :actions="[
            {
              label: '新增下级',
              type: 'link',
              icon: ACTION_ICON.ADD,
              auth: ['system:dept:create'],
              onClick: handleAppend.bind(null, row),
            },
            {
              label: $t('common.edit'),
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['system:dept:update'],
              onClick: handleEdit.bind(null, row),
            },
            {
              label: 'VLAN',
              type: 'link',
              icon: ACTION_ICON.VIEW,
              auth: ['infra:vlan:query'],
              onClick: handleViewVlans.bind(null, row),
            },
            {
              label: $t('common.delete'),
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['system:dept:delete'],
              disabled: row.children && row.children.length > 0,
              popConfirm: {
                disabled: row.children && row.children.length > 0,
                title: $t('ui.actionMessage.deleteConfirm', [row.name]),
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <!-- 部门可用 VLAN（只读）：本部门未绑定时沿用上级部门的绑定 -->
    <a-modal
      v-model:open="vlanVisible"
      :title="`可用 VLAN：${vlanTarget?.name ?? ''}`"
      :footer="null"
      width="720px"
    >
      <div class="mb-2 text-xs text-gray-400">
        办公网IP申报按申请人部门的 VLAN 网段自动分配地址；本部门未绑定时沿用上级部门。绑定与网段配置在
        资产中心 → VLAN 配置 维护。
      </div>
      <a-table
        :data-source="vlanList"
        :columns="[
          { title: '名称', dataIndex: 'name', minWidth: 140 },
          { title: 'VLAN ID', dataIndex: 'vlanKey', width: 90 },
          { title: '网段', dataIndex: 'cidr', width: 150 },
          { title: '网关', dataIndex: 'gateway', width: 130 },
          { title: '绑定层级', dataIndex: 'boundDeptName', width: 140 },
        ]"
        :loading="vlanLoading"
        :pagination="false"
        row-key="id"
        size="small"
      >
        <template #bodyCell="{ column, text }">
          <span v-if="column.dataIndex === 'cidr'" style="font-family: monospace">
            {{ text }}
          </span>
          <template v-else-if="column.dataIndex === 'boundDeptName'">
            <a-tag :color="text === vlanTarget?.name ? 'green' : 'blue'">
              {{ text === vlanTarget?.name ? '本部门' : `沿用「${text}」` }}
            </a-tag>
          </template>
        </template>
      </a-table>
      <a-empty
        v-if="!vlanLoading && vlanList.length === 0"
        description="该部门（含上级）未绑定任何启用的 VLAN"
      />
    </a-modal>
  </Page>
</template>
