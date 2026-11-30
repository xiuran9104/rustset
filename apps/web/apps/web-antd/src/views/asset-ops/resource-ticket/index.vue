<script lang="ts" setup>
import { computed, onActivated, onMounted, ref } from 'vue';
import { useRoute, useRouter } from 'vue-router';

import { Page } from '@vben/common-ui';
import { message } from 'ant-design-vue';
import { getCloudPlatformList, getCloudZoneList } from '#/api/scan/cloud-platform';
import { getMachineRoomList } from '#/api/scan/machine-room';
import { approveTicket, deleteResourceTicket, deleteResourceTicketList, deliverTicket, getResourceTicketList, getTicketAttachments, getTicketApprovalHistory, provisionTicket } from '#/api/scan/resource-ticket';
import { startFlowInstance } from '#/api/asset-ops/flow';
import { uploadFile } from '#/api/infra/file';
import { requestClient } from '#/api/request';
import { getCloudResourceList } from '#/api/scan/cloud-resource';
import { getPhysicalResourceList } from '#/api/scan/physical-resource';
import { getSecurityProductList } from '#/api/scan/security-product';
import { createBusinessApplication, getBusinessApplicationList } from '#/api/scan/business-application';
import { useUserStore } from '@vben/stores';
import { getCloudProviderConfigList } from '#/api/scan/cloud-provider-config';
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import FlowActionModal from '../components/FlowActionModal.vue';
import { resolveFlowDefinitionByName, useFlowTicket } from '../composables/useFlowTicket';

interface Ticket { id?:number; ticket_type:string; risk_level:string; target_resource_id?:number; target_config?:string; maintenance_window?:string; allow_interruption?:boolean; backup_confirmed?:boolean; rollback_plan?:string; retention_until?:string; expire_at?:string; expiry_remind_stage?:number; approval_stage:number; approval_total:number; current_approval_role?:string; ecs_name:string; resource_type:string; ticket_status:string; customer_name?:string; cloud_region?:string; cpu_cores:number; memory_gb:number; created_at:string; approver?:string; approve_comment?:string; provisioner?:string; provision_details?:string; deliverer?:string; deliver_comment?:string; ecs_type?:string; ecs_os?:string; ip_address?:string; applicant_name?:string; cloud_platform_id?:number; machine_room_id?:number; resource_count?:number; system_disk?:string; system_disk_size_gb?:number; data_disk?:string; security_products?:string; remarks?:string; flowInstanceId?:number; flowStatus?:string; }

const data=ref<Ticket[]>([]); const activeTab=ref('all');
const detailVisible=ref(false); const detailTicket=ref<Ticket|null>(null); const createVisible=ref(false);
const approvalHistory=ref<any[]>([]);
const provisionVisible=ref(false); const provisionTicketRecord=ref<Ticket|null>(null); const provisioning=ref(false);
const emptyProvisionForm=()=>({config_id:undefined as number|undefined,image_id:'',flavor:'',availability_zone:'',subnet_id:'',vpc_id:'',security_groups:[] as string[],details:''});
const provisionForm=ref(emptyProvisionForm());
const zones=ref<any[]>([]); const platforms=ref<any[]>([]); const rooms=ref<any[]>([]); const securityProducts=ref<any[]>([]);
const providerConfigs=ref<any[]>([]); const businessResources=ref<any[]>([]); const applications=ref<any[]>([]);
const targetResourceType=ref<'cloud'|'physical'>('cloud');
const defaultForm=()=>({idempotency_key:crypto.randomUUID(),ticket_type:'create',target_resource_id:undefined as number|undefined,target_config:'',maintenance_window:'',allow_interruption:false,backup_confirmed:false,rollback_plan:'',retention_until:'',expire_at:'',ecs_name:'',resource_type:'cloud',// 申请人由后端从登录态自动取
  provider_id:undefined as number|undefined,cloud_platform_id:undefined as number|undefined,cloud_platform_name:'',machine_room_id:undefined as number|undefined,cloud_region:'',cloud_category:'',zone_name:'',zone_cabinet:'',rack_units:0,customer_name:'',customer_user_id:undefined as number|undefined,application_id:undefined as number|undefined,project_name:'',application_name:'',contract_name:'',ecs_type:'通用型',ecs_os:'Linux',resource_count:1,cpu_cores:4,memory_gb:8,system_disk:'高性能云硬盘',system_disk_size_gb:100,data_disk:'',has_security_product:false,security_products:[] as number[],ip_address:'',remarks:'',
  // 原生流程申请补充字段（云资产申请流程 / 资源变更申请流程 payload 契约）
  department:'',supervisorUsername:''});
const createForm=ref(defaultForm());
const userStore = useUserStore();
const currentUserLabel = computed(() => userStore.userInfo?.nickname || userStore.userInfo?.username || '');
const newAppName = ref('');
async function createAppInline() {
  const name = newAppName.value.trim();
  if (!name) { message.warning('请输入新业务应用名称'); return; }
  const id = await createBusinessApplication({ name } as any);
  applications.value = (await getBusinessApplicationList()) as any;
  changeApplication(Number(id));
  newAppName.value = '';
  message.success(`业务应用「${name}」已创建并选中`);
}

/** 应用归属账户：与资源台账一致，选定业务应用同时落 ID 与显示名。 */
function changeApplication(appId:number){const app=applications.value.find(item=>item.id===appId);createForm.value.application_id=appId;createForm.value.application_name=app?.name||'';}

// ---- 附件上传（合同 / 交付材料），复用 infra_file + RustFS 通道 ----
interface AttachmentItem { uid: number|string; name: string; id: number; status?: string }
const uploading=ref(false);
const contractFiles=ref<AttachmentItem[]>([]);
const deliverVisible=ref(false); const deliverTarget=ref<Ticket|null>(null);
const deliverComment=ref(''); const deliverFiles=ref<AttachmentItem[]>([]);
const detailAttachments=ref<any[]>([]);
async function uploadTo(list:{value:AttachmentItem[]}, file: File){
  try{
    uploading.value=true;
    const resp=await uploadFile({file}) as any;
    list.value.push({uid:resp.id,name:resp.name||file.name,id:resp.id,status:'done'});
  }catch{message.error('附件上传失败');}
  finally{uploading.value=false;}
  return false; // 阻止 a-upload 默认行为，已手动上传
}
const uploadDeliverFile=(file:File)=>uploadTo(deliverFiles,file);
const removeDeliverAttachment=(f:any)=>removeAttachment(deliverFiles,f.uid);
function removeAttachment(list:{value:AttachmentItem[]}, uid:number|string){list.value=list.value.filter(item=>item.uid!==uid);return true;}
async function downloadAttachment(file:any){
  try{
    const blob=await requestClient.get<Blob>(file.url,{responseType:'blob'});
    const link=document.createElement('a');
    link.href=URL.createObjectURL(blob);
    link.download=file.name||'attachment';
    link.click();
    URL.revokeObjectURL(link.href);
  }catch{message.error('附件下载失败');}
}
function openDeliver(ticket:Ticket){deliverTarget.value=ticket;deliverComment.value='';deliverFiles.value=[];deliverVisible.value=true;}
async function confirmDeliver(){
  await deliverTicket(deliverTarget.value!.id!,{comment:deliverComment.value,fileIds:deliverFiles.value.map(item=>item.id)});
  await advanceFlowManual(deliverTarget.value!.flowInstanceId,'工单页确认交付');
  message.success('工单已交付');deliverVisible.value=false;gridApi.query();
}

const statusMap:Record<string,{color:string;label:string}>={pending_approval:{color:'orange',label:'待审批'},approved:{color:'blue',label:'已批准'},rejected:{color:'red',label:'已拒绝'},pending_provision:{color:'cyan',label:'待配置'},provisioning:{color:'blue',label:'配置中'},pending_delivery:{color:'purple',label:'待交付'},delivered:{color:'green',label:'已交付'},expired:{color:'red',label:'已到期'},archived:{color:'default',label:'已归档'}};
const stepIndex:Record<string,number>={pending_approval:0,approved:1,pending_provision:1,provisioning:2,pending_delivery:3,delivered:4,expired:4,archived:4};
const typeLabel:Record<string,string>={cloud:'云资产',physical:'物理资产'};
const ticketTypeLabel:Record<string,string>={create:'新建资源',resize:'配置变更',disk_expand:'磁盘扩容',network_change:'网络变更',renew:'续期',migration:'资源迁移',stop:'停机',start:'启用',reclaim:'资源回收'};
const isExistingResourceTicket=computed(()=>createForm.value.ticket_type!=='create');
const isHighRiskTicket=computed(()=>['migration','stop','reclaim'].includes(createForm.value.ticket_type));
const tabs=[{key:'all',label:'全部工单',statuses:[]},{key:'approval',label:'待我审批',statuses:['pending_approval']},{key:'provision',label:'待配置',statuses:['approved','pending_provision','provisioning']},{key:'delivery',label:'待交付',statuses:['pending_delivery']},{key:'completed',label:'已完成',statuses:['delivered','expired','archived','rejected']}];
const filteredTickets=computed(()=>{const tab=tabs.find(item=>item.key===activeTab.value);return !tab?.statuses.length?data.value:data.value.filter(ticket=>tab.statuses.includes(ticket.ticket_status));});

/* ---------- 表格（数据 = 页签过滤 + 关键字过滤 + 本地切片分页） ---------- */
async function queryTickets(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, any>,
) {
  // 每次查询重拉工单 + 参考数据 + 待办（fetchData 内含全部）。
  await fetchData();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const rows = filteredTickets.value.filter((ticket) =>
    keyword
      ? [ticket.ecs_name, ticket.applicant_name, ticket.customer_name, ticket.cloud_region, ticket.ticket_status]
          .filter(Boolean)
          .some((value) => String(value).toLowerCase().includes(keyword))
      : true,
  );
  const start = (page.currentPage - 1) * page.pageSize;
  return { list: rows.slice(start, start + page.pageSize), total: rows.length };
}

const [Grid, gridApi] = useVbenVxeGrid({
  formOptions: {
    schema: [
      {
        component: 'Input',
        componentProps: { allowClear: true, placeholder: '搜索工单、申请人或区域' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'checkbox', width: 40 },
      { type: 'seq', width: 50, title: '序号' },
      { field: 'ecs_name', title: '工单名称', minWidth: 180 },
      { field: 'ticket_type', title: '工单类型', minWidth: 100, slots: { default: 'ticketType' } },
      { field: 'applicant_name', title: '申请人', width: 90 },
      { field: 'resource_type', title: '资源类型', minWidth: 90, slots: { default: 'resourceType' } },
      { field: 'ticket_status', title: '状态', width: 90, slots: { default: 'status' } },
      { field: 'approval_progress', title: '审批进度', minWidth: 150, slots: { default: 'progress' } },
      { field: 'cloud_platform_id', title: '云平台', minWidth: 110, slots: { default: 'platform' } },
      { field: 'spec', title: '规格', minWidth: 120, slots: { default: 'spec' } },
      { field: 'created_at', title: '创建时间', width: 165 },
      {
        field: 'action',
        title: '操作',
        width: 300,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryTickets } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Ticket>,
  gridEvents: {
    checkboxAll: handleRowCheckboxChange,
    checkboxChange: handleRowCheckboxChange,
  },
});

// ---- 批量删除：勾选行 + 工具栏按钮（权限同单行删除，误建工单清理） ----
const checkedIds = ref<number[]>([]);
function handleRowCheckboxChange({
  records,
}: {
  records: Ticket[];
}) {
  checkedIds.value = records
    .map((row) => row.id)
    .filter((id): id is number => !!id);
}
async function handleDeleteBatch() {
  if (checkedIds.value.length === 0) return;
  await deleteResourceTicketList(checkedIds.value);
  message.success('已删除');
  checkedIds.value = [];
  gridApi.query();
}

// ---- 原生流程操作（本页直审 + 操作推进流程）：状态机见 composables/useFlowTicket ----
const {
  actionLabel,
  advanceFlowManual,
  flowAction,
  loadFlowTodos,
  openFlowAction,
  submitFlowAction,
  todoFor,
} = useFlowTicket<Ticket>({ onChanged: () => gridApi.query() });

async function fetchData(){
  try{
    const rows=await Promise.all([
      getResourceTicketList(),
      getCloudZoneList(),
      getCloudPlatformList(),
      getMachineRoomList(),
      getSecurityProductList(),
      getCloudProviderConfigList(),
      getCloudResourceList(),
      getPhysicalResourceList(),
      getBusinessApplicationList(),
      // 待办独立拉取（内部 catch，失败不阻塞列表）
      loadFlowTodos(),
    ]);
    data.value=rows[0] as any;
    zones.value=rows[1] as any;
    platforms.value=rows[2] as any;
    rooms.value=rows[3] as any;
    securityProducts.value=rows[4] as any;
    providerConfigs.value=rows[5] as any;
    businessResources.value=[
      ...(rows[6] as any[]).map(item=>({...item,resource_type:'cloud'})),
      ...(rows[7] as any[]).map(item=>({...item,resource_type:'physical'})),
    ];
    applications.value=rows[8] as any;
  }catch{message.error('加载失败');}
}
const route = useRoute();
const router = useRouter();
onMounted(async () => {
  await fetchData();  // 闭环入口判断需要参考数据，先拉一次；表格由 grid 首查驱动
  // 闭环入口：从云资产/物理资产台账跳转过来时预填目标资源并打开创建弹窗。
  const resourceId = Number(route.query.resource);
  if (resourceId) {
    createForm.value.ticket_type = (route.query.type as string) || 'migration';
    createForm.value.target_resource_id = resourceId;
    const hit = businessResources.value.find((item) => item.id === resourceId);
    if (hit) {
      targetResourceType.value = hit.resource_type;
      createForm.value.resource_type = hit.resource_type;
    }
    createVisible.value = true;
  }
});
// keep-alive 标签页切回时刷新，资源区/云平台/机房等参照数据增改后不会过期
onActivated(()=>gridApi.query());
async function openCreate(){await fetchData();createForm.value=defaultForm();createVisible.value=true;}
async function showDetail(ticket:Ticket){detailTicket.value=ticket;approvalHistory.value=ticket.id?await getTicketApprovalHistory(ticket.id):[];detailAttachments.value=ticket.id?await getTicketAttachments(ticket.id):[];detailVisible.value=true;}
function handlePlatformChange(platformId:number){const platform=platforms.value.find(item=>item.id===platformId);const zone=zones.value.find(item=>item.id===platform?.zone_id);createForm.value.provider_id=zone?.provider_id;createForm.value.zone_name=zone?.zone_name||'';createForm.value.cloud_platform_name=platform?.platform_name||'';createForm.value.cloud_region=zone?.zone_name||platform?.platform_name||'';createForm.value.machine_room_id=undefined;}
function handleResourceTypeChange(){createForm.value.cloud_platform_id=undefined;createForm.value.machine_room_id=undefined;createForm.value.provider_id=undefined;createForm.value.zone_name='';}

// 创建即发起原生流程：create 类走「云资产申请流程」，变更类走「资源变更
// 申请流程」；审批在流程实例/我的待办处理，工单由流程 create_ticket 落台账。
async function handleCreate(){
  if(!createForm.value.ecs_name){message.warning('请输入工单名称');return;}
  if(createForm.value.ticket_type==='create'&&!createForm.value.application_id){message.warning('请选择归属应用');return;}
  if(createForm.value.ticket_type==='renew'&&!createForm.value.expire_at){message.warning('续期工单必须填写新的有效期');return;}
  if(isExistingResourceTicket.value&&!createForm.value.target_resource_id){message.warning('请选择目标业务资源');return;}
  if(isHighRiskTicket.value&&(!createForm.value.maintenance_window||!createForm.value.backup_confirmed||!createForm.value.rollback_plan)){message.warning('高风险工单必须填写维护窗口、确认备份并填写回滚方案');return;}
  if(createForm.value.ticket_type==='reclaim'&&!createForm.value.retention_until){message.warning('资源回收必须设置观察保留期');return;}
  if(createForm.value.ticket_type==='create'&&createForm.value.resource_type==='cloud'&&!createForm.value.cloud_platform_id){message.warning('请选择云平台');return;}
  const applicantName=currentUserLabel.value;
  const common={applicantName,department:createForm.value.department.trim(),supervisorUsername:createForm.value.supervisorUsername.trim()};
  let definitionId:number;let payload:Record<string,any>;
  if(createForm.value.ticket_type==='create'){
    definitionId=await resolveFlowDefinitionByName('云资产申请流程');if(!definitionId)return;
    payload={...common,
      ecsName:createForm.value.ecs_name,
      resourceType:createForm.value.resource_type,
      cloudPlatformName:createForm.value.cloud_platform_name,
      cloudRegion:createForm.value.cloud_region,
      machineRoomName:rooms.value.find(item=>item.id===createForm.value.machine_room_id)?.room_name||'',
      projectName:createForm.value.project_name,
      applicationName:createForm.value.application_name,
      contractName:createForm.value.contract_name,
      hasSecurityProduct:createForm.value.has_security_product?1:0,
      securityProducts:createForm.value.security_products.join(','),
      resourceCount:createForm.value.resource_count,
      cpuCores:createForm.value.cpu_cores,
      memoryGb:createForm.value.memory_gb,
      ecsType:createForm.value.ecs_type,
      ecsOs:createForm.value.ecs_os,
      systemDisk:createForm.value.system_disk,
      systemDiskSizeGb:createForm.value.system_disk_size_gb,
      dataDisk:createForm.value.data_disk,
      ipAddress:createForm.value.ip_address,
      expireAt:createForm.value.expire_at,
      reason:createForm.value.remarks};
  }else{
    definitionId=await resolveFlowDefinitionByName('资源变更申请流程');if(!definitionId)return;
    payload={...common,
      ticketType:createForm.value.ticket_type,
      ecsName:createForm.value.ecs_name,
      resourceType:createForm.value.resource_type,
      riskLevel:isHighRiskTicket.value?'high':'normal',
      targetResourceId:createForm.value.target_resource_id,
      targetResourceType:targetResourceType.value,
      targetConfig:createForm.value.target_config,
      maintenanceWindow:createForm.value.maintenance_window,
      allowInterruption:createForm.value.allow_interruption,
      backupConfirmed:createForm.value.backup_confirmed,
      rollbackPlan:createForm.value.rollback_plan,
      retentionUntil:createForm.value.retention_until,
      expireAt:createForm.value.expire_at,
      reason:createForm.value.remarks};
  }
  await startFlowInstance({definitionId,title:`${applicantName} ${createForm.value.ecs_name}`,payload});
  message.success('申请已提交流程审批（我的待办/流程实例处理）');
  createVisible.value=false;contractFiles.value=[];
  if(route.query.resource){router.replace({query:{}});}
  gridApi.query();
}
async function handleApprove(ticket:Ticket){const result:any=await approveTicket(ticket.id!,{approved:true,comment:'审批通过'});message.success(result?.message||'本级审批完成');gridApi.query();}async function handleReject(ticket:Ticket){await approveTicket(ticket.id!,{approved:false,comment:'审批拒绝'});message.success('已拒绝');gridApi.query();}

function openProvision(ticket:Ticket){
  provisionTicketRecord.value=ticket;
  const configs=providerConfigs.value.filter(item=>item.platform_id===ticket.cloud_platform_id&&['active','enabled'].includes(item.status));
  let saved:Record<string,any>={};
  try { const parsed=JSON.parse(ticket.target_config||'{}'); if(parsed&&typeof parsed==='object'&&!Array.isArray(parsed)){saved=parsed;} } catch { /* Older tickets may contain a free-text change description. */ }
  provisionForm.value={...emptyProvisionForm(),config_id:saved.configId??(configs.length===1?configs[0]?.id:undefined),image_id:saved.imageId||'',flavor:saved.flavor||ticket.ecs_type||'',availability_zone:saved.availabilityZone||'',subnet_id:saved.subnetId||'',vpc_id:saved.vpcId||'',security_groups:Array.isArray(saved.securityGroups)?saved.securityGroups:[]};
  provisionVisible.value=true;
}
async function handleProvision(){const record=provisionTicketRecord.value;if(!record?.id){return;}const form=provisionForm.value;const availableConfigs=providerConfigs.value.filter(item=>item.platform_id===record.cloud_platform_id&&['active','enabled'].includes(item.status));const manualMode=!form.config_id;// 无云凭据：人工登记模式（后端不跑 Tofu，记录配置并推进待交付）
  if(availableConfigs.length===0&&!form.details.trim()){message.warning('无可用云凭据，人工登记模式必须填写配置说明');return;}
  if(!manualMode&&(!form.image_id.trim()||!form.flavor.trim()||!form.availability_zone.trim()||!form.subnet_id.trim()||!form.security_groups.length)){message.warning('请填写镜像、规格、可用区、子网和安全组');return;}
  const config=providerConfigs.value.find(item=>item.id===form.config_id);if(['tencent','tencentcloud'].includes(config?.provider)&&!form.vpc_id.trim()){message.warning('腾讯云开通需要 VPC ID');return;}provisioning.value=true;try{await provisionTicket(record.id,form);await advanceFlowManual(record.flowInstanceId,'配置登记完成（工单页）');message.success(manualMode?'配置已人工登记，工单进入待交付':'云资产开通完成，工单进入待交付');provisionVisible.value=false;gridApi.query();}catch{message.error('开通失败，请查看工单执行日志');}finally{provisioning.value=false;}}
</script>

<template>
  <Page auto-content-height>
    <a-page-header title="资源工单审批" sub-title="资源申请、审批、配置和交付" style="padding:0;margin-bottom:16px" />
      <a-tabs v-model:active-key="activeTab" @change="gridApi.query()">
        <a-tab-pane v-for="tab in tabs" :key="tab.key"><template #tab>{{ tab.label }} <a-badge :count="tab.statuses.length ? data.filter(ticket=>tab.statuses.includes(ticket.ticket_status)).length : data.length" :number-style="{backgroundColor:'#8c8c8c'}" /></template></a-tab-pane>
      </a-tabs>
      <Grid table-title="资源工单">
        <template #toolbar-tools>
          <TableAction
            :actions="[
              {
                label: '创建资源工单',
                type: 'primary',
                icon: ACTION_ICON.ADD,
                auth: ['infra:resource-ticket:create'],
                onClick: openCreate,
              },
              {
                label: '批量删除',
                type: 'primary',
                danger: true,
                icon: ACTION_ICON.DELETE,
                disabled: checkedIds.length === 0,
                auth: ['infra:resource-ticket:delete'],
                popConfirm: {
                  title: `确认删除选中的 ${checkedIds.length} 条工单?`,
                  confirm: handleDeleteBatch,
                },
              },
            ]"
          />
        </template>
        <template #ticketType="{ row }"><a-tag :color="row.risk_level==='critical'?'red':row.risk_level==='high'?'orange':'blue'">{{ ticketTypeLabel[row.ticket_type]||row.ticket_type }}</a-tag></template>
        <template #resourceType="{ row }"><a-tag>{{ typeLabel[row.resource_type]||row.resource_type }}</a-tag></template>
        <template #status="{ row }"><a-tag :color="statusMap[row.ticket_status]?.color">{{ statusMap[row.ticket_status]?.label||row.ticket_status }}</a-tag></template>
        <template #progress="{ row }">{{ row.ticket_status==='pending_approval'?`${row.approval_stage}/${row.approval_total} · ${row.current_approval_role||''}`:'-' }}</template>
        <template #platform="{ row }">{{ platforms.find(item=>item.id===row.cloud_platform_id)?.platform_name||'-' }}</template>
        <template #spec="{ row }">{{ row.resource_count||1 }}台 · {{ row.cpu_cores }}核/{{ row.memory_gb }}GB</template>
        <template #action="{ row }"><a-space :size="8" wrap>
            <a-button size="small" @click="showDetail(row)">详情</a-button>
            <template v-if="row.ticket_status==='pending_approval'&&row.flowStatus==='running'">
              <template v-if="todoFor(row)">
                <a-button v-access:code="['infra:resource-ticket:approve']" type="primary" size="small" @click="openFlowAction(row,'approve')">流程通过</a-button>
                <a-button v-access:code="['infra:resource-ticket:approve']" danger size="small" @click="openFlowAction(row,'reject')">流程拒绝</a-button>
              </template>
              <a-tooltip v-else title="原生流程审批中，由步骤办理人处理（流程实例 / 我的待办）">
                <a-tag color="blue">流程审批中</a-tag>
              </a-tooltip>
            </template>
            <a-button v-if="row.ticket_status==='pending_approval'&&row.flowStatus!=='running'" v-access:code="['infra:resource-ticket:approve']" type="primary" size="small" @click="handleApprove(row)">通过</a-button>
            <a-button v-if="row.ticket_status==='pending_approval'&&row.flowStatus!=='running'" v-access:code="['infra:resource-ticket:approve']" danger size="small" @click="handleReject(row)">拒绝</a-button>
            <a-button v-if="(row.ticket_status==='pending_provision'||row.ticket_status==='approved')&&row.ticket_type==='create'&&row.resource_type==='cloud'" v-access:code="['infra:resource-ticket:provision']" type="primary" size="small" @click="openProvision(row)">登记配置</a-button>
            <a-tag v-else-if="row.ticket_status==='pending_provision'||row.ticket_status==='approved'" color="orange">待安全执行</a-tag>
            <a-button v-if="row.ticket_status==='pending_delivery'" v-access:code="['infra:resource-ticket:deliver']" type="primary" size="small" @click="openDeliver(row)">确认交付</a-button>
            <a-popconfirm v-if="row.ticket_status==='rejected'" title="确认删除已拒绝工单?" @confirm="deleteResourceTicket(row.id!).then(() => gridApi.query())"><a-button v-access:code="['infra:resource-ticket:delete']" danger size="small">删除</a-button></a-popconfirm>
          </a-space></template>
      </Grid>

      <a-modal v-model:open="detailVisible" title="工单审批详情" width="760px" :footer="null">
        <template v-if="detailTicket">
          <a-steps :current="stepIndex[detailTicket.ticket_status]??0" size="small" style="margin-bottom:24px"><a-step title="提交申请"/><a-step title="审批通过"/><a-step title="资源配置"/><a-step title="待交付"/><a-step title="完成"/></a-steps>
          <a-descriptions bordered size="small" :column="2">
            <a-descriptions-item label="工单名称">{{ detailTicket.ecs_name }}</a-descriptions-item><a-descriptions-item label="申请人">{{ detailTicket.applicant_name||'-' }}</a-descriptions-item>
            <a-descriptions-item label="工单类型">{{ ticketTypeLabel[detailTicket.ticket_type]||detailTicket.ticket_type }}</a-descriptions-item><a-descriptions-item label="风险等级">{{ detailTicket.risk_level }}</a-descriptions-item>
            <a-descriptions-item label="状态"><a-tag :color="statusMap[detailTicket.ticket_status]?.color">{{ statusMap[detailTicket.ticket_status]?.label }}</a-tag></a-descriptions-item><a-descriptions-item label="资源类型">{{ typeLabel[detailTicket.resource_type] }}</a-descriptions-item>
            <a-descriptions-item label="资源规格">{{ detailTicket.resource_count||1 }}台 · {{ detailTicket.cpu_cores }}核/{{ detailTicket.memory_gb }}GB</a-descriptions-item><a-descriptions-item label="操作系统">{{ detailTicket.ecs_os||'-' }}</a-descriptions-item>
            <a-descriptions-item label="审批人">{{ detailTicket.approver||'-' }}</a-descriptions-item><a-descriptions-item label="审批意见">{{ detailTicket.approve_comment||'-' }}</a-descriptions-item>
            <a-descriptions-item label="配置人">{{ detailTicket.provisioner||'-' }}</a-descriptions-item><a-descriptions-item label="配置结果">{{ detailTicket.provision_details||'-' }}</a-descriptions-item>
            <a-descriptions-item label="交付人">{{ detailTicket.deliverer||'-' }}</a-descriptions-item><a-descriptions-item label="交付意见">{{ detailTicket.deliver_comment||'-' }}</a-descriptions-item>
            <a-descriptions-item v-if="detailTicket.expire_at" label="有效期至"><a-tag color="red">{{ detailTicket.expire_at }}</a-tag></a-descriptions-item><a-descriptions-item v-if="detailTicket.expire_at" label="到期提醒">{{ {0:'未到提醒时间',1:'已提醒（3天前）',2:'已提醒（1天前）',3:'已到期转回收'}[detailTicket.expiry_remind_stage ?? 0] || '-' }}</a-descriptions-item>
            <a-descriptions-item v-if="detailTicket.maintenance_window" label="维护窗口">{{ detailTicket.maintenance_window }}</a-descriptions-item><a-descriptions-item v-if="detailTicket.rollback_plan" label="回滚方案">{{ detailTicket.rollback_plan }}</a-descriptions-item>
          </a-descriptions>
          <template v-if="detailAttachments.length">
            <a-divider orientation="left">附件</a-divider>
            <a-space direction="vertical" style="width:100%">
              <div v-if="detailAttachments.some(item=>item.kind==='contract')"><span style="font-weight:600;margin-right:8px">合同附件：</span><a v-for="item in detailAttachments.filter(i=>i.kind==='contract')" :key="item.id" style="margin-right:12px" @click.prevent="downloadAttachment(item)">{{ item.name }}（{{ (item.size/1024).toFixed(0) }}KB）</a></div>
              <div v-if="detailAttachments.some(item=>item.kind==='delivery')"><span style="font-weight:600;margin-right:8px">交付材料：</span><a v-for="item in detailAttachments.filter(i=>i.kind==='delivery')" :key="item.id" style="margin-right:12px" @click.prevent="downloadAttachment(item)">{{ item.name }}（{{ (item.size/1024).toFixed(0) }}KB）</a></div>
            </a-space>
          </template>
          <a-divider orientation="left">审批记录</a-divider>
          <a-timeline><a-timeline-item v-for="item in approvalHistory" :key="item.id" :color="item.decision==='approved'?'green':'red'">第 {{ item.stage_no }} 级 · {{ item.role_name }} · {{ item.approver }} · {{ item.decision==='approved'?'通过':'拒绝' }}<div style="color:var(--ant-color-text-secondary)">{{ item.comment||'无意见' }}</div></a-timeline-item></a-timeline>
        </template>
      </a-modal>

      <a-modal v-model:open="createVisible" title="创建资源工单" @ok="handleCreate" width="820px">
        <a-form layout="vertical">
          <a-row :gutter="16">
            <a-col :span="12"><a-form-item label="工单类型" required><a-select v-model:value="createForm.ticket_type"><a-select-option v-for="(label,key) in ticketTypeLabel" :key="key" :value="key">{{ label }}</a-select-option></a-select></a-form-item></a-col><a-col :span="8"><a-form-item label="所属业务项目（可选）"><a-input v-model:value="createForm.project_name" placeholder="如 二期改造 / 移动端" /></a-form-item></a-col>
            <a-col :span="12"><a-form-item label="工单名称" required><a-input v-model:value="createForm.ecs_name" placeholder="生产环境 Web 服务器" /></a-form-item></a-col>
            <a-col v-if="isExistingResourceTicket" :span="24"><a-form-item label="目标业务资源" required><a-select v-model:value="createForm.target_resource_id" show-search :options="businessResources.map(item=>({value:item.id,label:`${item.resource_type==='physical'?'【物理】':'【云】'}${item.ecs_name} / ${item.resource_type==='physical'?item.management_ip||item.business_ip||'无 IP':item.ip_address||'无 IP'}`}))" @change="(value:number)=>{const hit=businessResources.find(item=>item.id===value);if(hit){targetResourceType=hit.resource_type;createForm.resource_type=hit.resource_type;}}" /></a-form-item></a-col>
            <a-col v-if="isExistingResourceTicket" :span="24"><a-form-item label="目标配置/变更内容" required><a-textarea v-model:value="createForm.target_config" :rows="2" placeholder="说明变更后的配置或操作范围" /></a-form-item></a-col>
            <a-col v-if="isHighRiskTicket" :span="12"><a-form-item label="维护窗口" required><a-input v-model:value="createForm.maintenance_window" type="datetime-local" /></a-form-item></a-col>
            <a-col v-if="createForm.ticket_type==='reclaim'" :span="12"><a-form-item label="回收保留期截止时间"><a-input v-model:value="createForm.retention_until" type="datetime-local" /></a-form-item></a-col>
            <a-col v-if="isHighRiskTicket" :span="24"><a-form-item label="回滚方案" required><a-textarea v-model:value="createForm.rollback_plan" :rows="2" /></a-form-item></a-col>
            <a-col v-if="isHighRiskTicket" :span="12"><a-form-item><a-checkbox v-model:checked="createForm.backup_confirmed">已确认完成数据备份</a-checkbox></a-form-item></a-col><a-col v-if="isHighRiskTicket" :span="12"><a-form-item><a-checkbox v-model:checked="createForm.allow_interruption">允许维护窗口内业务中断</a-checkbox></a-form-item></a-col>
            <template v-if="createForm.ticket_type==='create'">
            <a-col :span="12"><a-form-item label="资源类型" required><a-select v-model:value="createForm.resource_type" @change="handleResourceTypeChange"><a-select-option value="cloud">云资产</a-select-option><a-select-option value="physical">物理资产</a-select-option></a-select></a-form-item></a-col>
            <a-col v-if="createForm.resource_type==='cloud'" :span="12"><a-form-item label="所属云平台" required><a-select v-model:value="createForm.cloud_platform_id" allow-clear :options="platforms.map(item=>({value:item.id,label:item.platform_name}))" @change="handlePlatformChange" /></a-form-item></a-col>
            <a-col v-if="createForm.resource_type==='physical'" :span="12"><a-form-item label="物理机房"><a-select v-model:value="createForm.machine_room_id" allow-clear placeholder="选择云平台下的物理机房" :options="rooms.filter(item=>!createForm.cloud_platform_id||item.platform_id===createForm.cloud_platform_id).map(item=>({value:item.id,label:item.room_name}))" /></a-form-item></a-col>
            <a-col :span="8"><a-form-item label="申请人（当前登录人）"><a-input :value="currentUserLabel" disabled /></a-form-item></a-col><a-col :span="8"><a-form-item label="应用系统（归属应用）" required><a-select v-model:value="createForm.application_id" :options="applications.map(a=>({value:a.id,label:a.name}))" placeholder="请选择业务应用" show-search option-filter-prop="label" @update:value="changeApplication">
            <template #dropdownRender="{ menuNode: menu }">
              <component :is="menu" />
              <a-divider style="margin:4px 0" />
              <div style="padding:4px 8px;display:flex;gap:8px">
                <a-input v-model:value="newAppName" placeholder="新业务应用名称" size="small" @press-enter="createAppInline" />
                <a-button type="primary" size="small" @click="createAppInline">新建</a-button>
              </div>
            </template>
          </a-select></a-form-item></a-col><a-col :span="8"><a-form-item label="合同编号（云框架合同）"><a-input v-model:value="createForm.contract_name" placeholder="如 HT-2026-政务云框架" /></a-form-item></a-col>
            <a-col :span="8"><a-form-item label="资源数量"><a-input-number v-model:value="createForm.resource_count" :min="1" style="width:100%" /></a-form-item></a-col><a-col :span="8"><a-form-item label="CPU 核数"><a-input-number v-model:value="createForm.cpu_cores" :min="1" style="width:100%" /></a-form-item></a-col><a-col :span="8"><a-form-item label="内存 GB"><a-input-number v-model:value="createForm.memory_gb" :min="1" style="width:100%" /></a-form-item></a-col>
            <a-col :span="8"><a-form-item label="实例规格"><a-input v-model:value="createForm.ecs_type" /></a-form-item></a-col><a-col :span="8"><a-form-item label="操作系统"><a-select v-model:value="createForm.ecs_os"><a-select-option value="Linux">Linux</a-select-option><a-select-option value="Windows">Windows</a-select-option></a-select></a-form-item></a-col><a-col :span="8"><a-form-item label="云区域（随平台自动带出）"><a-input v-model:value="createForm.cloud_region" disabled placeholder="选择云平台后自动带出其资源区" /></a-form-item></a-col>
            <a-col :span="8"><a-form-item label="系统盘类型"><a-input v-model:value="createForm.system_disk" /></a-form-item></a-col><a-col :span="8"><a-form-item label="系统盘 GB"><a-input-number v-model:value="createForm.system_disk_size_gb" :min="20" style="width:100%" /></a-form-item></a-col><a-col :span="8"><a-form-item label="数据盘"><a-input v-model:value="createForm.data_disk" placeholder="例如：500GB SSD" /></a-form-item></a-col>
            <a-col :span="12"><a-form-item label="预分配 IP"><a-input v-model:value="createForm.ip_address" /></a-form-item></a-col>
            <a-col :span="24"><a-form-item><a-checkbox v-model:checked="createForm.has_security_product">需要安全产品</a-checkbox></a-form-item></a-col>
            <a-col v-if="createForm.has_security_product" :span="24"><a-form-item label="安全产品"><a-select v-model:value="createForm.security_products" mode="multiple" :options="securityProducts.map(item=>({value:item.id,label:item.name}))" /></a-form-item></a-col>
            <a-col :span="8"><a-form-item label="部门（流程通知用）"><a-input v-model:value="createForm.department" placeholder="所属部门" /></a-form-item></a-col>
            <a-col :span="8"><a-form-item label="部门主管账号（可选）"><a-input v-model:value="createForm.supervisorUsername" placeholder="留空由系统管理员审批" /></a-form-item></a-col>
            </template>
            <a-col v-if="createForm.ticket_type!=='create'" :span="8"><a-form-item label="部门（流程通知用）"><a-input v-model:value="createForm.department" placeholder="所属部门" /></a-form-item></a-col>
            <a-col v-if="createForm.ticket_type!=='create'" :span="8"><a-form-item label="部门主管账号（可选）"><a-input v-model:value="createForm.supervisorUsername" placeholder="留空由系统管理员审批" /></a-form-item></a-col>
            <a-col v-if="['create','renew'].includes(createForm.ticket_type)" :span="8"><a-form-item :label="createForm.ticket_type==='renew'?'续期至（新有效期，必填）':'有效期至（临时资源到期时间）'" :required="createForm.ticket_type==='renew'"><a-input v-model:value="createForm.expire_at" type="datetime-local" /><span style="color:var(--ant-color-text-secondary);font-size:12px">到期前 3 天、1 天会提醒申请人与运维；到期未续期将自动进入回收流程</span></a-form-item></a-col>
            <a-col :span="24"><a-form-item label="申请说明"><a-textarea v-model:value="createForm.remarks" :rows="3" /></a-form-item></a-col>
          </a-row>
        </a-form>
      </a-modal>
      <FlowActionModal
        v-model:comment="flowAction.comment"
        v-model:open="flowAction.visible"
        :placeholder="flowAction.mode==='reject'?'拒绝原因':'审批备注（可选）'"
        :required="flowAction.mode==='reject'"
        :title="`${actionLabel(flowAction.mode)}：${flowAction.title}`"
        @ok="submitFlowAction"
      />
      <a-modal v-model:open="deliverVisible" title="确认交付" @ok="confirmDeliver">
        <a-form layout="vertical">
          <a-form-item label="交付备注"><a-textarea v-model:value="deliverComment" :rows="2" placeholder="交付说明、验收结论等" /></a-form-item>
          <a-form-item label="交付材料（验收报告、配置清单等；支持 Word / PDF / Excel / 压缩包，单个 ≤50MB）">
            <a-upload :file-list="deliverFiles" accept=".doc,.docx,.pdf,.xls,.xlsx,.zip,.rar,.7z" :before-upload="uploadDeliverFile" :remove="removeDeliverAttachment">
              <a-button :loading="uploading">选择文件上传</a-button>
            </a-upload>
          </a-form-item>
        </a-form>
      </a-modal>
      <a-modal v-model:open="provisionVisible" title="登记资源配置" :confirm-loading="provisioning" @ok="handleProvision" width="560px">
        <a-alert message="当前阶段记录人工或外部平台配置结果，不会直接调用云厂商创建实例；未选择云凭据时按人工登记处理（配置说明必填）。" type="info" show-icon style="margin-bottom:16px" />
        <a-form layout="vertical">
          <a-form-item label="云厂商对接配置（留空=人工登记）"><a-select v-model:value="provisionForm.config_id" allow-clear :options="providerConfigs.filter(item=>item.platform_id===provisionTicketRecord?.cloud_platform_id&&['active','enabled'].includes(item.status)).map(item=>({value:item.id,label:`${item.account_name} / ${item.region_name}`}))" placeholder="选择实际用于开通的凭据；无凭据时留空并填写配置说明" /></a-form-item>
          <a-form-item label="镜像 ID" required><a-input v-model:value="provisionForm.image_id" placeholder="云平台中的镜像 ID" /></a-form-item>
          <a-form-item label="实例规格"><a-input v-model:value="provisionForm.flavor" placeholder="例如 ecs.c6.large" /></a-form-item>
          <a-form-item label="可用区" required><a-input v-model:value="provisionForm.availability_zone" placeholder="例如 cn-hangzhou-h" /></a-form-item>
          <a-form-item label="子网 / 交换机 ID" required><a-input v-model:value="provisionForm.subnet_id" /></a-form-item>
          <a-form-item label="VPC ID（腾讯云必填）"><a-input v-model:value="provisionForm.vpc_id" /></a-form-item>
          <a-form-item label="安全组 ID" required><a-select v-model:value="provisionForm.security_groups" mode="tags" :token-separators="[',']" placeholder="输入安全组 ID，回车添加" /></a-form-item>
          <a-form-item label="配置说明"><a-textarea v-model:value="provisionForm.details" :rows="3" /></a-form-item>
        </a-form>
      </a-modal>
  </Page>
</template>
