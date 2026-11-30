<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { computed, onActivated, onMounted, ref } from 'vue';
import { useRoute } from 'vue-router';

import { Page } from '@vben/common-ui';
import { useUserStore } from '@vben/stores';

import { Input, message, Select, Textarea } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { startFlowInstance } from '#/api/asset-ops/flow';
import { getBusinessApplicationList } from '#/api/scan/business-application';
import {
  approveTicket,
  deliverTicket,
  getResourceTicketList,
} from '#/api/scan/resource-ticket';

import FlowActionModal from '../components/FlowActionModal.vue';
import {
  resolveFlowDefinitionByName,
  useFlowTicket,
} from '../composables/useFlowTicket';

interface NetworkTicket {
  id?: number;
  created_by?: string;
  applicant_user_id?: number;
  ecs_name?: string;
  ticket_status?: string;
  risk_level?: string;
  applicant_name?: string;
  application_name?: string;
  fw_firewall_name?: string;
  fw_source_zone?: string;
  fw_source_address?: string;
  fw_dest_zone?: string;
  fw_dest_address?: string;
  fw_dest_port?: string;
  fw_protocol?: string;
  fw_direction?: string;
  fw_valid_until?: string;
  created_at?: string;
  approve_comment?: string;
  flowInstanceId?: number;
  flowStatus?: string;
}

const data = ref<NetworkTicket[]>([]);
const modalVisible = ref(false);
const submitting = ref(false);
const applications = ref<any[]>([]);

const activeTab = ref('pending');

const form = ref({
  ecs_name: '',
  application_id: undefined as number | undefined,
  application_name: '',

  applicant_user_id: undefined as number | undefined,
  applicant_name: '',
  fw_firewall_name: '',
  fw_source_zone: '',
  fw_source_address: '',
  fw_source_port: '',
  fw_dest_zone: '',
  fw_dest_address: '',
  fw_dest_port: '',
  fw_protocol: 'TCP',
  fw_direction: '正向',
  fw_valid_until: '',
  remarks: '',
  department: '',
  supervisorUsername: '',
});

const statusMap: Record<string, { color: string; label: string }> = {
  pending_approval: { color: 'orange', label: '待审批' },
  pending_delivery: { color: 'purple', label: '待下发' },
  delivered: { color: 'green', label: '已下发' },
  rejected: { color: 'red', label: '已拒绝' },
};

const userStore = useUserStore();

/* ---------- 原生流程审批（本页直审，待办匹配） ---------- */
const {
  actionLabel,
  flowAction,
  loadFlowTodos,
  openFlowAction,
  submitFlowAction,
  todoFor,
} = useFlowTicket<NetworkTicket>({ onChanged: () => gridApi.query() });

const tabs = [
  { key: 'mine', label: '我的申请', statuses: [] },
  { key: 'approval', label: '待审批', statuses: ['pending_approval'] },
  { key: 'deploy', label: '待下发', statuses: ['pending_delivery'] },
  { key: 'completed', label: '已完成', statuses: ['delivered', 'rejected'] },
  { key: 'all', label: '全部', statuses: [] },
];

const filteredTickets = computed(() => {
  const tab = tabs.find((item) => item.key === activeTab.value);
  if (!tab) return data.value;
  if (tab.key === 'mine') {
    const uid = userStore.userInfo?.id;
    return data.value.filter((t: any) => t.applicant_user_id === uid || t.created_by === userStore.userInfo?.username);
  }
  if (!tab.statuses.length) return data.value;
  return data.value.filter((ticket) => tab.statuses.includes(ticket.ticket_status || ''));
});

/* ---------- 表格（数据 = 页签过滤 + 本地切片分页） ---------- */
async function queryTickets(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, any>,
) {
  // 每次查询重拉工单 + 参考数据 + 待办，与 fetchData 同源。
  await fetchData();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const rows = filteredTickets.value.filter((t: any) =>
    keyword
      ? [t.ecs_name, t.fw_source_address, t.fw_dest_address, t.applicant_name]
          .filter(Boolean)
          .some((value) => String(value).toLowerCase().includes(keyword))
      : true,
  );
  const start = (page.currentPage - 1) * page.pageSize;
  return {
    list: rows.slice(start, start + page.pageSize),
    total: rows.length,
  };
}

const [Grid, gridApi] = useVbenVxeGrid({
  formOptions: {
    schema: [
      {
        component: 'Input',
        componentProps: {
          allowClear: true,
          placeholder: '搜索策略单、地址或申请人',
        },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'checkbox', width: 40 },
      { type: 'seq', width: 50, title: '序号' },
      { field: 'ecs_name', title: '策略单名称', minWidth: 180 },
      { field: 'application_name', title: '归属应用', minWidth: 120 },
      { field: 'fw_firewall_name', title: '防火墙', minWidth: 100 },
      { field: 'addresses', title: '源地址 → 目的地址', minWidth: 240, slots: { default: 'addresses' } },
      { field: 'fw_dest_port', title: '端口', width: 80 },
      { field: 'fw_protocol', title: '协议', width: 70 },
      { field: 'risk_level', title: '风险', width: 90, slots: { default: 'risk' } },
      { field: 'ticket_status', title: '状态', width: 90, slots: { default: 'status' } },
      { field: 'applicant_name', title: '申请人', width: 90 },
      { field: 'created_at', title: '申请日期', width: 105 },
      {
        field: 'action',
        title: '操作',
        width: 220,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryTickets } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<NetworkTicket>,
  gridEvents: {},
});

async function fetchData() {
  try {
    const [tickets, appRows] = await Promise.all([
      getResourceTicketList(),
      getBusinessApplicationList(),
      // 待办独立拉取（内部 catch，失败不阻塞列表）
      loadFlowTodos(),
    ]);
    const all = tickets as any[];
    // 原生流程路径落单 ticketType=network_change（0067 种子流程），与存量
    // create 类网络工单一并展示。
    data.value = all.filter(
      (ticket) =>
        ticket.resource_type === 'network' &&
        ['create', 'network_change'].includes(ticket.ticket_type || ''),
    );
    applications.value = appRows as any;
  } catch {
    message.error('加载失败');
  }
}
const route = useRoute();

onMounted(async () => {
  gridApi.query();
  // 闭环入口：从网络策略台账跳转，预填该策略字段发起变更申请。
  const fromPolicy = Number(route.query.fromPolicy);
  if (fromPolicy) {
    const { getNetworkPolicyList } = await import('#/api/scan/network-policy');
    const list = (await getNetworkPolicyList().catch(() => [])) as any[];
    const policy = list.find((item) => item.id === fromPolicy);
    if (policy) {
      await fetchData(); // 应用列表等参考数据先就位（含工单/待办）
      openCreate();
      form.value.ecs_name = policy.ecs_name || '';
      form.value.fw_firewall_name = policy.fw_firewall_name || '';
      form.value.fw_source_zone = policy.fw_source_zone || '';
      form.value.fw_source_address = policy.fw_source_address || '';
      form.value.fw_dest_zone = policy.fw_dest_zone || '';
      form.value.fw_dest_address = policy.fw_dest_address || '';
      form.value.fw_dest_port = policy.fw_dest_port || '';
      form.value.fw_protocol = policy.fw_protocol || 'TCP';
      form.value.fw_direction = policy.fw_direction || '正向';
      form.value.fw_valid_until = policy.fw_valid_until || '';
      // 归属应用按名称回填（表单以 application_id 为准）
      const app = applications.value.find(
        (item) => item.name === policy.application_name,
      );
      if (app) {
        form.value.application_id = app.id;
        form.value.application_name = app.name;
      }
    }
  }
});
onActivated(() => gridApi.query());

function openCreate() {
  form.value = {
    ecs_name: '',
    application_id: undefined,
    application_name: '',
    applicant_user_id: undefined,
    applicant_name: '',
    fw_firewall_name: '',
    fw_source_zone: '',
    fw_source_address: '',
    fw_source_port: '',
    fw_dest_zone: '',
    fw_dest_address: '',
    fw_dest_port: '',
    fw_protocol: 'TCP',
    fw_direction: '正向',
    fw_valid_until: '',
    remarks: '',
    department: '',
    supervisorUsername: '',
  };
  modalVisible.value = true;
}

function changeApplication(appId: number) {
  const app = applications.value.find((item) => item.id === appId);
  form.value.application_id = appId;
  form.value.application_name = app?.name || '';
}



async function handleSubmit() {
  if (!form.value.ecs_name.trim()) {
    message.warning('请输入策略单名称');
    return;
  }
  if (!form.value.fw_dest_address.trim() || !form.value.fw_dest_port.trim()) {
    message.warning('请填写目的地址和端口');
    return;
  }
  // 原生流程：按名字定位启用中的「网络策略申请流程」（0067 种子）。
  const definitionId = await resolveFlowDefinitionByName('网络策略申请流程');
  if (!definitionId) return;
  const applicantName =
    userStore.userInfo?.nickname || userStore.userInfo?.username || '';
  submitting.value = true;
  try {
    await startFlowInstance({
      definitionId,
      title: `${applicantName} 网络策略申请 ${form.value.ecs_name}`,
      payload: {
        applicantName,
        department: form.value.department.trim(),
        supervisorUsername: form.value.supervisorUsername.trim(),
        ecsName: form.value.ecs_name.trim(),
        fwSourceZone: form.value.fw_source_zone.trim(),
        fwSourceAddress: form.value.fw_source_address.trim(),
        fwSourcePort: form.value.fw_source_port.trim(),
        fwFirewallName: form.value.fw_firewall_name.trim(),
        fwDestZone: form.value.fw_dest_zone.trim(),
        fwDestAddress: form.value.fw_dest_address.trim(),
        fwDestPort: form.value.fw_dest_port.trim(),
        fwProtocol: form.value.fw_protocol,
        fwDirection: form.value.fw_direction,
        fwValidUntil: form.value.fw_valid_until,
        reason: form.value.remarks,
      },
    });
    message.success('策略申请已提交流程审批（我的待办/流程实例处理）');
    modalVisible.value = false;
    gridApi.query();
  } finally {
    submitting.value = false;
  }
}

async function handleApprove(ticket: NetworkTicket, approved: boolean) {
  const result: any = await approveTicket(ticket.id!, {
    approved,
    comment: approved ? '审批通过' : '审批拒绝',
  });
  message.success(result?.message || '操作成功');
  gridApi.query();
}

async function handleDeliver(ticket: NetworkTicket) {
  await deliverTicket(ticket.id!, { comment: '策略已下发设备' });
  message.success('策略已下发，台账已登记');
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header
      title="网络策略工单"
      sub-title="防火墙策略申请、审批与下发"
      style="padding: 0; margin-bottom: 16px"
    />
    <a-tabs v-model:active-key="activeTab" @change="gridApi.query()">
      <a-tab-pane v-for="tab in tabs" :key="tab.key">
        <template #tab>{{ tab.label }}
          <a-badge
            :count="tab.statuses.length ? data.filter(ticket=>tab.statuses.includes(ticket.ticket_status || '')).length : data.length"
            :number-style="{ backgroundColor: '#8c8c8c' }"
          />
        </template>
      </a-tab-pane>
    </a-tabs>

      <Grid table-title="网络策略工单">
        <template #toolbar-tools>
          <TableAction
            :actions="[
              {
                label: '策略申请',
                type: 'primary',
                icon: ACTION_ICON.ADD,
                auth: ['infra:resource-ticket:create'],
                onClick: openCreate,
              },
            ]"
          />
        </template>
        <template #addresses="{ row }">
          {{ row.fw_source_address || '-' }} → {{ row.fw_dest_address || '-' }}
        </template>
        <template #risk="{ row }">
          <a-tag :color="row.risk_level === 'high' ? 'red' : 'default'">
            {{ row.risk_level === 'high' ? '高危端口' : '正常' }}
          </a-tag>
        </template>
        <template #status="{ row }">
          <a-tag :color="statusMap[row.ticket_status || '']?.color || 'default'">
            {{ statusMap[row.ticket_status || '']?.label || row.ticket_status }}
          </a-tag>
        </template>
        <template #action="{ row }">
          <a-space :size="4">
            <template v-if="row.ticket_status === 'pending_approval'">
              <template v-if="row.flowStatus === 'running' && todoFor(row)">
                <a-button
                  v-access:code="['infra:resource-ticket:approve']"
                  type="link"
                  size="small"
                  @click="openFlowAction(row, 'approve')"
                >
                  流程通过
                </a-button>
                <a-button
                  v-access:code="['infra:resource-ticket:approve']"
                  type="link"
                  size="small"
                  danger
                  @click="openFlowAction(row, 'reject')"
                >
                  流程拒绝
                </a-button>
              </template>
              <a-tooltip
                v-else-if="row.flowStatus === 'running'"
                title="原生流程审批中，由步骤办理人处理（流程实例 / 我的待办）"
              >
                <a-tag color="blue">流程审批中</a-tag>
              </a-tooltip>
              <template v-else>
                <a-button
                  v-access:code="['infra:resource-ticket:approve']"
                  type="link"
                  size="small"
                  @click="handleApprove(row, true)"
                >
                  审批通过
                </a-button>
                <a-popconfirm
                  title="确认拒绝该策略申请?"
                  @confirm="handleApprove(row, false)"
                >
                  <a-button
                    v-access:code="['infra:resource-ticket:approve']"
                    type="link"
                    size="small"
                    danger
                  >
                    拒绝
                  </a-button>
                </a-popconfirm>
              </template>
            </template>
            <a-popconfirm
              v-if="row.ticket_status === 'pending_delivery'"
              title="确认已在防火墙设备下发该策略?"
              @confirm="handleDeliver(row)"
            >
              <a-button
                v-access:code="['infra:resource-ticket:deliver']"
                type="link"
                size="small"
              >
                确认下发
              </a-button>
            </a-popconfirm>
          </a-space>
        </template>
    </Grid>

      <!-- 流程审批弹窗（本页直审） -->
      <FlowActionModal
        v-model:comment="flowAction.comment"
        v-model:open="flowAction.visible"
        :placeholder="
          flowAction.mode === 'reject' ? '拒绝原因' : '审批备注（可选）'
        "
        :required="flowAction.mode === 'reject'"
        :title="`${actionLabel(flowAction.mode)}：${flowAction.title}`"
        @ok="submitFlowAction"
      />

      <!-- eslint-disable-next-line vue/no-v-html -->
      <a-modal
        v-model:open="modalVisible"
        title="网络策略申请"
        :confirm-loading="submitting"
        width="760px"
        @ok="handleSubmit"
      >
        <a-form layout="vertical">
          <a-row :gutter="16">
            <a-col :span="12">
              <a-form-item label="策略单名称" required>
                <Input
                  v-model:value="form.ecs_name"
                  placeholder="如 OA系统-开放443端口"
                />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="归属应用" required>
                <Select
                  v-model:value="form.application_id"
                  :options="applications.map((a) => ({ value: a.id, label: a.name }))"
                  placeholder="请选择已登记的业务应用"
                  show-search
                  option-filter-prop="label"
                  @update:value="(v: any) => changeApplication(Number(v))"
                />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="申请人（当前登录人）">
                <Input :value="userStore.userInfo?.nickname || userStore.userInfo?.username" disabled />
              </a-form-item>
            </a-col>

            <a-col :span="8">
              <a-form-item label="防火墙">
                <Input v-model:value="form.fw_firewall_name" placeholder="如 FW-核心" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="源安全区域">
                <Input v-model:value="form.fw_source_zone" placeholder="如 办公区" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="目的安全区域">
                <Input v-model:value="form.fw_dest_zone" placeholder="如 服务器区" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="源地址" required>
                <Input
                  v-model:value="form.fw_source_address"
                  placeholder="如 10.0.0.0/24"
                />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="目的地址" required>
                <Input
                  v-model:value="form.fw_dest_address"
                  placeholder="如 10.0.1.10"
                />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="源端口">
                <Input v-model:value="form.fw_source_port" placeholder="任意" />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="目的端口" required>
                <Input v-model:value="form.fw_dest_port" placeholder="如 443 或 8000-8010" />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="协议">
                <Select v-model:value="form.fw_protocol">
                  <a-select-option value="TCP">TCP</a-select-option>
                  <a-select-option value="UDP">UDP</a-select-option>
                  <a-select-option value="ANY">ANY</a-select-option>
                </Select>
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="方向">
                <Select v-model:value="form.fw_direction">
                  <a-select-option value="正向">正向</a-select-option>
                  <a-select-option value="反向">反向</a-select-option>
                </Select>
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="有效期至">
                <Input v-model:value="form.fw_valid_until" placeholder="如 2027-12-31" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="部门（流程通知用）">
                <Input v-model:value="form.department" placeholder="所属部门" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="部门主管账号（可选）">
                <Input
                  v-model:value="form.supervisorUsername"
                  placeholder="留空由系统管理员审批"
                />
              </a-form-item>
            </a-col>
            <a-col :span="24">
              <a-form-item label="申请说明">
                <Textarea v-model:value="form.remarks" :rows="2" />
              </a-form-item>
            </a-col>
          </a-row>
        </a-form>
      </a-modal>
  </Page>
</template>
