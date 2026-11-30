<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanCloudPlatformApi } from '#/api/scan/cloud-platform';
import type { ScanCloudProviderConfigApi } from '#/api/scan/cloud-provider-config';

import { computed, onActivated, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  createCloudProviderConfig,
  deleteCloudProviderConfig,
  getCloudProviderConfigList,
  testCloudConnection,
  updateCloudProviderConfig,
} from '#/api/scan/cloud-provider-config';
import { getCloudPlatformList } from '#/api/scan/cloud-platform';

interface Config { id?: number; platform_id: number; provider: string; region_id: string; region_name: string; account_name: string; access_key_id: string; access_key_secret?: string; auth_type?:string; auth_username?:string; auth_password?:string; auth_domain?:string; project_id?:string; status: string; available_zones?: string[]; }

type Platform = ScanCloudPlatformApi.CloudPlatform;
type ApiConfig = ScanCloudProviderConfigApi.CloudProviderConfig;

const platforms = ref<Platform[]>([]);
const modalVisible = ref(false);
const editingId = ref<number>();
const form = ref<Config>({ platform_id:0,provider:'huawei',region_id:'',region_name:'',account_name:'',access_key_id:'',access_key_secret:'',auth_type:'access_key',status:'active' });

const providerMap:Record<string,{name:string;icon:string;color:string;bg:string}> = {
  huawei:{name:'华为云',icon:'lucide:cloud-cog',color:'#cf0a2c',bg:'#fff1f0'},
  aliyun:{name:'阿里云',icon:'lucide:cloud-sun',color:'#ff6a00',bg:'#fff7e6'},
  tencent:{name:'腾讯云',icon:'lucide:cloud-lightning',color:'#0052d9',bg:'#e6f4ff'},
  hcs:{name:'华为云 Stack (HCS)',icon:'lucide:cloud-cog',color:'#cf0a2c',bg:'#fff1f0'},
  apsara:{name:'阿里云专有云',icon:'lucide:cloud-sun',color:'#ff6a00',bg:'#fff7e6'},
  tstack:{name:'腾讯专有云 TCE',icon:'lucide:cloud-lightning',color:'#0052d9',bg:'#e6f4ff'},
  openstack:{name:'OpenStack',icon:'lucide:boxes',color:'#ed1944',bg:'#fff1f0'},
};
const authOptions=[{value:'access_key',label:'AK/SK（AccessKey）签名认证'},{value:'secret_key',label:'SecretId / SecretKey 签名认证'},{value:'iam_password',label:'IAM 账号获取 Token'},{value:'application_credential',label:'Application Credential'},{value:'keystone_password',label:'Keystone 账号获取 Token'}];
const usesAccountToken=computed(()=>['iam_password','keystone_password'].includes(form.value.auth_type||''));
const credentialLabels=computed(()=>form.value.auth_type==='secret_key'?{id:'SecretId',secret:'SecretKey'}:form.value.auth_type==='application_credential'?{id:'Application Credential ID',secret:'Application Credential Secret'}:{id:'Access Key ID',secret:'Access Key Secret'});
function handleProviderChange(){form.value.auth_type=form.value.provider==='tencent'?'secret_key':'access_key';form.value.access_key_id='';form.value.access_key_secret='';form.value.auth_username='';form.value.auth_password='';form.value.auth_domain='';form.value.project_id='';}

async function loadPlatforms() {
  platforms.value = await getCloudPlatformList();
}

// 云厂商配置后端为全量 list 接口：query 内按关键字过滤 + 切片分页；
// 同时刷新云平台下拉，keep-alive 切回与工具栏刷新均走这里。
async function queryConfigs(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const [configRows, platformRows] = await Promise.all([
    getCloudProviderConfigList(),
    getCloudPlatformList(),
  ]);
  platforms.value = platformRows;
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? configRows.filter((row) =>
        `${row.provider} ${row.region_id} ${row.region_name} ${row.account_name}`
          .toLowerCase()
          .includes(keyword),
      )
    : configRows;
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
        componentProps: { allowClear: true, placeholder: '搜索厂商、区域或账号' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'platform_id', title: '所属云平台', minWidth: 140, slots: { default: 'platform' } },
      { field: 'provider', title: '云厂商', width: 130, slots: { default: 'provider' } },
      { field: 'region_name', title: '区域', width: 110 },
      { field: 'region_id', title: '端点地址', minWidth: 200 },
      { field: 'account_name', title: '账号', width: 120 },
      { field: 'status', title: '状态', width: 90, slots: { default: 'status' } },
      {
        field: 'action',
        title: '操作',
        width: 230,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryConfigs } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Config>,
  gridEvents: {},
});

onActivated(() => {
  gridApi.query();
});

async function openCreate() { await loadPlatforms(); if (!platforms.value.length) { message.warning('请先创建云平台'); return; } editingId.value=undefined; form.value={ platform_id:platforms.value[0]?.id ?? 0,provider:'huawei',region_id:'',region_name:'',account_name:'',access_key_id:'',access_key_secret:'',auth_type:'access_key',status:'active' }; modalVisible.value=true; }
async function openEdit(r:Config) { await loadPlatforms(); editingId.value=r.id; form.value={...r}; modalVisible.value=true; }
async function handleSubmit() {
  if (!form.value.platform_id) { message.warning('请选择所属云平台'); return; }
  if (!form.value.region_id || !form.value.region_name || !form.value.account_name) { message.warning('请完整填写端点、区域和账号名称'); return; }
  if (usesAccountToken.value && (!form.value.auth_username || (!editingId.value && !form.value.auth_password) || !form.value.auth_domain || !form.value.project_id)) { message.warning('请完整填写 IAM/Keystone 认证信息'); return; }
  if (!usesAccountToken.value && (!form.value.access_key_id || (!editingId.value && !form.value.access_key_secret))) { message.warning(`请完整填写 ${credentialLabels.value.id} 和密钥`); return; }
  if (editingId.value) { await updateCloudProviderConfig(editingId.value,form.value as ApiConfig); message.success('更新成功'); }
  else { await createCloudProviderConfig(form.value as ApiConfig); message.success('创建成功'); }
  modalVisible.value=false; gridApi.query();
}
async function handleTest(r:Config) {
  const hide = message.loading({content:'测试连接中...',duration:0});
  try {
    const res = await testCloudConnection(r.id!) as { message?: string; success?: boolean };
    hide();
    if (res?.success) { message.success(res.message||'连接正常'); } else { message.error(res?.message||'连接失败'); }
  } catch { hide(); message.error('连接失败'); }
}
async function handleDelete(r:Config) {
  await deleteCloudProviderConfig(r.id!);
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <a-page-header title="云厂商对接" sub-title="管理云平台的接口凭据并测试连接" style="margin-bottom:16px;padding:0" />
    <Grid table-title="云厂商对接">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建云厂商对接',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:cloud-provider-config:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #platform="{ row }">
        {{ platforms.find((platform) => platform.id === row.platform_id)?.platform_name || '-' }}
      </template>
      <template #provider="{ row }">
        <a-tag :color="providerMap[row.provider]?.color">{{ providerMap[row.provider]?.name || row.provider }}</a-tag>
      </template>
      <template #status="{ row }">
        <a-tag :color="row.status==='active'?'green':'default'">{{ row.status==='active'?'已启用':'已停用' }}</a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '测试连接',
              type: 'link',
              icon: ACTION_ICON.REFRESH,
              auth: ['infra:cloud-provider-config:update'],
              onClick: handleTest.bind(null, row),
            },
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:cloud-provider-config:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:cloud-provider-config:delete'],
              popConfirm: {
                title: '确认删除?',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal v-model:open="modalVisible" :title="editingId?'编辑云厂商对接':'新建云厂商对接'" @ok="handleSubmit" width="560px">
      <a-form layout="vertical">
        <a-form-item label="所属云平台" required>
          <a-select v-model:value="form.platform_id" :options="platforms.map((platform)=>({value:platform.id,label:platform.platform_name}))" placeholder="请选择云平台" />
        </a-form-item>
        <a-form-item label="云厂商" required>
          <a-select v-model:value="form.provider" @change="handleProviderChange">
            <a-select-option value="huawei">华为云</a-select-option>
            <a-select-option value="aliyun">阿里云</a-select-option>
            <a-select-option value="tencent">腾讯云</a-select-option>
          </a-select>
        </a-form-item>
        <a-form-item label="认证方式" required><a-select v-model:value="form.auth_type" :options="authOptions" /></a-form-item>
        <a-form-item label="API / IAM 端点地址" required><a-input v-model:value="form.region_id" placeholder="https://endpoint.example.com" /></a-form-item>
        <a-form-item :label="form.provider==='openstack'?'Project / Region':'区域名称'" required><a-input v-model:value="form.region_name" placeholder="region-1" /></a-form-item>
        <a-form-item :label="form.provider==='openstack'?'凭据名称/账号':'账号名称'" required><a-input v-model:value="form.account_name" /></a-form-item>
        <template v-if="!usesAccountToken"><a-form-item :label="credentialLabels.id" required><a-input v-model:value="form.access_key_id" /></a-form-item><a-form-item :label="credentialLabels.secret" required><a-input-password v-model:value="form.access_key_secret" /></a-form-item></template>
        <template v-else><a-form-item label="IAM 用户名" required><a-input v-model:value="form.auth_username" /></a-form-item><a-form-item label="IAM 密码" required><a-input-password v-model:value="form.auth_password" /></a-form-item><a-form-item label="Domain" required><a-input v-model:value="form.auth_domain" placeholder="Default" /></a-form-item><a-form-item label="Project ID / 名称" required><a-input v-model:value="form.project_id" /></a-form-item></template>
      </a-form>
    </a-modal>
  </Page>
</template>
