<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanBusinessApplicationApi } from '#/api/scan/business-application';
import type { SystemUserApi } from '#/api/system/user';

import { onActivated, onMounted, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { Card, message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  addApplicationEndpoint,
  createBusinessApplication,
  deleteBusinessApplication,
  getApplicationEndpoints,
  getBusinessApplicationList,
  updateBusinessApplication,
} from '#/api/scan/business-application';
import { getCloudResourceList } from '#/api/scan/cloud-resource';
import { getPhysicalResourceList } from '#/api/scan/physical-resource';
import { getSimpleUserList } from '#/api/system/user';
import { DeptTreeSelect } from '#/views/system/dept/components';
import { useDeptTreeFilter } from '../composables/useDeptTreeFilter';

interface App {
  description?: string;
  id?: number;
  name: string;
  owner_user_id?: number;
  status?: number;
}

/* ---------- 参考数据：用户（负责人映射 + 表单下拉）、云/物理资产（计数列） ---------- */
const users = ref<SystemUserApi.User[]>([]);
const cloudResources = ref<{ application_id?: number }[]>([]);
const physicalResources = ref<{ application_id?: number }[]>([]);
// 用户参考数据走 simple-list（全量、无 200 条截断），替代 getUserPage(500)
async function loadReference() {
  try {
    const [userRows, cloudRows, physicalRows] = await Promise.all([
      getSimpleUserList(),
      getCloudResourceList(),
      getPhysicalResourceList(),
    ]);
    users.value = userRows;
    cloudResources.value = cloudRows;
    physicalResources.value = physicalRows;
  } catch {
    message.error('加载失败');
  }
}
function ownerName(id?: number) {
  const u = users.value.find((item) => item.id === id);
  return u?.nickname || u?.username || '-';
}
function assetCount(
  appId: number | undefined,
  rows: { application_id?: number }[],
) {
  return rows.filter((item) => item.application_id === appId).length;
}

const activeTab = ref('active');

/* ---------- 部门树筛选（0083，同用户管理交互：本部门 + 子孙） ---------- */
const { matchesDept, selectDept, selectUnassigned, unassignedOnly } = useDeptTreeFilter();
async function handleDeptSelect(dept?: any) {
  await selectDept(dept);
  gridApi.query();
}

// 业务应用后端为全量 list 接口：query 内按部门子树 + 归档状态（tab）+
// 关键字过滤后切片分页（行经 compat 转下划线键：部门字段为 dept_id）。
async function queryApps(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = (await getBusinessApplicationList()) as App[];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const wantedStatus = activeTab.value === 'active' ? 0 : 1;
  const filtered = all.filter((item) => {
    if (!matchesDept(item, 'dept_id')) return false;
    if ((item.status ?? 0) !== wantedStatus) return false;
    if (!keyword) return true;
    return [item.name, item.description]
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
        componentProps: { allowClear: true, placeholder: '搜索应用名称或描述' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'checkbox', width: 40 },
      { type: 'seq', title: '序号', width: 50 },
      { field: 'name', title: '名称' },
      {
        field: 'status',
        title: '状态',
        width: 85,
        slots: { default: 'status' },
      },
      {
        field: 'owner_user_id',
        title: '负责人',
        width: 110,
        slots: { default: 'owner' },
      },
      { title: '云资产', width: 85, slots: { default: 'cloudCount' } },
      { title: '物理资产', width: 85, slots: { default: 'physicalCount' } },
      { field: 'description', title: '描述' },
      {
        field: 'action',
        title: '操作',
        width: 280,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryApps } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<App>,
  gridEvents: {},
});

onMounted(() => {
  void loadReference();
});
// keep-alive 标签页切回时刷新，资源归属与负责人参考数据不会过期
onActivated(() => {
  gridApi.query();
  void loadReference();
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const form = ref<App>({ description: '', name: '' });

function openCreate() {
  editingId.value = undefined;
  form.value = {
    description: '',
    name: '',
    owner_user_id: undefined,
    status: 0,
  };
  modalVisible.value = true;
}
function openEdit(row: App) {
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  if (editingId.value) {
    await updateBusinessApplication(editingId.value, form.value as any);
    message.success('更新成功');
  } else {
    await createBusinessApplication(form.value as any);
    message.success('创建成功');
  }
  modalVisible.value = false;
  gridApi.query();
}
async function toggleArchive(row: App) {
  const next = (row.status ?? 0) === 0 ? 1 : 0;
  await updateBusinessApplication(row.id!, { ...row, status: next } as any);
  message.success(next === 1 ? '已归档' : '已恢复在用');
  gridApi.query();
}
async function handleDelete(row: App) {
  await deleteBusinessApplication(row.id!);
  message.success('删除成功');
  gridApi.query();
}

/* ---------- 应用接口弹窗（沿用原结构） ---------- */
const epVisible = ref(false);
const epAppId = ref(0);
const endpoints = ref<ScanBusinessApplicationApi.ApplicationEndpoint[]>([]);
const epForm = ref({
  dest_ip: '',
  dest_port: '',
  domain: '',
  nat_ip: '',
  protocol: 'TCP',
});
async function openEndpoints(app: App) {
  epAppId.value = app.id!;
  endpoints.value = await getApplicationEndpoints(app.id!);
  epVisible.value = true;
}
async function addEp() {
  await addApplicationEndpoint(epAppId.value, epForm.value as any);
  message.success('接口添加成功');
  endpoints.value = await getApplicationEndpoints(epAppId.value);
}
</script>

<template>
  <Page auto-content-height>
    <div class="flex h-full w-full">
      <Card class="mr-6 h-full w-1/6">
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
        <div
          style="background: var(--ant-color-bg-container); border-radius: 8px; margin-bottom: 16px; padding: 8px 16px 0"
        >
          <a-tabs
            v-model:active-key="activeTab"
            size="small"
            @change="gridApi.query()"
          >
            <a-tab-pane key="active" tab="在用" />
            <a-tab-pane key="archived" tab="已归档" />
          </a-tabs>
        </div>
        <Grid table-title="业务应用">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建应用',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:business-application:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #status="{ row }">
        <a-tag :color="(row.status ?? 0) === 0 ? 'green' : 'default'">
          {{ (row.status ?? 0) === 0 ? '在用' : '已归档' }}
        </a-tag>
      </template>
      <template #owner="{ row }">{{ ownerName(row.owner_user_id) }}</template>
      <template #cloudCount="{ row }">
        <a-tag color="blue">{{ assetCount(row.id, cloudResources) }}</a-tag>
      </template>
      <template #physicalCount="{ row }">
        <a-tag color="cyan">{{ assetCount(row.id, physicalResources) }}</a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '接口',
              type: 'link',
              icon: ACTION_ICON.VIEW,
              onClick: openEndpoints.bind(null, row),
            },
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:business-application:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: (row.status ?? 0) === 0 ? '归档' : '恢复',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:business-application:update'],
              onClick: toggleArchive.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:business-application:delete'],
              popConfirm: {
                title: '确认删除?',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>
      </div>
    </div>

    <a-modal
      v-model:open="modalVisible"
      :title="editingId ? '编辑应用' : '新建应用'"
      @ok="handleSubmit"
      width="500px"
    >
      <a-form layout="vertical">
        <a-form-item label="名称" required
          ><a-input v-model:value="form.name"
        /></a-form-item>
        <a-form-item label="描述"
          ><a-textarea v-model:value="form.description"
        /></a-form-item>
        <a-form-item label="负责人"
          ><a-select
            v-model:value="form.owner_user_id"
            :options="
              users.map((u) => ({
                value: u.id,
                label: u.nickname || u.username,
              }))
            "
            placeholder="请选择负责人"
            show-search
            option-filter-prop="label"
            allow-clear
        /></a-form-item>
      </a-form>
    </a-modal>
    <a-modal
      v-model:open="epVisible"
      title="应用接口"
      width="700px"
      :footer="null"
    >
      <a-table
        :columns="[
          { title: '协议', dataIndex: 'protocol' },
          { title: '目标IP', dataIndex: 'dest_ip' },
          { title: 'NAT IP', dataIndex: 'nat_ip' },
          { title: '端口', dataIndex: 'dest_port' },
          { title: '域名', dataIndex: 'domain' },
        ]"
        :data-source="endpoints"
        row-key="id"
        size="small"
        :pagination="false"
        style="margin-bottom: 16px"
      />
      <a-divider>添加接口</a-divider>
      <a-form layout="inline">
        <a-form-item label="协议"
          ><a-select v-model:value="epForm.protocol" style="width: 100px"
            ><a-select-option value="TCP">TCP</a-select-option
            ><a-select-option value="UDP">UDP</a-select-option
            ><a-select-option value="HTTP">HTTP</a-select-option></a-select
          ></a-form-item
        >
        <a-form-item label="目标IP"
          ><a-input v-model:value="epForm.dest_ip" style="width: 130px"
        /></a-form-item>
        <a-form-item label="NAT IP"
          ><a-input v-model:value="epForm.nat_ip" style="width: 130px"
        /></a-form-item>
        <a-form-item label="端口"
          ><a-input v-model:value="epForm.dest_port" style="width: 80px"
        /></a-form-item>
        <a-form-item
          ><a-button
            v-access:code="['infra:business-application:update']"
            type="primary"
            @click="addEp"
            >添加</a-button
          ></a-form-item
        >
      </a-form>
    </a-modal>
  </Page>
</template>
