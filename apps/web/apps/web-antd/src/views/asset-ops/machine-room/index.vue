<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { ScanCloudZoneApi } from '#/api/scan/cloud-platform';
import type { ScanMachineRoomApi } from '#/api/scan/machine-room';
import type { ScanServiceProviderApi } from '#/api/scan/service-provider';

import { computed, onActivated, onMounted, ref } from 'vue';

import { Page } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { getCloudZoneList } from '#/api/scan/cloud-platform';
import {
  createMachineRoom,
  deleteMachineRoom,
  getMachineRoomList,
  updateMachineRoom,
} from '#/api/scan/machine-room';
import { getServiceProviderList } from '#/api/scan/service-provider';

type MachineRoom = ScanMachineRoomApi.MachineRoom;

// 机房后端为全量 list 接口：query 内按关键字过滤 + 切片分页。
const rooms = ref<MachineRoom[]>([]);
async function queryRooms(
  { page }: { page: { currentPage: number; pageSize: number } },
  formValues: Record<string, unknown>,
) {
  const all = await getMachineRoomList();
  const keyword = String(formValues?.keyword ?? '')
    .trim()
    .toLowerCase();
  const filtered = keyword
    ? all.filter((row) =>
        `${row.room_name} ${row.room_code} ${row.address}`
          .toLowerCase()
          .includes(keyword),
      )
    : all;
  rooms.value = filtered; // 层级视图跟随当前关键字过滤结果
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
        componentProps: { allowClear: true, placeholder: '搜索机房' },
        fieldName: 'keyword',
        label: '关键字',
      },
    ],
  },
  gridOptions: {
    columns: [
      { type: 'seq', title: '序号', width: 50 },
      { field: 'room_name', title: '机房名称', width: 160, slots: { default: 'roomName' } },
      { field: 'room_code', title: '编码', width: 100 },
      { field: 'room_type', title: '类型', width: 90 },
      { field: 'facility_type', title: '设施', width: 80 },
      { field: 'zone_id', title: '所属云资产区', width: 170, slots: { default: 'zone' } },
      { field: 'address', title: '地址', minWidth: 160 },
      { field: 'contact_person', title: '联系人', width: 90 },
      { field: 'cabinet_count', title: '机柜', width: 70, slots: { default: 'cabinetCount' } },
      { field: 'status', title: '状态', width: 65, slots: { default: 'status' } },
      {
        field: 'action',
        title: '操作',
        width: 130,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 'auto',
    keepSource: true,
    proxyConfig: { ajax: { query: queryRooms } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true, search: true },
  } as VxeTableGridOptions<MachineRoom>,
  gridEvents: {},
});

/* ---------- 云资产区/服务商参照数据 ---------- */
const zones = ref<ScanCloudZoneApi.CloudZone[]>([]);
const providers = ref<ScanServiceProviderApi.ServiceProvider[]>([]);
async function loadRefs() {
  const [zoneRows, providerRows] = await Promise.all([
    getCloudZoneList(),
    getServiceProviderList(),
  ]);
  zones.value = zoneRows;
  providers.value = providerRows;
}
onMounted(loadRefs);
// keep-alive 标签页切回时刷新参照数据与列表
onActivated(() => {
  loadRefs();
  gridApi.query();
});

function zoneLabel(zoneId?: number) {
  if (!zoneId) return '未划分区域';
  const zone = zones.value.find((item) => item.id === zoneId);
  if (!zone) return '未划分区域';
  const provider = providers.value.find(
    (item) => item.id === zone.provider_id,
  );
  return provider ? `${provider.provider_name} / ${zone.zone_name}` : zone.zone_name;
}

/* ---------- 层级视图：服务商 -> 云资产区 -> 机房；未划分区域的机房挂在独立分组下 ---------- */
interface RoomTreeNode {
  children?: RoomTreeNode[];
  isLeaf?: boolean;
  key: string;
  title: string;
}
const treeVisible = ref(false);
const roomTree = computed<RoomTreeNode[]>(() => {
  const groups = new Map<string, RoomTreeNode>();
  for (const room of rooms.value) {
    const zone = zones.value.find((item) => item.id === room.zone_id);
    let parentNode: RoomTreeNode;
    if (!zone) {
      parentNode =
        groups.get('unassigned') ?? {
          children: [],
          key: 'unassigned',
          title: '未划分区域',
        };
      groups.set('unassigned', parentNode);
    } else {
      const provider = providers.value.find(
        (item) => item.id === zone.provider_id,
      );
      const providerId = zone.provider_id || 0;
      const groupKey = `provider-${providerId}`;
      parentNode =
        groups.get(groupKey) ?? {
          children: [],
          key: groupKey,
          title: provider?.provider_name || '未指定服务商',
        };
      groups.set(groupKey, parentNode);
      const zoneKey = `${groupKey}-zone-${zone.id}`;
      let zoneNode = parentNode.children!.find((item) => item.key === zoneKey);
      if (!zoneNode) {
        zoneNode = { children: [], key: zoneKey, title: zone.zone_name };
        parentNode.children!.push(zoneNode);
      }
      parentNode = zoneNode;
    }
    parentNode.children!.push({
      key: `room-${room.id}`,
      title: `${room.room_name}（${room.room_code}）`,
      isLeaf: true,
    });
  }
  return [...groups.values()];
});

/* ---------- 新建/编辑弹窗（沿用原表单结构） ---------- */
const modalVisible = ref(false);
const editingId = ref<number | undefined>();
function defaultRoomForm(): MachineRoom {
  return {
    address: '',
    contact_person: '',
    contact_phone: '',
    facility_type: '',
    room_code: '',
    room_name: '',
    room_type: '核心机房',
    status: 'active',
    zone_id: undefined,
  };
}
const form = ref<MachineRoom>(defaultRoomForm());

async function openCreate() {
  await loadRefs();
  if (!zones.value.length) {
    message.warning('请先为服务商创建云资产区');
    return;
  }
  editingId.value = undefined;
  form.value = defaultRoomForm();
  form.value.zone_id = zones.value[0]!.id;
  modalVisible.value = true;
}
async function openEdit(room: MachineRoom) {
  await loadRefs();
  editingId.value = room.id;
  form.value = { ...room };
  modalVisible.value = true;
}
async function handleSubmit() {
  try {
    if (editingId.value) {
      await updateMachineRoom(editingId.value, form.value);
      message.success('更新成功');
    } else {
      await createMachineRoom(form.value);
      message.success('创建成功');
    }
    modalVisible.value = false;
    gridApi.query();
  } catch {
    message.error('保存失败');
  }
}
async function handleDelete(id: number) {
  try {
    await deleteMachineRoom(id);
    message.success('删除成功');
    gridApi.query();
  } catch {
    message.error('删除失败');
  }
}

const statusMap: Record<string, { color: string; label: string }> = {
  active: { color: 'green', label: '运营中' },
  inactive: { color: 'red', label: '停用' },
  maintenance: { color: 'orange', label: '维护中' },
};
</script>

<template>
  <Page auto-content-height>
    <Grid table-title="物理机房管理">
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建物理机房',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['infra:machine-room:create'],
              onClick: openCreate,
            },
            {
              label: '层级视图',
              onClick: () => {
                treeVisible = true;
              },
            },
          ]"
        />
      </template>
      <template #roomName="{ row }">
        <Icon
          icon="lucide:warehouse"
          style="color: var(--ant-color-primary); margin-right: 6px"
        />{{ row.room_name }}
      </template>
      <template #zone="{ row }">{{ zoneLabel(row.zone_id) }}</template>
      <template #cabinetCount="{ row }">{{ row.cabinet_count ?? '-' }}</template>
      <template #status="{ row }">
        <a-tag :color="statusMap[row.status]?.color || 'default'">
          {{ statusMap[row.status]?.label || row.status }}
        </a-tag>
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['infra:machine-room:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['infra:machine-room:delete'],
              popConfirm: {
                title: '确认删除该机房?',
                okText: '删除',
                cancelText: '取消',
                confirm: handleDelete.bind(null, row.id!),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal
      v-model:open="modalVisible"
      :title="editingId ? '编辑机房' : '新建机房'"
      width="700px"
      @ok="handleSubmit"
    >
      <a-form layout="vertical">
        <a-row :gutter="16">
          <a-col :span="12"><a-form-item label="机房名称" required><a-input v-model:value="form.room_name" placeholder="例如：北京核心机房" /></a-form-item></a-col>
          <a-col :span="12"><a-form-item label="机房编码" required><a-input v-model:value="form.room_code" placeholder="例如：BJ-CORE" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="设施类型"><a-select v-model:value="form.facility_type"><a-select-option value="IDC">IDC 数据中心</a-select-option><a-select-option value="EDC">EDC 边缘机房</a-select-option><a-select-option value="Cloud">云机房</a-select-option></a-select></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="机房类型"><a-select v-model:value="form.room_type"><a-select-option value="核心机房">核心机房</a-select-option><a-select-option value="汇聚机房">汇聚机房</a-select-option><a-select-option value="接入机房">接入机房</a-select-option></a-select></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="状态"><a-select v-model:value="form.status"><a-select-option value="active">运营中</a-select-option><a-select-option value="inactive">停用</a-select-option><a-select-option value="maintenance">维护中</a-select-option></a-select></a-form-item></a-col>
          <a-col :span="24"><a-form-item label="地址" required><a-input v-model:value="form.address" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="所属云资产区" required><a-select v-model:value="form.zone_id" :options="zones.map(z => ({ value: z.id!, label: zoneLabel(z.id) }))" placeholder="请选择云资产区" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="联系人" required><a-input v-model:value="form.contact_person" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="联系电话" required><a-input v-model:value="form.contact_phone" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="楼层"><a-input v-model:value="form.floor" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="机柜数量"><a-input-number v-model:value="form.cabinet_count" :min="0" style="width:100%" /></a-form-item></a-col>
          <a-col :span="8"><a-form-item label="面积"><a-input v-model:value="form.area_size" placeholder="m²" /></a-form-item></a-col>
          <a-col :span="24"><a-form-item label="备注"><a-textarea v-model:value="form.remarks" :rows="2" /></a-form-item></a-col>
        </a-row>
      </a-form>
    </a-modal>

    <a-drawer
      v-model:open="treeVisible"
      title="机房层级视图（服务商 / 云资产区 / 机房）"
      width="460px"
    >
      <a-empty v-if="!roomTree.length" description="暂无机房" />
      <a-tree v-else :tree-data="roomTree" default-expand-all />
    </a-drawer>
  </Page>
</template>
