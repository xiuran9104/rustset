<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { ref } from 'vue';

import { Page } from '@vben/common-ui';

import { Card, message, Select } from 'ant-design-vue';

import { useVbenVxeGrid } from '#/adapter/vxe-table';
import { requestClient } from '#/api/request';
import { fromInfraResponse } from '#/api/scan/compat';

interface AutomationConfig {
  automation_type: string;
  circuit_breaker_count: number;
  circuit_breaker_threshold: number;
  circuit_breaker_tripped: number;
  credential_ref?: null | number;
  enabled: number;
  id: number;
  last_executed_at?: string;
  last_result?: string;
  auto_revoke_orphans?: number;
  reconcile_enabled?: number;
  reconcile_interval_minutes?: number;
  scope_config?: null | string;
}

const configs = ref<AutomationConfig[]>([]);

interface AuditRow {
  action: string;
  automation_type: string;
  create_time: string;
  detail?: string;
  duration_ms?: number;
  id: number;
  result: string;
  ticket_id?: number;
}

const credVisible = ref(false);
const credSaving = ref(false);
const credForm = ref({ apiPassword: '', apiUsername: '', automationType: '' });
const testing = ref(false);
const testResult = ref('');
const scopeVisible = ref(false);
const scopeSaving = ref(false);
const scopeForm = ref({ configId: 0, endpoint: '', policyGroup: '', vendor: 'dry_run' });

const typeLabels: Record<string, string> = {
  cloud_provision: '云资产自动化',
  firewall_provision: '防火墙策略自动化',
};

const resultColors: Record<string, string> = {
  circuit_open: 'purple',
  executed: 'green',
  failed: 'red',
  skipped_manual: 'orange',
};

const resultLabels: Record<string, string> = {
  circuit_open: '熔断断开',
  executed: '已执行',
  failed: '执行失败',
  skipped_manual: '跳过（人工执行）',
};

/* ---------- 自动化执行开关表（低频配置表，不分页） ---------- */
const [ConfigGrid, configGridApi] = useVbenVxeGrid({
  gridOptions: {
    columns: [
      { type: 'checkbox', width: 40 },
      { type: 'seq', width: 50, title: '序号' },
      { field: 'automation_type', title: '自动化类型', width: 180, slots: { default: 'type' } },
      { field: 'enabled', title: '开关', width: 100, slots: { default: 'enabled' } },
      { field: 'reconcile', title: '策略对账', width: 100, slots: { default: 'reconcile' } },
      { field: 'circuit', title: '熔断状态', width: 140, slots: { default: 'circuit' } },
      { field: 'circuit_breaker_count', title: '连续失败', width: 90 },
      { field: 'circuit_breaker_threshold', title: '失败阈值', width: 90 },
      { field: 'last_executed_at', title: '最近执行', width: 170 },
      { field: 'last_result', title: '最近结果', minWidth: 160 },
      {
        field: 'action',
        title: '操作',
        width: 240,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    pagerConfig: { enabled: false },
    proxyConfig: {
      ajax: {
        query: async () => {
          const rows = await requestClient.get('/infra/automation-config/list');
          configs.value = fromInfraResponse(rows) as AutomationConfig[];
          return { list: configs.value };
        },
      },
    },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: false },
  } as VxeTableGridOptions<AutomationConfig>,
  gridEvents: {},
});

/* ---------- 审计日志表（服务端分页） ---------- */
const [AuditGrid] = useVbenVxeGrid({
  gridOptions: {
    columns: [
      { type: 'seq', width: 50, title: '序号' },
      { field: 'create_time', title: '时间', width: 170 },
      { field: 'automation_type', title: '类型', width: 140, slots: { default: 'type' } },
      { field: 'ticket_id', title: '工单', width: 70 },
      { field: 'result', title: '结果', width: 130, slots: { default: 'result' } },
      { field: 'detail', title: '详情', minWidth: 200 },
      { field: 'duration_ms', title: '耗时(ms)', width: 90 },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: {
      ajax: {
        query: async ({ page }) => {
          // 审计页加载失败不弹提示（沿用原行为）
          const result = await requestClient
            .get('/infra/automation-audit/page', {
              params: { pageNo: page.currentPage, pageSize: page.pageSize },
            })
            .catch(() => ({ list: [], total: 0 }));
          const data = fromInfraResponse(result) as any;
          return { list: data?.list || [], total: data?.total || 0 };
        },
      },
    },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: false },
  } as VxeTableGridOptions<AuditRow>,
  gridEvents: {},
});

async function toggle(record: any, checked: boolean) {
  try {
    await requestClient.put('/infra/automation-config/update', {
      enabled: checked ? 1 : 0,
      id: record.id,
    });
    message.success(
      `${typeLabels[record.automation_type] || record.automation_type} 已${checked ? '开启' : '关闭'}`,
    );
    configGridApi.query();
  } catch {
    message.error('更新失败');
  }
}

/** 对账开关独立于执行开关（仅防火墙行有意义；dry_run 模式下设备侧恒为空集）。 */
async function toggleReconcile(record: any, checked: boolean) {
  try {
    await requestClient.put('/infra/automation-config/update', {
      id: record.id,
      reconcileEnabled: checked,
    });
    message.success(
      `${typeLabels[record.automation_type] || record.automation_type} 策略对账已${checked ? '开启' : '关闭'}`,
    );
    configGridApi.query();
  } catch {
    message.error('更新失败');
  }
}

/** 自动撤除开关（二期）：开启后对账自动撤除「已终结工单」的托管孤儿。 */
async function toggleAutoRevoke(record: any, checked: boolean) {
  try {
    await requestClient.put('/infra/automation-config/update', {
      autoRevokeOrphans: checked,
      id: record.id,
    });
    message.success(
      `${typeLabels[record.automation_type] || record.automation_type} 孤儿自动撤除已${checked ? '开启' : '关闭'}`,
    );
    configGridApi.query();
  } catch {
    message.error('更新失败');
  }
}

async function openCredential(record: any) {
  credForm.value = { apiPassword: '', apiUsername: '', automationType: record.automation_type };
  try {
    const cred = await requestClient.get('/infra/automation-credential/get', {
      params: { automationType: record.automation_type },
    });
    if (cred) {
      credForm.value.apiUsername = (cred as any).api_username || '';
    }
  } catch {
    /* 首次配置为空 */
  }
  credVisible.value = true;
}

async function saveCredential() {
  if (!credForm.value.apiUsername || !credForm.value.apiPassword) {
    message.warning('请填写 API 用户名和密码');
    return;
  }
  credSaving.value = true;
  try {
    await requestClient.put('/infra/automation-credential/save', {
      apiPassword: credForm.value.apiPassword,
      apiUsername: credForm.value.apiUsername,
      automationType: credForm.value.automationType,
    });
    message.success('凭据已保存');
    credVisible.value = false;
  } catch {
    message.error('保存失败');
  } finally {
    credSaving.value = false;
  }
}

function openScope(record: any) {
  let parsed = { endpoint: '', policyGroup: '', vendor: 'dry_run' };
  try {
    if (record.scope_config) parsed = JSON.parse(record.scope_config);
  } catch {
    /* 默认值 */
  }
  scopeForm.value = { configId: record.id, ...parsed };
  scopeVisible.value = true;
}

async function saveScope() {
  if (!scopeForm.value.endpoint) {
    message.warning('请填写 API 端点');
    return;
  }
  if (!scopeForm.value.policyGroup) {
    message.warning('请填写策略组名称');
    return;
  }
  scopeSaving.value = true;
  try {
    const config = configs.value.find((c) => c.id === scopeForm.value.configId);
    await requestClient.put('/infra/automation-config/update', {
      enabled: config?.enabled ?? 0,
      id: scopeForm.value.configId,
      scopeConfig: JSON.stringify({
        endpoint: scopeForm.value.endpoint,
        policyGroup: scopeForm.value.policyGroup,
        vendor: scopeForm.value.vendor,
      }),
    });
    message.success('连接配置已保存');
    scopeVisible.value = false;
    configGridApi.query();
  } catch {
    message.error('保存失败');
  } finally {
    scopeSaving.value = false;
  }
}

async function testConnection() {
  testing.value = true;
  testResult.value = '';
  try {
    const result = await requestClient.post('/infra/automation-config/test-connection');
    testResult.value = (result as any)?.message || '未知';
    if ((result as any)?.success) {
      message.success('连接测试通过');
    } else {
      message.warning('连接测试失败');
    }
  } catch {
    testResult.value = '请求失败';
  } finally {
    testing.value = false;
  }
}

async function resetBreaker(record: any) {
  try {
    await requestClient.put('/infra/automation-config/update', {
      circuitBreakerThreshold: record.circuit_breaker_threshold,
      credentialRef: record.credential_ref,
      enabled: record.enabled,
      id: record.id,
      scopeConfig: record.scope_config,
    });
    message.success('已重置熔断计数');
    configGridApi.query();
  } catch {
    message.error('重置失败');
  }
}

function scopeTitle() {
  const type =
    configs.value.find((c) => c.id === scopeForm.value.configId)
      ?.automation_type || '';
  return `${typeLabels[type] || type} — 连接配置`;
}
</script>

<template>
  <Page auto-content-height>
    <div style="padding: 16px">
      <Card title="自动化执行开关" style="margin-bottom: 16px">
        <template #extra>
          <span style="color: var(--ant-color-text-secondary); font-size: 13px">
            关闭时工单仅做审批留痕，人工执行；开启时审批通过后自动调用受限 API
          </span>
        </template>
        <ConfigGrid>
          <template #type="{ row }">
            {{ typeLabels[row.automation_type] || row.automation_type }}
          </template>
          <template #enabled="{ row }">
            <a-switch
              :checked="row.enabled === 1"
              checked-children="开"
              un-checked-children="关"
              @change="(v: any) => toggle(row, v)"
            />
          </template>
          <template #reconcile="{ row }">
            <a-space :size="4">
              <a-tooltip title="定时比对设备侧策略与台账，发现孤儿告警">
                <a-switch
                  :checked="row.reconcile_enabled === 1"
                  checked-children="告警"
                  un-checked-children="关"
                  @change="(v: any) => toggleReconcile(row, v)"
                />
              </a-tooltip>
              <a-tooltip title="自动撤除孤儿（仅限已终结工单的托管策略；默认关）">
                <a-switch
                  :checked="row.auto_revoke_orphans === 1"
                  checked-children="自撤"
                  un-checked-children="关"
                  @change="(v: any) => toggleAutoRevoke(row, v)"
                />
              </a-tooltip>
            </a-space>
          </template>
          <template #circuit="{ row }">
            <a-tag v-if="row.circuit_breaker_tripped === 1" color="red">熔断已触发</a-tag>
            <a-tag v-else-if="row.circuit_breaker_count > 0" color="orange">
              {{ row.circuit_breaker_count }}/{{ row.circuit_breaker_threshold }}
            </a-tag>
            <a-tag v-else color="green">正常</a-tag>
          </template>
          <template #action="{ row }">
            <a-space :size="4">
              <a-button size="small" @click="openScope(row)">配置</a-button>
              <a-button size="small" @click="openCredential(row)">凭据</a-button>
              <a-button
                v-if="row.automation_type === 'firewall_provision'"
                size="small"
                :loading="testing"
                @click="testConnection"
              >
                测试
              </a-button>
              <a-button
                v-if="row.circuit_breaker_count > 0"
                size="small"
                @click="resetBreaker(row)"
              >
                重置熔断
              </a-button>
            </a-space>
          </template>
        </ConfigGrid>
      </Card>

      <a-modal
        v-model:open="credVisible"
        :title="`${typeLabels[credForm.automationType] || credForm.automationType} — API 凭据`"
        :confirm-loading="credSaving"
        @ok="saveCredential"
      >
        <a-form layout="vertical">
          <a-form-item label="API 用户名" required>
            <a-input
              v-model:value="credForm.apiUsername"
              placeholder="防火墙最小权限服务账号（仅限策略组操作）"
            />
          </a-form-item>
          <a-form-item label="API 密码" required>
            <a-input-password
              v-model:value="credForm.apiPassword"
              placeholder="密码独立存储，不与云平台凭据共用"
            />
          </a-form-item>
          <a-alert
            v-if="testResult"
            :message="testResult"
            :type="testResult.includes('通过') ? 'success' : 'warning'"
            show-icon
            style="margin-top: 12px"
          />
        </a-form>
      </a-modal>

      <a-modal
        v-model:open="scopeVisible"
        :title="scopeTitle()"
        :confirm-loading="scopeSaving"
        @ok="saveScope"
      >
        <a-form layout="vertical">
          <a-form-item label="适配器类型">
            <Select v-model:value="scopeForm.vendor" placeholder="选择防火墙适配器">
              <a-select-option value="dry_run">dry_run（测试模式，不实际调设备）</a-select-option>
              <a-select-option value="hillstone">Hillstone（山石网科）</a-select-option>
              <a-select-option value="fortinet">Fortinet（飞塔）</a-select-option>
              <a-select-option value="huawei_usg">Huawei USG（华为）</a-select-option>
              <a-select-option value="generic_rest">Generic REST（通用）</a-select-option>
            </Select>
          </a-form-item>
          <a-form-item label="API 端点" required>
            <a-input v-model:value="scopeForm.endpoint" placeholder="https://10.0.255.1:443/api" />
          </a-form-item>
          <a-form-item label="策略组名称" required>
            <a-input v-model:value="scopeForm.policyGroup" placeholder="AUTO-GOV（自动化策略专属组）" />
          </a-form-item>
          <a-alert
            message="适配器只能操作指定策略组内的策略，不会触碰基线规则；dry_run 模式仅记录日志不实际下发。"
            show-icon
            style="margin-top: 12px"
            type="info"
          />
        </a-form>
      </a-modal>

      <Card title="自动化执行审计日志">
        <AuditGrid>
          <template #type="{ row }">
            {{ typeLabels[row.automation_type] || row.automation_type }}
          </template>
          <template #result="{ row }">
            <a-tag :color="resultColors[row.result] || 'default'">
              {{ resultLabels[row.result] || row.result }}
            </a-tag>
          </template>
        </AuditGrid>
      </Card>
    </div>
  </Page>
</template>
