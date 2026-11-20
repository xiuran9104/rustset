<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanServiceProviderApi } from '#/api/scan/service-provider';

import { onActivated, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  createServiceProvider,
  deleteServiceProvider,
  getServiceProviderList,
  updateServiceProvider,
} from '#/api/scan/service-provider';

type Provider = ScanServiceProviderApi.ServiceProvider;
type ProviderForm = Omit<Provider, 'created_at' | 'id' | 'updated_at'>;

// 服务商后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
async function queryProviders(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = await getServiceProviderList();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((row) =>
        `${row.provider_name} ${row.provider_code} ${row.short_name} ${row.headquarters} ${row.service_area}`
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
        componentProps: { allowClear: true, placeholder: '搜索服务商' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'provider_name', title: '服务商名称', minWidth: 140 },
      { field: 'provider_code', title: '编码', width: 110 },
      { field: 'short_name', title: '简称', width: 110 },
      { field: 'headquarters', title: '总部' },
      { field: 'service_area', title: '服务区域' },
      { field: 'status', title: '状态', width: 90, slots: { default: 'status' } },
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
    proxyConfig: { ajax: { query: queryProviders } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Provider>,
  gridEvents: {},
});

// keep-alive 标签页切回时刷新列表
onActivated(() => {
  gridApi.query();
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const form = ref<ProviderForm>({
  business_license: '',
  contact_email: '',
  contact_person: '',
  contact_phone: '',
  headquarters: '',
  provider_code: '',
  provider_name: '',
  service_area: '',
  short_name: '',
  status: 'active',
});

function openCreate() {
  editingId.value = undefined;
  form.value = {
    business_license: '',
    contact_email: '',
    contact_person: '',
    contact_phone: '',
    headquarters: '',
    provider_code: '',
    provider_name: '',
    service_area: '',
    short_name: '',
    status: 'active',
  };
  modalVisible.value = true;
}
function openEdit(row: Provider) {
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  try {
    if (editingId.value) {
      await updateServiceProvider(editingId.value, form.value as Provider);
      message.success('更新成功');
    } else {
      await createServiceProvider(form.value as Provider);
      message.success('创建成功');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch {
    message.error('保存失败');
  }
}
async function handleDelete(row: Provider) {
  try {
    await deleteServiceProvider(row.id!);
    message.success('删除成功');
    gridApi.query();
  } catch {
    message.error('删除失败');
  }
}
</script>

<template>
  <Page auto-content-height>
    <Grid table-title="云服务商">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建服务商',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:service-provider:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #status="{ row }">
        <a-tag :color="row.status === 'active' ? 'green' : 'red'">
          {{ row.status }}
        </a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:service-provider:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:service-provider:delete'],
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
      :title="editingId ? '编辑服务商' : '新建服务商'"
      width="600px"
      @ok="handleSubmit"
    >
      <a-form layout="vertical">
        <a-row :gutter="16">
          <a-col :span="8"><a-form-item label="名称" required><a-input v-model:value="form.provider_name" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="编码" required><a-input v-model:value="form.provider_code" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="简称" required><a-input v-model:value="form.short_name" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="联系人" required><a-input v-model:value="form.contact_person" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="电话" required><a-input v-model:value="form.contact_phone" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="邮箱" required><a-input v-model:value="form.contact_email" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="总部" required><a-input v-model:value="form.headquarters" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="服务区域" required><a-input v-model:value="form.service_area" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="营业执照" required><a-input v-model:value="form.business_license" /></a-form-item></a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Page>
</template>
