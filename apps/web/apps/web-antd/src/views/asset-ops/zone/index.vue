<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  createZone,
  deleteZone,
  getZoneList,
  updateZone,
} from '#/api/scan/zone';

interface Zone {
  cidr: string;
  id: string;
  machine_room_name?: string;
  name: string;
  priority: number;
}

// 网络区域后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
async function queryZones(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, any>,
) {
  const all = (await getZoneList()) as Zone[];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((z) => `${z.name} ${z.cidr}`.toLowerCase().includes(keyword))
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
        componentProps: { allowClear: true, placeholder: '搜索名称/CIDR' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'name', title: '名称' },
      { field: 'cidr', title: 'CIDR' },
      { field: 'priority', title: '优先级', width: 90 },
      { field: 'machine_room_name', title: '机房' },
      {
        field: 'action',
        title: '操作',
        width: 160,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryZones } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Zone>,
  gridEvents: {},
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<string | undefined>();
const form = ref({ cidr: '', id: '', name: '', priority: 50 });

function openCreate() {
  editingId.value = undefined;
  form.value = { id: '', name: '', cidr: '', priority: 50 };
  modalVisible.value = true;
}
function openEdit(row: Zone) {
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  try {
    if (editingId.value) {
      await updateZone(editingId.value, form.value as any);
      message.success('更新成功');
    } else {
      await createZone(form.value as any);
      message.success('创建成功');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch {
    message.error('保存失败');
  }
}
async function handleDelete(row: Zone) {
  await deleteZone(row.id);
  message.success('删除成功');
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <Grid table-title="网络区域">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建区域',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:network-zone:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:network-zone:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:network-zone:delete'],
              popConfirm: {
                title: '确认删除该区域?',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal
      v-model:open="modalVisible"
      :title="editingId ? '编辑区域' : '新建区域'"
      width="500px"
      @ok="handleSubmit"
    >
      <a-form layout="vertical">
        <a-form-item label="名称" required>
          <a-input v-model:value="form.name" placeholder="Intranet" />
        </a-form-item>
        <a-form-item label="CIDR" required>
          <a-input v-model:value="form.cidr" placeholder="192.168.0.0/16" />
        </a-form-item>
        <a-form-item label="优先级">
          <a-input-number
            v-model:value="form.priority"
            :max="100"
            :min="1"
            style="width: 100%"
          />
        </a-form-item>
      </a-form>
    </a-modal>
  </Page>
</template>
