<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { computed, onActivated, ref } from 'vue';

import { Page } from '@vben/common-ui';
import { IconifyIcon } from '@vben/icons';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { getRiskList, updateRisk } from '#/api/scan/risk';

interface Risk { id:string; asset_ip:string; port:number; severity:string; description:string; solution?:string; status:string; assigned_to?:string; source_type?:string; }

// 全量数据由 query 拉取后存入 allRisks，供页头汇总卡片计算。
const allRisks = ref<Risk[]>([]);
const summaryTotal = computed(() => allRisks.value.length);
function summaryCount(severity: string) {
  return allRisks.value.filter((risk) => risk.severity === severity).length;
}

const detailVisible = ref(false);
const detailRisk = ref<Risk|null>(null);

const sevColor:Record<string,string>={Critical:'#f5222d',High:'#fa8c16',Medium:'#faad14',Low:'#52c41a'};
const stColor:Record<string,string>={open:'red',verified:'orange',resolved:'green',ignored:'default',false_positive:'purple',pending_review:'blue'};
const stLabel:Record<string,string>={open:'未处理',verified:'已确认',resolved:'已解决',ignored:'已忽略',false_positive:'误报',pending_review:'待审核'};

// 风险后端为全量 list 接口：query 内按严重程度 + 关键字过滤后切片分页。
async function queryRisks(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = (await getRiskList()) as Risk[];
  allRisks.value = all;
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const severity = String(formValues?.severity ?? '');
  const filtered = all.filter((risk) => {
    if (severity && risk.severity !== severity) return false;
    if (!keyword) return true;
    return `${risk.asset_ip} ${risk.port} ${risk.description} ${risk.assigned_to || ''}`.toLowerCase().includes(keyword);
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
          placeholder: '搜索资产 IP、端口、风险或负责人',
        },
        fieldName: 'keyword',
        label: '关键字',
      },
      {
        component: 'Select',
        componentProps: {
          allowClear: true,
          options: [
            { label: '严重', value: 'Critical' },
            { label: '高危', value: 'High' },
            { label: '中危', value: 'Medium' },
            { label: '低危', value: 'Low' },
          ],
          placeholder: '全部严重程度',
        },
        fieldName: 'severity',
        label: '严重程度',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'asset_ip', title: '资产IP', width: 140 },
      { field: 'port', title: '端口', width: 70 },
      { field: 'severity', title: '严重', width: 90, slots: { default: 'severity' } },
      { field: 'source_type', title: '来源', width: 95, slots: { default: 'sourceType' } },
      { field: 'description', title: '描述', minWidth: 240 },
      { field: 'status', title: '状态', width: 90, slots: { default: 'status' } },
      { field: 'assigned_to', title: '负责人', width: 90 },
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
    proxyConfig: { ajax: { query: queryRisks } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Risk>,
  gridEvents: {},
});

onActivated(() => {
  gridApi.query();
});

function showDetail(r:Risk) { detailRisk.value=r; detailVisible.value=true; }
async function handleStatus(r:Risk,status:string) { await updateRisk(r.id,{status}); message.success('状态已更新'); gridApi.query(); }
</script>

<template>
  <Page auto-content-height>
    <a-page-header title="风险管理" sub-title="统一查看扫描与网络策略发现的风险并跟踪处置状态" style="margin-bottom:16px;padding:0" />

    <div class="risk-summary">
      <div class="summary-title"><IconifyIcon icon="lucide:shield-alert" /><span>风险概览</span><strong>{{ summaryTotal }}</strong></div>
      <div class="summary-divider" />
      <div class="summary-item critical"><span>严重</span><strong>{{ summaryCount('Critical') }}</strong></div>
      <div class="summary-item high"><span>高危</span><strong>{{ summaryCount('High') }}</strong></div>
      <div class="summary-item medium"><span>中危</span><strong>{{ summaryCount('Medium') }}</strong></div>
      <div class="summary-item low"><span>低危</span><strong>{{ summaryCount('Low') }}</strong></div>
    </div>

    <Grid table-title="风险管理">
      <template #severity="{ row }">
        <a-tag :color="sevColor[row.severity]||'default'">{{ row.severity }}</a-tag>
      </template>
      <template #sourceType="{ row }">
        <a-tag :color="row.source_type==='network_policy'?'volcano':'blue'">{{ row.source_type==='network_policy'?'网络策略':'扫描核查' }}</a-tag>
      </template>
      <template #status="{ row }">
        <a-tag :color="stColor[row.status]">{{ stLabel[row.status]||row.status }}</a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '详情',
              type: 'link',
              icon: ACTION_ICON.VIEW,
              onClick: showDetail.bind(null, row),
            },
          ]"
          :drop-down-actions="[
            { label: '确认风险', auth: ['infra:risk:update'], onClick: handleStatus.bind(null, row, 'verified') },
            { label: '标记已解决', auth: ['infra:risk:update'], onClick: handleStatus.bind(null, row, 'resolved') },
            { label: '忽略', auth: ['infra:risk:update'], onClick: handleStatus.bind(null, row, 'ignored') },
            { label: '误报', auth: ['infra:risk:update'], onClick: handleStatus.bind(null, row, 'false_positive') },
          ]"
        >
          <template #more>
            <a-button type="link" size="small">处置 <IconifyIcon icon="lucide:chevron-down" /></a-button>
          </template>
        </TableAction>
      </template>
    </Grid>

    <a-modal v-model:open="detailVisible" title="风险详情" width="560px" :footer="null">
      <template v-if="detailRisk">
        <a-descriptions bordered size="small" :column="1" style="margin-bottom:16px">
          <a-descriptions-item label="资产IP">{{ detailRisk.asset_ip }}</a-descriptions-item>
          <a-descriptions-item label="端口">{{ detailRisk.port }}</a-descriptions-item>
          <a-descriptions-item label="严重程度"><a-tag :color="sevColor[detailRisk.severity]">{{ detailRisk.severity }}</a-tag></a-descriptions-item>
          <a-descriptions-item label="来源">{{ detailRisk.source_type==='network_policy'?'网络策略高风险端口匹配':'扫描核查' }}</a-descriptions-item>
          <a-descriptions-item label="状态"><a-tag :color="stColor[detailRisk.status]">{{ stLabel[detailRisk.status] }}</a-tag></a-descriptions-item>
          <a-descriptions-item label="负责人">{{ detailRisk.assigned_to||'未分配' }}</a-descriptions-item>
        </a-descriptions>
        <a-card title="风险描述" size="small" style="margin-bottom:12px">{{ detailRisk.description }}</a-card>
        <a-card title="解决方案" size="small">{{ detailRisk.solution||'暂无解决方案，建议人工评估' }}</a-card>
      </template>
    </a-modal>
  </Page>
</template>

<style scoped>
.risk-summary { display:flex; align-items:center; gap:28px; min-height:72px; margin-bottom:16px; padding:0 24px; background:var(--ant-color-bg-container); border:1px solid var(--ant-color-border-secondary); border-radius:8px; }
.summary-title,.summary-item { display:flex; align-items:center; gap:9px; white-space:nowrap; }
.summary-title { color:var(--ant-color-text-secondary); }
.summary-title :deep(svg) { color:var(--ant-color-primary); font-size:20px; }
.summary-title strong { color:var(--ant-color-text); font-size:24px; }
.summary-divider { align-self:stretch; width:1px; margin:16px 0; background:var(--ant-color-border-secondary); }
.summary-item span { color:var(--ant-color-text-secondary); }
.summary-item strong { font-size:20px; }
.summary-item.critical strong { color:#cf1322; }
.summary-item.high strong { color:#d46b08; }
.summary-item.medium strong { color:#d48806; }
.summary-item.low strong { color:#389e0d; }
@media (max-width: 768px) { .risk-summary { flex-wrap:wrap; gap:12px 20px; padding:16px; } .summary-divider { display:none; } }
</style>
