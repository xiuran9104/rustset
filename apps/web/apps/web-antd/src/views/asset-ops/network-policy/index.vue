<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { NetworkPolicy } from '#/api/scan/network-policy';

import { onActivated, onMounted, ref } from 'vue';

import { Page } from '@vben/common-ui';
import { downloadFileFromBlobPart } from '@vben/utils';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { getBusinessApplicationList } from '#/api/scan/business-application';
import {
  createNetworkPolicy,
  deleteNetworkPolicy,
  downloadNetworkPolicyImportTemplate,
  exportNetworkPolicyCsv,
  getNetworkPolicyList,
  importNetworkPolicyCsv,
  recheckNetworkPolicyRisks,
  updateNetworkPolicy,
} from '#/api/scan/network-policy';

const defaultForm = () => ({
  action: 'allow',
  applicant: '',
  application_date: '',
  application_id: undefined as number | undefined,
  delivery_date: '',
  destination_ip: '',
  destination_organization: '',
  destination_project: '',
  destination_security_zone: '',
  firewall_name: '',
  implementer: '',
  implementation_date: '',
  service_port: '',
  source_ip: '',
  source_organization: '',
  source_project: '',
  source_security_zone: '',
  traffic_direction: '正向',
});

const applications = ref<any[]>([]);
async function loadApplications() {
  applications.value = (await getBusinessApplicationList()) as any;
}
function applicationName(id?: number) {
  return applications.value.find((item) => item.id === id)?.name || '-';
}

const activeTab = ref('active');

// 网络策略后端为全量 list 接口：query 内按关键字 + 归档状态过滤后切片分页。
async function queryPolicies(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, any>,
) {
  const all = (await getNetworkPolicyList()) as NetworkPolicy[];
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const wantedStatus = activeTab.value === 'active' ? 0 : 1;
  const filtered = all.filter((item: any) => {
    if ((item.status ?? 0) !== wantedStatus) return false;
    if (!keyword) return true;
    return [
      item.firewall_name,
      item.source_ip,
      item.destination_ip,
      item.source_organization,
      item.destination_organization,
      item.applicant,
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
          placeholder: '搜索防火墙/IP/单位/申请人',
        },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50, fixed: 'left' },
      { field: 'application_id', title: '归属应用', width: 130, slots: { default: 'application' } },
      { field: 'firewall_name', title: '防火墙', width: 110, fixed: 'left' },
      { field: 'source_ip', title: '源IP', width: 130, slots: { default: 'sourceIp' } },
      { field: 'source_organization', title: '源单位', width: 140, showOverflow: true },
      { field: 'destination_ip', title: '目的IP', width: 130, slots: { default: 'destIp' } },
      { field: 'destination_organization', title: '目的单位', width: 140, showOverflow: true },
      { field: 'service_port', title: '服务端口', width: 100 },
      { field: 'high_risk_count', title: '高风险预警', width: 105, slots: { default: 'riskCount' } },
      { field: 'traffic_direction', title: '流量方向', width: 85 },
      { field: 'action', title: '动作', width: 75, slots: { default: 'action' } },
      { field: 'applicant', title: '申请人', width: 85 },
      { field: 'application_date', title: '申请日期', width: 105 },
      { field: 'implementer', title: '开通人', width: 85 },
      { field: 'implementation_date', title: '开通日期', width: 105 },
      { field: 'delivery_date', title: '交付日期', width: 105 },
      { field: 'status', title: '状态', width: 80, slots: { default: 'status' } },
      {
        field: 'action-bar',
        title: '操作',
        width: 170,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryPolicies } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<NetworkPolicy>,
  gridEvents: {},
});

onMounted(() => {
  void loadApplications();
});
onActivated(() => {
  gridApi.query();
  void loadApplications();
});

/* ---------- 工具栏动作 ---------- */
const riskChecking = ref(false);
async function handleRiskRecheck() {
  riskChecking.value = true;
  try {
    const result = await recheckNetworkPolicyRisks();
    message.success(
      `已检查 ${result.policiesChecked} 条策略，匹配 ${result.warningsMatched} 条高风险端口预警`,
    );
    gridApi.query();
  } finally {
    riskChecking.value = false;
  }
}
async function handleExportCsv() {
  const data = await exportNetworkPolicyCsv();
  downloadFileFromBlobPart({ fileName: 'network-policies.csv', source: data });
}
async function handleTemplate() {
  const data = await downloadNetworkPolicyImportTemplate();
  downloadFileFromBlobPart({
    fileName: 'network-policies-import-template.csv',
    source: data,
  });
}
async function handleImportCsv(file: File) {
  const result: any = await importNetworkPolicyCsv(file);
  message.success(
    `导入完成：成功 ${result.created || 0} 条，失败 ${result.failed || 0} 条`,
  );
  gridApi.query();
  return false;
}

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const form = ref(defaultForm());

function openCreate() {
  editingId.value = undefined;
  form.value = defaultForm();
  modalVisible.value = true;
}
function openEdit(row: NetworkPolicy) {
  editingId.value = row.id;
  form.value = { ...row } as any;
  modalVisible.value = true;
}
async function handleSubmit() {
  try {
    if (editingId.value) {
      await updateNetworkPolicy(editingId.value, form.value as any);
      message.success('更新成功');
    } else {
      await createNetworkPolicy(form.value as any);
      message.success('创建成功');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch {
    message.error('保存失败');
  }
}
async function handleDelete(row: NetworkPolicy) {
  await deleteNetworkPolicy(row.id!);
  message.success('删除成功');
  gridApi.query();
}
async function toggleArchive(row: NetworkPolicy) {
  const next = (row.status ?? 0) === 0 ? 1 : 0;
  await updateNetworkPolicy(row.id!, { ...row, status: next } as any);
  message.success(next === 1 ? '已归档（记录保留）' : '已恢复在用');
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header
      title="网络策略台账"
      sub-title="防火墙开通与交付记录（来源：资产采集表·网络策略排查整改表）"
      style="margin-bottom: 12px; padding: 0"
    />
    <a-tabs v-model:active-key="activeTab" size="small" @change="gridApi.query()">
      <a-tab-pane key="active" tab="在用" />
      <a-tab-pane key="archived" tab="已归档" />
    </a-tabs>
    <Grid table-title="网络策略">
      <template #toolbar-tools>
        <a-space>
          <TableAction
            :actions="[
              {
                label: '新增策略',
                type: 'primary',
                icon: ACTION_ICON.ADD,
                auth: ['infra:network-policy:create'],
                onClick: openCreate,
              },
              {
                label: '重新匹配风险',
                type: 'primary',
                icon: ACTION_ICON.REFRESH,
                auth: ['infra:network-policy:update'],
                ifShow: !riskChecking,
                onClick: handleRiskRecheck,
              },
              {
                label: '导出 CSV',
                type: 'primary',
                icon: ACTION_ICON.DOWNLOAD,
                auth: ['infra:network-policy:query'],
                onClick: handleExportCsv,
              },
              {
                label: '下载模板',
                type: 'primary',
                icon: ACTION_ICON.DOWNLOAD,
                auth: ['infra:network-policy:create'],
                onClick: handleTemplate,
              },
            ]"
          />
          <a-upload
            :show-upload-list="false"
            accept=".csv,text/csv"
            :before-upload="handleImportCsv"
          >
            <a-button v-access:code="['infra:network-policy:create']">
              导入 CSV
            </a-button>
          </a-upload>
        </a-space>
      </template>
      <template #application="{ row }">{{ applicationName(row.application_id) }}</template>
      <template #sourceIp="{ row }">
        <div style="font-size: 12px; color: var(--ant-color-text-secondary)">
          {{ row.source_security_zone }}
        </div>
        {{ row.source_ip }}
      </template>
      <template #destIp="{ row }">
        <div style="font-size: 12px; color: var(--ant-color-text-secondary)">
          {{ row.destination_security_zone }}
        </div>
        {{ row.destination_ip }}
      </template>
      <template #riskCount="{ row }">
        <a-badge
          v-if="row.high_risk_count"
          :count="row.high_risk_count"
          :overflow-count="99"
        />
        <span v-else style="color: var(--ant-color-text-tertiary)">无</span>
      </template>
      <template #action="{ row }">
        <a-tag :color="row.action === 'allow' ? 'green' : 'red'">
          {{ row.action === 'allow' ? '允许' : '拒绝' }}
        </a-tag>
      </template>
      <template #status="{ row }">
        <a-tag :color="(row.status ?? 0) === 0 ? 'green' : 'default'">
          {{ (row.status ?? 0) === 0 ? '在用' : '已归档' }}
        </a-tag>
      </template>
      <template #action-bar="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:network-policy:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: (row.status ?? 0) === 0 ? '归档' : '恢复',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:network-policy:update'],
              onClick: toggleArchive.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:network-policy:delete'],
              popConfirm: {
                title: '确认删除该策略记录?',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal
      v-model:open="modalVisible"
      :title="editingId ? '编辑网络策略' : '新增网络策略'"
      width="860px"
      @ok="handleSubmit"
    >
      <a-form v-if="form" layout="vertical">
        <a-divider orientation="left" orientation-margin="0">端点与防火墙</a-divider>
        <a-row :gutter="16">
          <a-col :span="8">
            <a-form-item label="归属应用" required>
              <a-select
                v-model:value="form.application_id"
                :options="applications.map((a) => ({ value: a.id, label: a.name }))"
                placeholder="请选择业务应用"
                show-search
                option-filter-prop="label"
              />
            </a-form-item>
            <a-form-item label="防火墙" required>
              <a-input v-model:value="form.firewall_name" placeholder="例如：核心防火墙-A" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="源安全域" required>
              <a-input v-model:value="form.source_security_zone" placeholder="例如：互联网域" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="目的安全域名" required>
              <a-input v-model:value="form.destination_security_zone" placeholder="例如：服务器域" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="源IP" required>
              <a-input v-model:value="form.source_ip" placeholder="支持网段，如 10.0.0.0/24" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="目的IP" required>
              <a-input v-model:value="form.destination_ip" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="服务端口" required extra="保存后自动匹配高风险端口并生成租户风险预警">
              <a-input v-model:value="form.service_port" placeholder="如 22,443、8080-8090、tcp/3389" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="源端IP所属单位" required>
              <a-input v-model:value="form.source_organization" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="源端IP所属项目" required>
              <a-input v-model:value="form.source_project" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="目的IP所属单位" required>
              <a-input v-model:value="form.destination_organization" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="目的IP所属项目" required>
              <a-input v-model:value="form.destination_project" />
            </a-form-item>
          </a-col>
        </a-row>
        <a-divider orientation="left" orientation-margin="0">申请与动作</a-divider>
        <a-row :gutter="16">
          <a-col :span="8">
            <a-form-item label="申请人" required>
              <a-input v-model:value="form.applicant" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="申请日期" required>
              <a-date-picker v-model:value="form.application_date" value-format="YYYY-MM-DD" style="width: 100%" />
            </a-form-item>
          </a-col>
          <a-col :span="4">
            <a-form-item label="流量方向">
              <a-select v-model:value="form.traffic_direction">
                <a-select-option value="正向">正向</a-select-option>
                <a-select-option value="反向">反向</a-select-option>
              </a-select>
            </a-form-item>
          </a-col>
          <a-col :span="4">
            <a-form-item label="动作">
              <a-select v-model:value="form.action">
                <a-select-option value="allow">允许</a-select-option>
                <a-select-option value="deny">拒绝</a-select-option>
              </a-select>
            </a-form-item>
          </a-col>
        </a-row>
        <a-divider orientation="left" orientation-margin="0">开通与交付</a-divider>
        <a-row :gutter="16">
          <a-col :span="8">
            <a-form-item label="开通人">
              <a-input v-model:value="form.implementer" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="开通日期">
              <a-date-picker v-model:value="form.implementation_date" value-format="YYYY-MM-DD" style="width: 100%" />
            </a-form-item>
          </a-col>
          <a-col :span="8">
            <a-form-item label="交付日期">
              <a-date-picker v-model:value="form.delivery_date" value-format="YYYY-MM-DD" style="width: 100%" />
            </a-form-item>
          </a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Page>
</template>
