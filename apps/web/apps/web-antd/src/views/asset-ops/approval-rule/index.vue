<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ApprovalRule } from '#/api/scan/approval-rule';

import { ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  createApprovalRule,
  deleteApprovalRule,
  getApprovalRules,
  updateApprovalRule,
} from '#/api/scan/approval-rule';

const modalVisible = ref(false);
const editingId = ref<number>();
const form = ref<ApprovalRule>(defaultForm());

function defaultForm(): ApprovalRule {
  return {
    name: '', resourceType: '', maxCpuCores: null, maxMemoryGb: null,
    maxResourceCount: null, autoProvision: false, status: 0, remarks: '',
  };
}

function extractMessage(error: unknown, fallback: string) {
  return error instanceof Error && error.message ? error.message : fallback;
}

// 后端 /infra/approval-rule/page 仅接受 pageNo/pageSize（无名称/状态等过滤参数），
// 现有 api 封装固定拉取首页 100 条：query 内做关键字过滤 + 切片分页。
async function queryRules(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const pageResult = await getApprovalRules();
  const all = pageResult.list ?? [];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((rule) =>
        `${rule.name} ${rule.resourceType} ${rule.remarks ?? ''}`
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
        componentProps: { allowClear: true, placeholder: '搜索名称、资源类型或备注' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'name', title: '规则名称', minWidth: 160 },
      { field: 'resourceType', title: '资源类型', width: 110, slots: { default: 'resourceType' } },
      { field: 'maxCpuCores', title: 'CPU 上限', width: 95, slots: { default: 'maxCpuCores' } },
      { field: 'maxMemoryGb', title: '内存上限(GB)', width: 110, slots: { default: 'maxMemoryGb' } },
      { field: 'maxResourceCount', title: '数量上限', width: 95, slots: { default: 'maxResourceCount' } },
      { field: 'autoProvision', title: '自动开通', width: 90, slots: { default: 'autoProvision' } },
      { field: 'status', title: '状态', width: 80, slots: { default: 'status' } },
      { field: 'remarks', title: '备注', minWidth: 160 },
      {
        field: 'action',
        title: '操作',
        width: 150,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryRules } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<ApprovalRule>,
  gridEvents: {},
});

function openCreate() {
  editingId.value = undefined;
  form.value = defaultForm();
  modalVisible.value = true;
}
function openEdit(row: ApprovalRule) {
  editingId.value = row.id;
  form.value = { ...row };
  modalVisible.value = true;
}
async function handleSubmit() {
  try {
    if (editingId.value) {
      await updateApprovalRule(editingId.value, form.value);
      message.success('规则已更新');
    } else {
      await createApprovalRule(form.value);
      message.success('规则已创建');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch (error) {
    message.error(extractMessage(error, '保存失败'));
  }
}
async function handleDelete(row: ApprovalRule) {
  try {
    await deleteApprovalRule(row.id!);
    message.success('已删除');
    gridApi.query();
  } catch (error) {
    message.error(extractMessage(error, '删除失败'));
  }
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header
      title="审批规则"
      sub-title="资源工单自动审批阈值：命中的工单自动通过，开启自动开通后直接执行 OpenTofu 配置"
      style="margin-bottom:16px;padding:0"
    />
    <Grid table-title="审批规则">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建规则',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:approval-rule:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #resourceType="{ row }">
        <a-tag v-if="row.resourceType" color="blue">{{ row.resourceType }}</a-tag>
        <a-tag v-else>全部</a-tag>
      </template>
      <template #maxCpuCores="{ row }">{{ row.maxCpuCores ?? '不限' }}</template>
      <template #maxMemoryGb="{ row }">{{ row.maxMemoryGb ?? '不限' }}</template>
      <template #maxResourceCount="{ row }">{{ row.maxResourceCount ?? '不限' }}</template>
      <template #autoProvision="{ row }">
        <a-tag :color="row.autoProvision ? 'green' : 'default'">{{ row.autoProvision ? '开通' : '仅审批' }}</a-tag>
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
              auth: ['infra:approval-rule:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:approval-rule:delete'],
              popConfirm: {
                title: '确认删除该规则？',
                okText: '删除',
                cancelText: '取消',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal v-model:open="modalVisible" :title="editingId ? '编辑审批规则' : '新建审批规则'" @ok="handleSubmit" width="620px">
      <a-form v-if="form" layout="vertical">
        <a-row :gutter="16">
          <a-col :span="12"><a-form-item label="规则名称" required><a-input v-model:value="form.name" placeholder="例如：小规格自动开通" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="资源类型" extra="留空表示匹配全部类型"><a-input v-model:value="form.resourceType" placeholder="例如：ecs" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="CPU 核数上限"><a-input-number v-model:value="form.maxCpuCores" :min="1" style="width:100%" placeholder="不限" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="内存 GB 上限"><a-input-number v-model:value="form.maxMemoryGb" :min="1" style="width:100%" placeholder="不限" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="数量上限"><a-input-number v-model:value="form.maxResourceCount" :min="1" style="width:100%" placeholder="不限" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="自动开通"><a-switch v-model:checked="form.autoProvision" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="状态"><a-select v-model:value="form.status"><a-select-option :value="0">启用</a-select-option><a-select-option :value="1">停用</a-select-option></a-select></a-form-item></a-col>
          <a-col :span="24"><a-form-item label="备注"><a-textarea v-model:value="form.remarks" :rows="2" /></a-form-item></a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Page>
</template>
