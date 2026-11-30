<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanServiceProviderApi } from '#/api/scan/service-provider';

import { onActivated, onMounted, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  createCloudZone,
  deleteCloudZone,
  getCloudZoneList,
  updateCloudZone,
} from '#/api/scan/cloud-platform';
import { getServiceProviderList } from '#/api/scan/service-provider';

interface CloudZone {
  description?: string;
  id?: number;
  provider_id?: number;
  zone_code: string;
  zone_name: string;
}
/* ---------- 参考数据：服务商（所属服务商映射列 + 弹窗下拉） ---------- */
const providers = ref<ScanServiceProviderApi.ServiceProvider[]>([]);
async function loadReference() {
  try {
    providers.value = await getServiceProviderList();
  } catch {
    message.error('加载失败');
  }
}

// 云资产区后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
async function queryZones(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = (await getCloudZoneList()) as CloudZone[];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((z) =>
        [z.zone_name, z.zone_code, z.description]
          .filter(Boolean)
          .some((value) => String(value).toLowerCase().includes(keyword)),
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
        componentProps: { allowClear: true, placeholder: '搜索名称、编码或描述' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'zone_name', title: '资源区名称' },
      { field: 'zone_code', title: '编码' },
      {
        field: 'provider_id',
        title: '所属服务商',
        width: 140,
        slots: { default: 'provider' },
      },
      { field: 'description', title: '描述' },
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
  } as VxeTableGridOptions<CloudZone>,
  gridEvents: {},
});

onMounted(() => {
  void loadReference();
});
// keep-alive 标签页切回时刷新，服务商在其他页面增改后下拉和列表不会过期
onActivated(() => {
  gridApi.query();
  void loadReference();
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const form = ref<CloudZone>({
  description: '',
  provider_id: undefined,
  zone_code: '',
  zone_name: '',
});

async function openCreate() {
  await loadReference();
  if (!providers.value.length) {
    message.warning('请先创建服务商');
    return;
  }
  editingId.value = undefined;
  form.value = {
    description: '',
    provider_id: undefined,
    zone_code: '',
    zone_name: '',
  };
  modalVisible.value = true;
}
async function openEdit(row: CloudZone) {
  await loadReference();
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  if (!form.value.zone_name.trim()) {
    message.warning('请输入资源区名称');
    return;
  }
  if (!form.value.provider_id) {
    message.warning('请选择所属服务商');
    return;
  }
  if (editingId.value) {
    await updateCloudZone(editingId.value, form.value as any);
    message.success('更新成功');
  } else {
    await createCloudZone(form.value as any);
    message.success('创建成功');
  }
  modalVisible.value = false;
  gridApi.query();
}
async function handleDelete(row: CloudZone) {
  await deleteCloudZone(row.id!);
  message.success('删除成功');
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <Grid table-title="云资产区">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建云资产区',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:cloud-zone:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #provider="{ row }">
        {{
          providers.find((p) => p.id === row.provider_id)?.provider_name || '-'
        }}
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:cloud-zone:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:cloud-zone:delete'],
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
      :title="editingId ? '编辑云资产区' : '新建云资产区'"
      @ok="handleSubmit"
      width="500px"
    >
      <a-form layout="vertical">
        <a-form-item label="资源区名称" required
          ><a-input v-model:value="form.zone_name" placeholder="华东区域"
        /></a-form-item>
        <a-form-item label="编码" required
          ><a-input v-model:value="form.zone_code" placeholder="east"
        /></a-form-item>
        <a-form-item label="所属服务商" required
          ><a-select
            v-model:value="form.provider_id"
            :options="
              providers.map((p) => ({ value: p.id, label: p.provider_name }))
            "
            placeholder="请选择服务商"
        /></a-form-item>
        <a-form-item label="描述"
          ><a-textarea v-model:value="form.description"
        /></a-form-item>
      </a-form>
    </a-modal>
  </Page>
</template>
