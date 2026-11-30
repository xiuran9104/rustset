<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';

import { computed, onActivated, ref } from 'vue';
import { useRouter } from 'vue-router';

import { Page } from '@vben/common-ui';
import { downloadFileFromBlobPart, handleTree, isEmpty } from '@vben/utils';

import { Card, message } from 'ant-design-vue';

import type { ScanAssetSegmentApi } from '#/api/scan/asset-segment';
import type { ScanResourceIpApi } from '#/api/scan/resource-ip';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { getCloudPlatformList, getCloudZoneList } from '#/api/scan/cloud-platform';
import { getBusinessApplicationList } from '#/api/scan/business-application';
import {
  createAssetSegment,
  deleteAssetSegment,
  getAssetSegmentList,
  updateAssetSegment,
} from '#/api/scan/asset-segment';
import { getResourceIpList, replaceResourceIps } from '#/api/scan/resource-ip';
import { getSimpleDictDataList } from '#/api/system/dict/data';
import { getSimpleUserList } from '#/api/system/user';
import { DeptTreeSelect } from '#/views/system/dept/components';
import { useDeptTreeFilter } from '../../composables/useDeptTreeFilter';
import {
  createCloudResource,
  deleteCloudResource,
  deleteCloudResourceList,
  exportCloudResource,
  getCloudResourceList,
  importCloudResource,
  importCloudResourceTemplate,
  updateCloudResource,
} from '#/api/scan/cloud-resource';
import { getMachineRoomList } from '#/api/scan/machine-room';
import { getDeptList } from '#/api/system/dept';
import {
  createPhysicalResource,
  deletePhysicalResource,
  deletePhysicalResourceList,
  exportPhysicalResource,
  getPhysicalResourceList,
  importPhysicalResource,
  importPhysicalResourceTemplate,
  updatePhysicalResource,
} from '#/api/scan/physical-resource';

import PhysicalNetworkFields from './PhysicalNetworkFields.vue';
import ExcelImportModal from '../../components/ExcelImportModal.vue';

const props = defineProps<{ fixedResourceType: 'cloud' | 'physical' }>();

const router = useRouter();

/** 闭环入口：从台账行直接发起针对该资源的工单（变更/停机/回收）。 */
function openTicket(record: Resource) {
  router.push({
    path: '/ops-center/resource-ticket',
    query: { resource: String(record.id), type: 'migration' },
  });
}

interface Resource {
  id?: number;
  resource_type?: string;
  dept_id?: number;
  ecs_name: string;
  ecs_status: string;
  cloud_region: string;
  cloud_category?: string;
  customer_name?: string;
  customer_user_id?: number;
  application_id?: number;
  application_name?: string;
  cpu_cores: number;
  memory_gb: number;
  ip_address: string;
  application_status: string;
  delivery_status: string;
  machine_room_id?: number;
  cloud_platform_id?: number;
  platform_name?: string;
  zone_name?: string;
  cabinet_no?: string;
  rack_start_u?: number;
  rack_end_u?: number;
  serial_number?: string;
  hardware_model?: string;
  ipmi_address?: string;
  warranty_expiry?: string;
  project_name?: string;
  business_owner?: string;
  contract_name?: string;
  supplier_name?: string;
  deployment_type?: string;
  management_ip?: string;
  business_ip?: string;
  network_cidr?: string;
  expire_at?: string;
  gateway?: string;
  vlan_id?: string;
  dns_servers?: string;
  mac_address?: string;
  ecs_type: string;
  ecs_os: string;
  system_disk: string;
  system_disk_size_gb: number;
  has_security_product: boolean;
  // 合规（0093，原发现资产页并入）
  classified_protection_level?: string;
  classified_protection_assessed?: boolean;
  classified_protection_assessor?: string;
  classified_protection_assessment_date?: string | null;
  classified_protection_score?: number | null;
  classified_protection_filed?: boolean;
  classified_protection_filing_date?: string | null;
  classified_protection_filing_number?: string;
  classified_protection_filing_authority?: string;
  cryptography_assessed?: boolean;
  cryptography_assessment_level?: string;
  cryptography_assessment_date?: string | null;
  cryptography_assessment_number?: string;
  ports?: string;
  last_scanned?: string;
}

const isPhysical = computed(() => props.fixedResourceType === 'physical');
const pageMeta = computed(() =>
  isPhysical.value
    ? {
        title: '物理资产',
        subtitle: '维护物理服务器台账、部署归属和网络配置',
        createLabel: '新建物理服务器',
        entity: '物理服务器',
      }
    : {
        title: '云资产',
        subtitle: '维护云服务器台账、规格、区域与交付状态',
        createLabel: '新建云服务器',
        entity: '云服务器',
      },
);

const data = ref<Resource[]>([]);
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
const rooms = ref<any[]>([]);
const applications = ref<any[]>([]);
const platforms = ref<any[]>([]);
const zones = ref<any[]>([]);
const users = ref<any[]>([]);

/* ---------- IP 子表（0089）：NAT 公网/政务网等动态地址，类型走字典 ---------- */
type IpRow = ScanResourceIpApi.ResourceIp;
interface IpDraft {
  ip: string;
  ip_type: string;
  remark: string;
}
/** 本资源类型全量地址行（列表联搜 + 行内 +N 徽标）。 */
const ipRows = ref<IpRow[]>([]);
/** 弹窗内编辑副本，随主表单保存整体替换。 */
const editIps = ref<IpDraft[]>([]);
/** IP 类型下拉：字典 infra_resource_ip_type（后台可扩展），拉取失败时退回内置默认。
    服务器/主用 IP 由主表字段表达，清单类型不含 server（0090 已下线）。 */
const ipTypeOptions = ref<{ label: string; value: string }[]>([
  { label: 'NAT公网IP', value: 'nat_public' },
  { label: 'NAT政务网IP', value: 'nat_gov' },
  { label: '政务内网IP', value: 'intranet' },
  { label: '其他', value: 'other' },
]);
(async () => {
  try {
    const dictRows = await getSimpleDictDataList();
    const options = dictRows
      .filter(
        (item) =>
          item.dictType === 'infra_resource_ip_type' && item.status === 0,
      )
      .sort((a, b) => (a.sort ?? 0) - (b.sort ?? 0))
      .map((item) => ({ label: item.label, value: item.value }));
    if (options.length) ipTypeOptions.value = options;
  } catch {
    /* 字典不可用时保留内置默认五类 */
  }
})();
function rowIpsOf(resourceId?: number) {
  return resourceId
    ? ipRows.value.filter((row) => row.resource_id === resourceId)
    : [];
}
function extraIpCount(resourceId?: number) {
  return rowIpsOf(resourceId).length;
}
/** 扫描产物（0093）：开放端口数（ports 为整数数组 JSON）。 */
const scanPortCount = computed(() => {
  try {
    const parsed = JSON.parse(form.value.ports || '[]');
    return Array.isArray(parsed) ? parsed.length : 0;
  } catch {
    return 0;
  }
});

/* ---------- 云资产/物理资产网段管理（0097：按钮归各自台账页） ---------- */
const segmentVisible = ref(false);
const segmentDept = ref<any>(undefined);
const segmentList = ref<ScanAssetSegmentApi.AssetSegment[]>([]);
const segmentFormVisible = ref(false);
const segmentEditingId = ref<number>();
const segmentForm = ref<ScanAssetSegmentApi.AssetSegment>(defaultSegmentForm());
const segmentTitle = computed(() =>
  isPhysical.value ? '物理资产网段' : '云资产网段',
);
const segmentColumns = [
  { title: '网段', dataIndex: 'cidr' },
  { title: '网关', dataIndex: 'gateway', width: 150 },
  { title: '操作', key: 'action', width: 120 },
];

function defaultSegmentForm(): ScanAssetSegmentApi.AssetSegment {
  return {
    asset_type: props.fixedResourceType,
    cidr: '',
    gateway: '',
    deptId: segmentDept.value?.id,
  };
}

/** 树节点铅笔：管理该部门绑定的网段（云页=云段，物理页=物理段）。 */
function handleDeptEdit(dept: any) {
  segmentDept.value = dept;
  segmentVisible.value = true;
  loadSegments();
}

async function loadSegments() {
  // 只列该部门节点绑定的网段。
  const deptId = segmentDept.value?.id ?? null;
  const all = await getAssetSegmentList();
  segmentList.value = all.filter(
    (row) =>
      row.asset_type === props.fixedResourceType &&
      (row.deptId ?? null) === deptId,
  );
}

function extractMessage(error: unknown, fallback: string) {
  return error instanceof Error && error.message ? error.message : fallback;
}

function openSegmentCreate() {
  segmentEditingId.value = undefined;
  segmentForm.value = defaultSegmentForm();
  segmentFormVisible.value = true;
}

function openSegmentEdit(row: ScanAssetSegmentApi.AssetSegment) {
  segmentEditingId.value = row.id;
  segmentForm.value = { ...row };
  segmentFormVisible.value = true;
}

async function handleSegmentSubmit() {
  if (!segmentForm.value.cidr.trim()) {
    message.warning('请填写网段');
    return;
  }
  try {
    if (segmentEditingId.value) {
      await updateAssetSegment(segmentEditingId.value, segmentForm.value);
      message.success('网段已更新');
    } else {
      // create 支持批量（逗号/换行多表达式）；已存在的段后端静默跳过。
      const created = Number(
        (await createAssetSegment({
          ...segmentForm.value,
          deptId: segmentDept.value?.id,
        })) ?? 0,
      );
      message.success(
        created > 0 ? `已创建 ${created} 条网段` : '网段均已存在，未新增',
      );
    }
    segmentFormVisible.value = false;
    await loadSegments();
  } catch (error) {
    message.error(extractMessage(error, '保存失败'));
  }
}

async function handleSegmentDelete(row: ScanAssetSegmentApi.AssetSegment) {
  try {
    await deleteAssetSegment(row.id!);
    message.success('已删除');
    await loadSegments();
  } catch (error) {
    message.error(extractMessage(error, '删除失败'));
  }
}
function addIpRow() {
  editIps.value.push({
    ip: '',
    ip_type: ipTypeOptions.value[0]?.value || 'server',
    remark: '',
  });
}

const emptyForm = (): Resource => ({
  resource_type: props.fixedResourceType,
  ecs_name: '',
  ecs_status: isPhysical.value ? 'available' : '运行中',
  cloud_region: '',
  customer_name: '',
  cpu_cores: 4,
  memory_gb: 8,
  ip_address: '',
  application_status: '待审核',
  delivery_status: '待交付',
  deployment_type: isPhysical.value ? 'standalone' : 'cloud_managed',
  ecs_type: '',
  ecs_os: '',
  system_disk: '',
  system_disk_size_gb: 0,
  has_security_product: false,
  // 合规（0093）：等保 9 + 密评 4，日期用 null（空串会打穿 date 列）
  classified_protection_level: '',
  classified_protection_assessed: false,
  classified_protection_assessor: '',
  classified_protection_assessment_date: null,
  classified_protection_score: null,
  classified_protection_filed: false,
  classified_protection_filing_date: null,
  classified_protection_filing_number: '',
  classified_protection_filing_authority: '',
  cryptography_assessed: false,
  cryptography_assessment_level: '',
  cryptography_assessment_date: null,
  cryptography_assessment_number: '',
  ports: '[]',
  last_scanned: '',
});
const form = ref<Resource>(emptyForm());

/* ---------- 部门（0081）：列表名称列 + 编辑树选择 + 存量补挂 ---------- */
const deptRows = ref<{ id: number; name: string; parent_id?: number }[]>([]);
const deptTree = ref<any[]>([]);
async function loadDeptTree() {
  try {
    const flat = await getDeptList();
    deptRows.value = flat;
    deptTree.value = handleTree(flat) as any[];
  } catch {
    deptRows.value = [];
    deptTree.value = [];
  }
}
loadDeptTree();
function deptName(id?: number) {
  return deptRows.value.find((item) => item.id === id)?.name || '-';
}

const deploymentLabel: Record<string, string> = {
  cloud_managed: '云平台自有节点',
  datacenter_managed: '机柜托管',
  standalone: '本地自建',
};
const statusLabel: Record<string, string> = {
  available: '空闲',
  allocated: '已分配',
  maintenance: '维修中',
  offline: '已下线',
  retired: '已退役',
};

const api = computed(() =>
  isPhysical.value
    ? {
        list: getPhysicalResourceList,
        create: createPhysicalResource,
        update: updatePhysicalResource,
        remove: deletePhysicalResource,
        removeList: deletePhysicalResourceList,
        export: exportPhysicalResource,
        importTemplate: importPhysicalResourceTemplate,
        import: importPhysicalResource,
      }
    : {
        list: getCloudResourceList,
        create: createCloudResource,
        update: updateCloudResource,
        remove: deleteCloudResource,
        removeList: deleteCloudResourceList,
        export: exportCloudResource,
        importTemplate: importCloudResourceTemplate,
        import: importCloudResource,
      },
);
const permissionCode = computed(() => (suffix: string) =>
  isPhysical.value
    ? `infra:physical-resource:${suffix}`
    : `infra:cloud-resource:${suffix}`,
);

async function fetchData() {
  try {
    const [resources, roomRows, platformRows, zoneRows, userRows, appRows, resourceIpRows] =
      await Promise.all([
        api.value.list(),
        getMachineRoomList(),
        getCloudPlatformList(),
        getCloudZoneList(),
        // 客户参考数据走 simple-list（全量、无 200 条截断），替代 getUserPage(500)
        getSimpleUserList(),
        getBusinessApplicationList(),
        getResourceIpList(props.fixedResourceType),
      ]);
    data.value = resources as any;
    rooms.value = roomRows as any;
    platforms.value = platformRows as any;
    zones.value = zoneRows as any;
    users.value = userRows as any;
    applications.value = appRows as any;
    ipRows.value = resourceIpRows as any;
  } catch {
    message.error('加载失败');
  }
}

/* ---------- 部门树筛选（0081，同用户管理交互：本部门 + 子孙） ---------- */
const { matchesDept, selectDept, selectUnassigned, unassignedOnly } = useDeptTreeFilter();
async function handleDeptSelect(dept?: any) {
  await selectDept(dept);
  gridApi.query();
}

/* ---------- Excel 导入导出（首列部门路径，导出可回导） ---------- */
const importVisible = ref(false);

async function handleExport() {
  const data = await api.value.export();
  downloadFileFromBlobPart({
    fileName: `${pageMeta.value.entity}.xlsx`,
    source: data,
  });
}

/* ---------- 表格：台账为只读全量接口，query 内多条件过滤 + 切片分页 ---------- */
async function queryResources(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  // 每次查询重拉台账与参考数据，与 fetchData 同源（表单下拉/上架位置随之刷新）。
  await fetchData();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  // 行经 compat 转下划线键：部门字段为 dept_id。
  const rows = data.value.filter((row) => {
    if (!matchesDept(row, 'dept_id')) return false;
    if (!keyword) return true;
    // IP 联搜：主表 ip_address 之外，IP 子表（NAT 公网/政务网等）同样命中。
    const extraIps = rowIpsOf(row.id).map((ip) => ip.ip);
    return [
      row.ecs_name,
      row.cloud_region,
      row.customer_name,
      row.ip_address,
      ...extraIps,
      row.application_name,
      row.project_name,
      row.business_owner,
    ]
      .filter(Boolean)
      .some((value) => String(value).toLowerCase().includes(keyword));
  });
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
          placeholder: '搜索名称、区域、客户或 IP',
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
      { field: 'ecs_name', title: '名称', minWidth: 150, align: 'left' },
      ...(isPhysical.value
        ? [
            {
              field: 'deployment_type',
              title: '部署方式',
              width: 110,
              slots: { default: 'deploymentType' },
            },
            {
              field: 'rack_location',
              title: '上架位置',
              minWidth: 170,
              slots: { default: 'rackLocation' },
            },
          ]
        : []),
      {
        field: 'ecs_status',
        title: '状态',
        width: 90,
        slots: { default: 'ecsStatus' },
      },
      { field: 'customer_name', title: '客户', width: 110 },
      {
        field: 'dept_id',
        title: '部门',
        minWidth: 110,
        formatter: ({ cellValue }) => deptName(cellValue),
      },
      {
        field: 'classified_protection_level',
        title: '等保',
        width: 80,
      },
      { field: 'spec', title: '规格', width: 110, slots: { default: 'spec' } },
      {
        field: 'ip_address',
        title: 'IP',
        minWidth: 110,
        slots: { default: 'ip' },
      },
      {
        field: 'expire_at',
        title: '到期时间',
        width: 105,
        slots: { default: 'expireAt' },
      },
      {
        field: 'action',
        title: '操作',
        width: 260,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryResources } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<Resource>,
  gridEvents: {
    checkboxAll: handleRowCheckboxChange,
    checkboxChange: handleRowCheckboxChange,
  },
});

// keep-alive 标签页切回时刷新，机房/云平台增改后下拉不会过期（首次加载由表格代理自动查询）
onActivated(() => gridApi.query());

async function openCreate() {
  await fetchData();
  editingId.value = undefined;
  form.value = emptyForm();
  editIps.value = [];
  modalVisible.value = true;
}

async function openEdit(r: Resource) {
  await fetchData();
  editingId.value = r.id;
  // 以 emptyForm 兜底合并：列表行不含 resource_type 等默认字段，直接展开会让
  // 云资产/物理资产的专属表单区块在编辑弹窗里消失，与新建弹窗不一致
  form.value = { ...emptyForm(), ...r, has_security_product: !!r.has_security_product };
  editIps.value = rowIpsOf(r.id).map(({ ip, ip_type, remark }) => ({
    ip,
    ip_type,
    remark: remark || '',
  }));
  modalVisible.value = true;
}

/** 云资产选定平台后，区域随平台所属资源区自动带出。 */
function changeCloudPlatform(platformId: number) {
  const platform = platforms.value.find((item) => item.id === platformId);
  const zone = zones.value.find((item) => item.id === platform?.zone_id);
  form.value.cloud_platform_id = platformId;
  form.value.platform_name = platform?.platform_name || '';
  form.value.zone_name = zone?.zone_name || '';
  form.value.cloud_region = zone?.zone_name || platform?.platform_name || '';
}

/** 应用归属账户：选定业务应用后同时落 application_id 与显示名。 */
function changeApplication(appId: number) {
  const app = applications.value.find((item) => item.id === appId);
  form.value.application_id = appId;
  form.value.application_name = app?.name || '';
}

/** 客户从系统用户中选定，名称随选择自动带出。 */
function changeCustomer(userId: number) {
  const u = users.value.find((item) => item.id === userId);
  form.value.customer_user_id = userId;
  form.value.customer_name = u?.nickname || u?.username || '';
}

async function handleSubmit() {
  if (
    form.value.resource_type === 'cloud' &&
    !form.value.cloud_platform_id
  ) {
    message.warning('请选择归属云平台');
    return;
  }
  if (
    form.value.resource_type === 'physical' &&
    form.value.deployment_type === 'cloud_managed' &&
    !form.value.cloud_platform_id
  ) {
    message.warning('云平台自有节点必须选择归属云平台');
    return;
  }
  if (
    form.value.resource_type === 'physical' &&
    form.value.deployment_type !== 'standalone' &&
    !form.value.machine_room_id
  ) {
    message.warning('请选择物理机房');
    return;
  }
  if (
    form.value.resource_type === 'physical' &&
    form.value.deployment_type !== 'standalone' &&
    (!form.value.cabinet_no?.trim() ||
      !form.value.rack_start_u ||
      !form.value.rack_end_u ||
      form.value.rack_end_u < form.value.rack_start_u)
  ) {
    message.warning('请填写机柜编号和有效的起止 U 位');
    return;
  }
  if (
    form.value.resource_type === 'physical' &&
    form.value.deployment_type !== 'cloud_managed' &&
    (!(form.value.management_ip || form.value.business_ip) ||
      !form.value.network_cidr ||
      !form.value.gateway)
  ) {
    message.warning('请填写管理/业务 IP、网段和网关');
    return;
  }
  // 合规日期/分数：空串转 undefined（不写该列），避免打穿 date/numeric 列
  const payload: Record<string, unknown> = { ...form.value };
  for (const key of [
    'classified_protection_assessment_date',
    'classified_protection_filing_date',
    'cryptography_assessment_date',
  ]) {
    if (payload[key] === '') payload[key] = undefined;
  }
  if (payload.classified_protection_score === '') {
    payload.classified_protection_score = undefined;
  }
  let targetId = editingId.value ?? 0;
  if (editingId.value) {
    await api.value.update(editingId.value, payload as any);
    message.success('更新成功');
  } else {
    // create 返回新资源 id（ApiResponse data），供 IP 子表挂载。
    targetId = Number((await api.value.create(payload as any)) ?? 0);
    message.success('创建成功');
  }
  // IP 清单随主表单一起保存：整体替换（后端软删旧行 + 插入新行）。
  const savedIps: ScanResourceIpApi.IpPayload[] = editIps.value
    .filter((row) => row.ip.trim())
    .map((row) => ({
      ip: row.ip.trim(),
      ipType: row.ip_type,
      remark: row.remark.trim() || undefined,
    }));
  if (targetId > 0) {
    try {
      await replaceResourceIps(props.fixedResourceType, targetId, savedIps);
    } catch {
      message.warning('IP 清单保存失败，主表已保存，请重新编辑补存');
    }
  }
  modalVisible.value = false;
  gridApi.query();
}

async function handleDelete(row: Resource) {
  if (!row.id) return;
  await api.value.remove(row.id);
  gridApi.query();
}

/* ---------- 批量删除：勾选行 + 工具栏按钮（权限同单行删除） ---------- */
const checkedIds = ref<number[]>([]);
function handleRowCheckboxChange({
  records,
}: {
  records: Resource[];
}) {
  checkedIds.value = records.map((row) => row.id!).filter((id) => !!id);
}
async function handleDeleteBatch() {
  if (isEmpty(checkedIds.value)) return;
  await api.value.removeList(checkedIds.value);
  message.success('已删除');
  checkedIds.value = [];
  gridApi.query();
}
</script>

<template>
  <Page auto-content-height>
    <div class="flex h-full w-full">
      <Card class="mr-6 h-full w-1/6">
        <DeptTreeSelect editable @edit="handleDeptEdit" @select="handleDeptSelect" />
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
        <a-page-header
          :title="pageMeta.title"
          :sub-title="pageMeta.subtitle"
          style="background: var(--ant-color-bg-container); border-radius: 8px; margin-bottom: 16px; padding: 16px 24px"
        />
        <Grid>
        <template #toolbar-tools>
          <TableAction
            :actions="[
              {
                label: pageMeta.createLabel,
                type: 'primary',
                icon: ACTION_ICON.ADD,
                auth: [permissionCode('create')],
                onClick: openCreate,
              },
              {
                label: 'Excel 导入',
                type: 'primary',
                icon: ACTION_ICON.UPLOAD,
                auth: [permissionCode('create')],
                onClick: () => (importVisible = true),
              },
              {
                label: '导出',
                type: 'primary',
                icon: ACTION_ICON.DOWNLOAD,
                auth: [permissionCode('query')],
                onClick: handleExport,
              },
              {
                label: '批量删除',
                type: 'primary',
                danger: true,
                icon: ACTION_ICON.DELETE,
                disabled: isEmpty(checkedIds),
                auth: [permissionCode('delete')],
                popConfirm: {
                  title: `确认删除选中的 ${checkedIds.length} 条?`,
                  confirm: handleDeleteBatch,
                },
              },

            ]"
          />
        </template>
        <template #deploymentType="{ row }">
          {{ deploymentLabel[row.deployment_type || ''] || '-' }}
        </template>
        <template #rackLocation="{ row }">
          {{
            rooms.find((room) => room.id === row.machine_room_id)
              ?.room_name ||
            (row.deployment_type === 'standalone' ? '本地自建' : '-')
          }}<span v-if="row.cabinet_no"> / {{ row.cabinet_no }}</span>
          <span v-if="row.rack_start_u">
            / U{{ row.rack_start_u }}-U{{ row.rack_end_u }}</span
          >
        </template>
        <template #ecsStatus="{ row }">
          <a-tag
            :color="
              ['运行中', 'available', 'allocated'].includes(row.ecs_status)
                ? 'green'
                : row.ecs_status === 'maintenance'
                  ? 'orange'
                  : 'default'
            "
          >
            {{ statusLabel[row.ecs_status] || row.ecs_status }}
          </a-tag>
        </template>
        <template #spec="{ row }">
          {{ row.cpu_cores }}核 / {{ row.memory_gb }}GB
        </template>
        <template #ip="{ row }">
          {{
            isPhysical
              ? row.management_ip || row.business_ip || '-'
              : row.ip_address || '-'
          }}<a-tag
            v-if="!isPhysical && extraIpCount(row.id) > 0"
            class="ml-1"
            color="blue"
          >
            +{{ extraIpCount(row.id) }}
          </a-tag>
        </template>
        <template #expireAt="{ row }">
          <a-tag
            v-if="row.expire_at"
            :color="
              new Date(row.expire_at.replace('T', ' ')) < new Date()
                ? 'red'
                : new Date(row.expire_at.replace('T', ' ')).getTime() -
                    Date.now() <
                  30 * 86400_000
                  ? 'orange'
                  : 'blue'
            "
          >
            {{ row.expire_at }}
          </a-tag>
          <template v-else>-</template>
        </template>
        <template #action="{ row }">
          <TableAction
            :actions="[
              {
                label: '工单',
                type: 'link',
                auth: ['infra:resource-ticket:create'],
                onClick: openTicket.bind(null, row),
              },
              {
                label: '编辑',
                type: 'link',
                icon: ACTION_ICON.EDIT,
                auth: [permissionCode('update')],
                onClick: openEdit.bind(null, row),
              },
              {
                label: '删除',
                type: 'link',
                danger: true,
                icon: ACTION_ICON.DELETE,
                auth: [permissionCode('delete')],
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
      <ExcelImportModal
        v-model:open="importVisible"
        :title="`导入${pageMeta.entity}`"
        :load-template="api.importTemplate"
        :submit="api.import"
        :template-name="`${pageMeta.entity}导入模板.xlsx`"
        @success="gridApi.query()"
      />
      <!-- 云资产/物理资产网段管理（0097：入口归各自台账页） -->
      <a-modal
        v-model:open="segmentVisible"
        :title="`${segmentTitle}管理`"
        :footer="null"
        width="760px"
      >
        <div class="mb-3">
          <a-button
            type="primary"
            size="small"
            v-access:code="['infra:asset-segment:create']"
            @click="openSegmentCreate"
          >
            新增网段
          </a-button>
        </div>
        <a-table
          :data-source="segmentList"
          :columns="segmentColumns"
          :pagination="false"
          row-key="id"
          size="small"
        >
          <template #bodyCell="{ column, record }">
            <template v-if="column.key === 'action'">
              <a-space :size="8">
                <a-button
                  size="small"
                  type="link"
                  v-access:code="['infra:asset-segment:update']"
                  @click="openSegmentEdit(record)"
                >
                  编辑
                </a-button>
                <a-popconfirm
                  title="确认删除该网段？"
                  @confirm="handleSegmentDelete(record)"
                >
                  <a-button danger size="small" type="link" v-access:code="['infra:asset-segment:delete']">
                    删除
                  </a-button>
                </a-popconfirm>
              </a-space>
            </template>
          </template>
        </a-table>
        <a-modal
          v-model:open="segmentFormVisible"
          :title="segmentEditingId ? '编辑网段' : '新增网段'"
          width="520px"
          @ok="handleSegmentSubmit"
        >
          <a-form layout="vertical">
            <a-form-item
              label="网段"
              required
              extra="支持单 IP / CIDR / 范围（10.1.1.5-10.1.1.20 或 10.1.1.5-50）/ 逗号换行批量；已存在的自动跳过"
            >
              <a-input v-model:value="segmentForm.cidr" placeholder="如 10.40.0.0/16；10.20.1.0/24" />
            </a-form-item>
            <a-form-item label="网关" extra="可留空">
              <a-input v-model:value="segmentForm.gateway" placeholder="如 10.40.0.1" />
            </a-form-item>
          </a-form>
        </a-modal>
      </a-modal>

      <a-modal
        v-model:open="modalVisible"
        :title="(editingId ? '编辑' : '新建') + pageMeta.entity"
        width="760px"
        @ok="handleSubmit"
      >
        <a-form layout="vertical">
          <a-row :gutter="16">
            <a-col :span="12">
              <a-form-item label="名称" required>
                <a-input v-model:value="form.ecs_name" />
              </a-form-item>
            </a-col>
            <PhysicalNetworkFields
              v-if="form.resource_type === 'physical'"
              v-model:form="form"
              :rooms="rooms"
              :platforms="platforms"
            />
            <a-col :span="8">
              <a-form-item label="状态" required>
                <a-select
                  v-if="form.resource_type === 'physical'"
                  v-model:value="form.ecs_status"
                >
                  <a-select-option value="available">空闲</a-select-option>
                  <a-select-option value="allocated">已分配</a-select-option>
                  <a-select-option value="maintenance">维修中</a-select-option>
                  <a-select-option value="offline">已下线</a-select-option>
                  <a-select-option value="retired">已退役</a-select-option>
                </a-select>
                <a-select v-else v-model:value="form.ecs_status">
                  <a-select-option value="运行中">运行中</a-select-option>
                  <a-select-option value="已停止">已停止</a-select-option>
                  <a-select-option value="异常">异常</a-select-option>
                </a-select>
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="CPU核数">
                <a-input-number
                  v-model:value="form.cpu_cores"
                  :min="1"
                  style="width: 100%"
                />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="内存(GB)">
                <a-input-number
                  v-model:value="form.memory_gb"
                  :min="1"
                  style="width: 100%"
                />
              </a-form-item>
            </a-col>
            <a-col :span="8">
              <a-form-item label="所属部门">
                <a-tree-select
                  v-model:value="form.dept_id"
                  :tree-data="deptTree"
                  :field-names="{ children: 'children', label: 'name', value: 'id' }"
                  allow-clear
                  placeholder="选择部门（可留空）"
                  tree-default-expand-all
                  tree-line
                />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'cloud'" :span="12">
              <a-form-item label="归属云平台" required>
                <a-select
                  v-model:value="form.cloud_platform_id"
                  :options="platforms.map(p => ({ value: p.id, label: p.platform_name }))"
                  placeholder="请选择云平台"
                  @update:value="changeCloudPlatform"
                />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'cloud'" :span="12">
              <a-form-item label="区域（随平台自动带出）">
                <a-input v-model:value="form.cloud_region" disabled placeholder="选择云平台后自动带出其资源区" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="区域" required>
                <a-input v-model:value="form.cloud_region" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="客户" required>
                <a-select
                  v-model:value="form.customer_user_id"
                  :options="users.map(u => ({ value: u.id, label: u.nickname || u.username }))"
                  placeholder="请选择客户用户"
                  show-search
                  option-filter-prop="label"
                  @update:value="changeCustomer"
                />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="SN 序列号">
                <a-input v-model:value="form.serial_number" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="硬件型号">
                <a-input v-model:value="form.hardware_model" placeholder="如 Dell R740" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="带外 IP（BMC/IPMI）">
                <a-input v-model:value="form.ipmi_address" placeholder="如 10.10.1.100" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="保修到期">
                <a-input v-model:value="form.warranty_expiry" placeholder="如 2027-12-31" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="采购立项项目">
                <a-input v-model:value="form.project_name" placeholder="如 2026年政务云扩容项目" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="合同编号">
                <a-input v-model:value="form.contract_name" placeholder="如 HT-2026-001" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'physical'" :span="12">
              <a-form-item label="供应商（可选）">
                <a-input v-model:value="form.supplier_name" placeholder="如 联想/戴尔/集成商名称" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'cloud'" :span="12">
              <a-form-item label="服务器IP（主用）" required>
                <a-input v-model:value="form.ip_address" />
              </a-form-item>
            </a-col>
            <a-col :span="12">
              <a-form-item label="归属应用">
                <a-select
                  v-model:value="form.application_id"
                  :options="applications.map(a => ({ value: a.id, label: a.name }))"
                  placeholder="请选择业务应用（归属账户）"
                  show-search
                  option-filter-prop="label"
                  allow-clear
                  @update:value="changeApplication"
                />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'cloud'" :span="12">
              <a-form-item label="合同编号（云框架合同）">
                <a-input v-model:value="form.contract_name" placeholder="如 HT-2026-政务云框架" />
              </a-form-item>
            </a-col>
            <a-col v-if="form.resource_type === 'cloud'" :span="12">
              <a-form-item label="所属业务项目">
                <a-input v-model:value="form.project_name" placeholder="如 惠企通平台 / 不动产系统" />
              </a-form-item>
            </a-col>
          </a-row>
          <!-- 等保信息（0093，原发现资产页并入）：测评/备案联动禁用 -->
          <a-divider class="my-2" plain>等保信息</a-divider>
          <a-row :gutter="16">
            <a-col :span="8"><a-form-item label="等保级别">
              <a-select
                v-model:value="form.classified_protection_level"
                allow-clear
                :options="[
                  { value: '一级', label: '一级' },
                  { value: '二级', label: '二级' },
                  { value: '三级', label: '三级' },
                  { value: '四级', label: '四级' },
                ]"
                placeholder="未定级可留空"
              />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="是否已测评">
              <a-switch v-model:checked="form.classified_protection_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="测评机构">
              <a-input v-model:value="form.classified_protection_assessor" :disabled="!form.classified_protection_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="测评日期">
              <a-date-picker v-model:value="form.classified_protection_assessment_date" value-format="YYYY-MM-DD" style="width: 100%" :disabled="!form.classified_protection_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="测评分数">
              <a-input-number v-model:value="form.classified_protection_score" :min="0" :max="100" style="width: 100%" :disabled="!form.classified_protection_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="是否已备案">
              <a-switch v-model:checked="form.classified_protection_filed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="备案日期">
              <a-date-picker v-model:value="form.classified_protection_filing_date" value-format="YYYY-MM-DD" style="width: 100%" :disabled="!form.classified_protection_filed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="备案编号">
              <a-input v-model:value="form.classified_protection_filing_number" :disabled="!form.classified_protection_filed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="备案机关">
              <a-input v-model:value="form.classified_protection_filing_authority" :disabled="!form.classified_protection_filed" />
            </a-form-item></a-col>
          </a-row>
          <a-divider class="my-2" plain>密码测评</a-divider>
          <a-row :gutter="16">
            <a-col :span="8"><a-form-item label="是否密码测评">
              <a-switch v-model:checked="form.cryptography_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="密评级别">
              <a-input v-model:value="form.cryptography_assessment_level" :disabled="!form.cryptography_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="密评日期">
              <a-date-picker v-model:value="form.cryptography_assessment_date" value-format="YYYY-MM-DD" style="width: 100%" :disabled="!form.cryptography_assessed" />
            </a-form-item></a-col>
            <a-col :span="8"><a-form-item label="密评编号">
              <a-input v-model:value="form.cryptography_assessment_number" :disabled="!form.cryptography_assessed" />
            </a-form-item></a-col>
          </a-row>
          <div v-if="form.last_scanned" class="mb-2 text-xs text-gray-400">
            最后扫描：{{ form.last_scanned }} · 开放端口：{{ scanPortCount }} 个
          </div>
          <!-- IP 清单（0089/0090）：主表「服务器IP（主用）」之外的多平面地址
               （NAT 公网/政务网等）挂子表，类型走字典（后台可加新平面），
               保存时整体替换。 -->
          <a-form-item
            label="IP 清单（服务器IP之外的多平面：NAT公网 / NAT政务网等，类型可后台字典扩展）"
          >
            <div
              v-for="(row, index) in editIps"
              :key="index"
              class="mb-2 flex items-center gap-2"
            >
              <a-select
                v-model:value="row.ip_type"
                :options="ipTypeOptions"
                style="width: 150px"
              />
              <a-input
                v-model:value="row.ip"
                placeholder="IP 地址"
                style="width: 180px"
              />
              <a-input
                v-model:value="row.remark"
                placeholder="备注（运营商/用途），可留空"
                style="flex: 1"
              />
              <a-button danger size="small" @click="editIps.splice(index, 1)">
                删除
              </a-button>
            </div>
            <a-button size="small" type="dashed" @click="addIpRow()">
              + 添加 IP
            </a-button>
          </a-form-item>
        </a-form>
      </a-modal>
  </Page>
</template>
