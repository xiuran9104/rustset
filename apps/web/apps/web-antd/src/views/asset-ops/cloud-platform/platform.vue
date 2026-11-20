<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { onActivated, onMounted, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  createCloudPlatform,
  deleteCloudPlatform,
  getCloudPlatformList,
  getCloudZoneList,
  updateCloudPlatform,
} from '#/api/scan/cloud-platform';

interface CloudZone {
  id?: number;
  zone_name: string;
}
interface Platform {
  description?: string;
  id?: number;
  platform_code: string;
  platform_name: string;
  zone_id: number;
}
interface Option {
  id: number;
  label: string;
}

/* ---------- 参考数据：云资源区（所属资源区映射列 + 弹窗下拉） ---------- */
const zones = ref<Option[]>([]);
const rawZones = ref<CloudZone[]>([]);
async function loadReference() {
  try {
    const zoneRows = (await getCloudZoneList()) as CloudZone[];
    rawZones.value = zoneRows;
    zones.value = zoneRows.map((z) => ({ id: z.id!, label: z.zone_name }));
  } catch {
    message.error('加载失败');
  }
}
function getZone(zoneId: number) {
  return rawZones.value.find((zone) => zone.id === zoneId);
}

// 云平台后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
async function queryPlatforms(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = (await getCloudPlatformList()) as Platform[];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((p) =>
        [p.platform_name, p.platform_code, p.description]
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
        componentProps: {
          allowClear: true,
          placeholder: '搜索平台名称、编码或描述',
        },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'platform_name', title: '平台名称' },
      { field: 'platform_code', title: '平台编码' },
      {
        field: 'zone_id',
        title: '所属云资源区',
        slots: { default: 'zone' },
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
    proxyConfig: { ajax: { query: queryPlatforms } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Platform>,
  gridEvents: {},
});

onMounted(() => {
  void loadReference();
});
// keep-alive 标签页切回时刷新，云资源区在其他页面增改后下拉不会过期
onActivated(() => {
  gridApi.query();
  void loadReference();
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const form = ref<Platform>({
  description: '',
  platform_code: '',
  platform_name: '',
  zone_id: 0,
});

async function openCreate() {
  // 页面是 keep-alive 缓存的，资源区可能在别的标签页刚创建，先重新拉取再校验
  await loadReference();
  if (zones.value.length === 0) {
    message.warning('请先为服务商创建云资源区');
    return;
  }
  editingId.value = undefined;
  form.value = {
    description: '',
    platform_code: '',
    platform_name: '',
    zone_id: zones.value[0]!.id,
  };
  modalVisible.value = true;
}
async function openEdit(row: Platform) {
  await loadReference();
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  if (!form.value.zone_id) {
    message.warning('请选择云资源区');
    return;
  }
  if (editingId.value) {
    await updateCloudPlatform(editingId.value, form.value as any);
    message.success('更新成功');
  } else {
    await createCloudPlatform(form.value as any);
    message.success('创建成功');
  }
  modalVisible.value = false;
  gridApi.query();
}
async function handleDelete(row: Platform) {
  await deleteCloudPlatform(row.id!);
  message.success('删除成功');
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header
      title="云平台管理"
      sub-title="管理各云资源区下的云平台"
      style="margin-bottom: 12px; padding: 0"
    />
    <Grid table-title="云平台">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建云平台',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:cloud-platform:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #zone="{ row }">
        {{ getZone(row.zone_id)?.zone_name || '-' }}
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:cloud-platform:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:cloud-platform:delete'],
              popConfirm: {
                title: '确认删除该云平台?',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal
      v-model:open="modalVisible"
      :title="editingId ? '编辑云平台' : '新建云平台'"
      @ok="handleSubmit"
      width="500px"
    >
      <a-form layout="vertical">
        <a-form-item label="平台名称" required
          ><a-input
            v-model:value="form.platform_name"
            placeholder="政务云生产平台"
        /></a-form-item>
        <a-form-item label="编码" required
          ><a-input v-model:value="form.platform_code" placeholder="gov-production"
        /></a-form-item>
        <a-form-item label="所属云资源区" required
          ><a-select
            v-model:value="form.zone_id"
            :options="
              zones.map((v) => ({ value: v.id, label: v.label }))
            "
            placeholder="请选择服务商下的云资源区"
        /></a-form-item>
        <a-form-item label="描述"
          ><a-textarea v-model:value="form.description"
        /></a-form-item>
      </a-form>
    </a-modal>
  </Page>
</template>
