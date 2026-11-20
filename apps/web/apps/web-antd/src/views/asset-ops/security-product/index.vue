<script lang="ts" setup>
import type { Dayjs } from 'dayjs';

import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanMachineRoomApi } from '#/api/scan/machine-room';
import type { ScanSecurityProductApi } from '#/api/scan/security-product';

import { onActivated, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { getMachineRoomList } from '#/api/scan/machine-room';
import {
  createSecurityProduct,
  deleteSecurityProduct,
  getSecurityProductList,
  updateSecurityProduct,
} from '#/api/scan/security-product';

type Product = ScanSecurityProductApi.SecurityProduct;
type ProductForm = Omit<
  Product,
  'created_at' | 'id' | 'license_expiry' | 'updated_at'
> & { license_expiry?: Dayjs | string };

// 安全设备后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
async function queryProducts(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = await getSecurityProductList();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((row) =>
        `${row.name} ${row.category} ${row.vendor} ${row.model} ${row.version} ${row.management_ip ?? ''}`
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
        componentProps: {
          allowClear: true,
          placeholder: '搜索名称、类别、厂商或型号',
        },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'name', title: '名称', minWidth: 140 },
      { field: 'category', title: '类别', width: 110 },
      { field: 'vendor', title: '厂商' },
      { field: 'model', title: '型号' },
      { field: 'version', title: '版本', width: 100 },
      { field: 'deployment_mode', title: '部署模式', width: 100 },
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
    proxyConfig: { ajax: { query: queryProducts } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Product>,
  gridEvents: {},
});

/* ---------- 机房下拉数据 ---------- */
const rooms = ref<ScanMachineRoomApi.MachineRoom[]>([]);
async function loadRooms() {
  try {
    rooms.value = await getMachineRoomList();
  } catch {
    message.error('加载失败');
  }
}

// keep-alive 标签页切回时刷新，机房增改后下拉不会过期
onActivated(() => {
  loadRooms();
  gridApi.query();
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const form = ref<ProductForm>({
  category: '',
  contact_person: '',
  contact_phone: '',
  deployment_mode: 'standalone',
  license_type: '',
  model: '',
  name: '',
  status: 'active',
  vendor: '',
  version: '',
});

async function openCreate() {
  await loadRooms();
  editingId.value = undefined;
  form.value = {
    category: '',
    contact_person: '',
    contact_phone: '',
    deployment_mode: 'standalone',
    license_type: '',
    model: '',
    name: '',
    status: 'active',
    vendor: '',
    version: '',
  };
  modalVisible.value = true;
}
async function openEdit(row: Product) {
  await loadRooms();
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  const expiry = form.value.license_expiry;
  // 日期选择器返回 Dayjs 对象，提交前统一转换为字符串
  const payload = {
    ...form.value,
    license_expiry:
      expiry && typeof expiry !== 'string'
        ? expiry.format('YYYY-MM-DD')
        : expiry,
  } as Product;
  try {
    if (editingId.value) {
      await updateSecurityProduct(editingId.value, payload);
      message.success('更新成功');
    } else {
      await createSecurityProduct(payload);
      message.success('创建成功');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch {
    message.error('保存失败');
  }
}
async function handleDelete(row: Product) {
  try {
    await deleteSecurityProduct(row.id!);
    message.success('删除成功');
    gridApi.query();
  } catch {
    message.error('删除失败');
  }
}
</script>

<template>
  <Page auto-content-height>
    <Grid table-title="安全设备">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建安全设备',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:security-product:create'],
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
              auth: ['infra:security-product:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:security-product:delete'],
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
      :title="editingId ? '编辑安全设备' : '新建安全设备'"
      width="600px"
      @ok="handleSubmit"
    >
      <a-form layout="vertical">
        <a-row :gutter="16">
          <a-col :span="12"><a-form-item label="名称" required><a-input v-model:value="form.name" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="类别" required><a-input v-model:value="form.category" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="厂商" required><a-input v-model:value="form.vendor" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="型号" required><a-input v-model:value="form.model" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="版本" required><a-input v-model:value="form.version" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="许可类型" required><a-input v-model:value="form.license_type" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="许可到期"><a-date-picker v-model:value="form.license_expiry" style="width:100%" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="管理IP"><a-input v-model:value="form.management_ip" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="部署方式" required><a-select v-model:value="form.deployment_mode"><a-select-option value="cloud_managed">云平台托管</a-select-option><a-select-option value="datacenter_managed">机房托管</a-select-option><a-select-option value="standalone">独立部署</a-select-option></a-select></a-form-item></a-col>
          <a-col v-if="form.deployment_mode !== 'standalone'" :span="12"><a-form-item label="物理机房" required><a-select v-model:value="form.machine_room_id" :options="rooms.map(room=>({value:room.id!,label:room.room_name}))" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="序列号"><a-input v-model:value="form.serial_number" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="联系人" required><a-input v-model:value="form.contact_person" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="电话" required><a-input v-model:value="form.contact_phone" /></a-form-item></a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Page>
</template>
