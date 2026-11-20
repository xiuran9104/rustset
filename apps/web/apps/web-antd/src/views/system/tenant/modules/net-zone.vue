<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { SystemTenantApi } from '#/api/system/tenant';

import { computed, ref } from 'vue';

import { useVbenModal } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import { requestClient } from '#/api/request';

interface NetZone {
  id?: number;
  name: string;
  parentId: number;
  zoneType: string;
  cidr?: string;
  sort: number;
  description?: string;
  children?: NetZone[];
}

interface ResolveResult {
  matched?: boolean;
  netZoneName?: string;
  organization?: string;
}

const tenant = ref<SystemTenantApi.Tenant>();
const tree = ref<NetZone[]>([]);
const editorOpen = ref(false);
const editingId = ref<number>();
const resolveIp = ref('');
const resolveResult = ref<ResolveResult>();
const form = ref<NetZone>(defaultForm());

const zoneTypeOptions = [
  { value: 'company', label: '单位' },
  { value: 'subsidiary', label: '下级单位' },
  { value: 'department', label: '部门' },
  { value: 'segment', label: '网段' },
];
const zoneTypeLabel: Record<string, string> = {
  company: '单位',
  department: '部门',
  segment: '网段',
  subsidiary: '下级单位',
};

function defaultForm(): NetZone {
  return {
    cidr: '',
    description: '',
    name: '',
    parentId: 0,
    sort: 0,
    zoneType: 'segment',
  };
}

/**
 * /cmdb/net-zone/tree 为全量接口，返回 { tree: [...] } 且节点已按 children 嵌套；
 * grid 代理查询与「上级节点」下拉共用这份数据。
 */
async function fetchTree(): Promise<NetZone[]> {
  if (!tenant.value?.id) return [];
  try {
    const result = await requestClient.get<null | { tree?: NetZone[] }>(
      '/cmdb/net-zone/tree',
    );
    tree.value = result?.tree ?? [];
  } catch {
    message.error('加载租户网段失败');
    tree.value = [];
  }
  return tree.value;
}

/* ---------- 表格：数据已是父子嵌套结构，直接用 vxe 树形（无需 transform） ---------- */
const [Grid, gridApi] = useVbenVxeGrid({
  gridOptions: {
    columns: [
      {
        field: 'name',
        title: '名称',
        minWidth: 220,
        align: 'left',
        treeNode: true,
      },
      {
        field: 'zoneType',
        title: '类型',
        width: 110,
        slots: { default: 'zoneType' },
      },
      {
        field: 'cidr',
        title: '网段 (CIDR)',
        width: 180,
        slots: { default: 'cidr' },
      },
      {
        field: 'description',
        title: '说明',
        minWidth: 160,
        slots: { default: 'description' },
      },
      {
        field: 'action',
        title: '操作',
        width: 220,
        fixed: 'right',
        slots: { default: 'action' },
      },
    ],
    height: 480,
    keepSource: true,
    pagerConfig: { enabled: false },
    proxyConfig: { ajax: { query: async () => fetchTree() } },
    rowConfig: { keyField: 'id', isHover: true },
    toolbarConfig: { refresh: true },
    treeConfig: {
      childrenField: 'children',
      expandAll: true,
      reserve: true,
      rowField: 'id',
    },
  } as VxeTableGridOptions<NetZone>,
  gridEvents: {},
});

const [Modal, modalApi] = useVbenModal({
  async onOpenChange(open) {
    if (!open) {
      tenant.value = undefined;
      tree.value = [];
      resolveIp.value = '';
      resolveResult.value = undefined;
      return;
    }
    tenant.value = modalApi.getData<SystemTenantApi.Tenant>();
    await refreshTree();
  },
});

/**
 * 刷新树表：query 走 loadData，expandAll 只在首载生效，
 * 之后需显式全展开，保证增删改后树仍完整展开。
 */
async function refreshTree() {
  await gridApi.query();
  gridApi.grid?.setAllTreeExpand(true);
}

function collectParents(
  nodes: NetZone[],
  depth = 0,
): { label: string; value: number }[] {
  return (nodes ?? []).flatMap((node) => [
    { label: `${'　'.repeat(depth)}${node.name}`, value: node.id! },
    ...collectParents(node.children ?? [], depth + 1),
  ]);
}
const parentOptions = computed(() => [
  { label: '（根节点）', value: 0 },
  ...collectParents(tree.value),
]);

function openCreate(parentId = 0) {
  editingId.value = undefined;
  form.value = { ...defaultForm(), parentId };
  editorOpen.value = true;
}

function openEdit(row: NetZone) {
  editingId.value = row.id;
  form.value = { ...row, children: undefined };
  editorOpen.value = true;
}

async function handleSubmit() {
  if (!tenant.value?.id || !form.value.name.trim()) {
    message.warning('请填写名称');
    return;
  }
  const payload = {
    ...form.value,
    id: editingId.value,
  };
  if (editingId.value) {
    await requestClient.put('/cmdb/net-zone/update', payload);
  } else {
    await requestClient.post('/cmdb/net-zone/create', payload);
  }
  message.success(editingId.value ? '网段已更新' : '网段已创建');
  editorOpen.value = false;
  await refreshTree();
}

async function handleDelete(row: NetZone) {
  await requestClient.delete('/cmdb/net-zone/delete', {
    params: { id: row.id },
  });
  message.success('网段已删除');
  await refreshTree();
}

async function resolve() {
  if (!tenant.value?.id || !resolveIp.value.trim()) return;
  resolveResult.value = await requestClient.post('/cmdb/net-zone/resolve', {
    ip: resolveIp.value,
  });
}
</script>

<template>
  <Modal :title="`${tenant?.name ?? ''} · 网段管理`" class="w-[1000px]">
    <a-space :size="12" style="margin-bottom: 12px" wrap>
      <a-input
        v-model:value="resolveIp"
        placeholder="输入 IP 试算归属，例如 10.1.2.3"
        style="width: 280px"
        @press-enter="resolve"
      />
      <a-button @click="resolve">识别归属</a-button>
      <a-tag v-if="resolveResult?.matched" color="green">
        {{ resolveResult.netZoneName }} · {{ resolveResult.organization || '-' }}
      </a-tag>
      <a-tag v-else-if="resolveResult" color="orange">未命中网段</a-tag>
    </a-space>

    <Grid>
      <template #toolbar-tools>
        <TableAction
          :actions="[
            {
              label: '新建网段',
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['cmdb:net-zone:create'],
              onClick: openCreate,
            },
          ]"
        />
      </template>
      <template #zoneType="{ row }">
        <a-tag :color="row.zoneType === 'segment' ? 'blue' : 'geekblue'">
          {{ zoneTypeLabel[row.zoneType] }}
        </a-tag>
      </template>
      <template #cidr="{ row }">
        <code v-if="row.cidr">{{ row.cidr }}</code>
        <span v-else>-</span>
      </template>
      <template #description="{ row }">
        {{ row.description || '-' }}
      </template>
      <template #action="{ row }">
        <TableAction
          :actions="[
            {
              label: '添加子级',
              type: 'link',
              icon: ACTION_ICON.ADD,
              auth: ['cmdb:net-zone:create'],
              onClick: openCreate.bind(null, row.id),
            },
            {
              label: '编辑',
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['cmdb:net-zone:update'],
              onClick: openEdit.bind(null, row),
            },
            {
              label: '删除',
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['cmdb:net-zone:delete'],
              popConfirm: {
                title: '确认删除？（需先删除子级）',
                okText: '删除',
                cancelText: '取消',
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <a-modal
      v-model:open="editorOpen"
      :title="editingId ? '编辑网段' : '新建网段'"
      width="560px"
      @ok="handleSubmit"
    >
      <a-form layout="vertical">
        <a-row :gutter="16">
          <a-col :span="12">
            <a-form-item label="名称" required>
              <a-input v-model:value="form.name" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="类型">
              <a-select v-model:value="form.zoneType" :options="zoneTypeOptions" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="上级节点">
              <a-select v-model:value="form.parentId" :options="parentOptions" />
            </a-form-item>
          </a-col>
          <a-col :span="12">
            <a-form-item label="网段 (CIDR)" extra="例如 10.1.0.0/16；仅 IPv4">
              <a-input v-model:value="form.cidr" />
            </a-form-item>
          </a-col>
          <a-col :span="6">
            <a-form-item label="排序">
              <a-input-number v-model:value="form.sort" :min="0" class="w-full" />
            </a-form-item>
          </a-col>
          <a-col :span="24">
            <a-form-item label="说明">
              <a-textarea v-model:value="form.description" :rows="2" />
            </a-form-item>
          </a-col>
        </a-row>
      </a-form>
    </a-modal>
  </Modal>
</template>
