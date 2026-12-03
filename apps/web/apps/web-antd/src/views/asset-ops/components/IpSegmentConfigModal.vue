<script lang="ts" setup>
/**
 * IP 段配置弹窗（终端 / 云资产 / 物理资产三处共用，assetType 区分）。
 *
 * 交互模型（文本框即清单）：打开时按行展示该部门可用的全部段——本部门、
 * 子树切块、以及上级沿用的段；保存按最终内容同步：
 * - 新增行 → 以当前部门归属新建；
 * - 删除行 → 仅删除本部门及下级的段；上级沿用的段受保护，不会被删
 *   （成功提示里单独计数），刷新后仍按行显示；
 * - 名称 / 描述仅作用于新增行；网关只应用到包含它的新增行（不同段的
 *   网关天然不同，与后端逐行校验同口径）。
 * 行匹配按数值区间等值（CIDR 与范围写法视为同一段）。
 */
import { computed, reactive, ref, watch } from 'vue';

import { IconifyIcon } from '@vben/icons';

import { message } from 'ant-design-vue';

import {
  createAssetSegment,
  deleteAssetSegment,
  getAssetSegmentList,
} from '#/api/scan/asset-segment';
import { requestClient } from '#/api/request';
import {
  parseIpRanges,
  usableRange,
  type IpRangeEntry,
} from '../composables/ip-range';
import { useDeptTreeFilter } from '../composables/useDeptTreeFilter';

const props = defineProps<{
  assetType: 'cloud' | 'office' | 'physical';
  dept?: { id?: number; name?: string };
  deptPath?: string;
  open: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void;
  (e: 'saved'): void;
}>();

const isOffice = computed(() => props.assetType === 'office');

const { ensureDeptList, subtreeIds } = useDeptTreeFilter();

const form = reactive({
  cidr: '',
  gateway: '',
  name: '',
  remark: '',
});
/** 打开时的存量段（用于保存时行级 diff）。 */
const existing = ref<any[]>([]);
const submitting = ref(false);

function close() {
  emit('update:open', false);
}

/** IPv4 → u32（与后端 ip_to_u32 同口径），用于网关落段判断。 */
function ipToU32(ip: string): number | null {
  const parts = ip.trim().split('.');
  if (parts.length !== 4) return null;
  let value = 0;
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n > 255) return null;
    value = value * 256 + n;
  }
  return value >>> 0;
}

/** 行的可管理归属集合：本部门 + 全部子孙（上级沿用的段只读保护）。 */
function rowOwners(row: any): number[] {
  if (isOffice.value) return (row.deptIds ?? []) as number[];
  const owner = (row as any).dept_id ?? row.deptId ?? null;
  return typeof owner === 'number' ? [owner] : [];
}

async function reload(resetMeta = true) {
  const deptId = props.dept?.id;
  existing.value = [];
  if (!deptId) return;
  // 先确保部门平表就绪，否则子树只含本部门（非叶子节点清单为空）。
  await ensureDeptList();
  const scope = subtreeIds(deptId);
  if (isOffice.value) {
    const page = await requestClient.get('/infra/vlan/page', {
      params: { pageNo: 1, pageSize: 200 },
    });
    const rows = ((page as any)?.list ?? []) as any[];
    existing.value = rows.filter((row) =>
      (row.deptIds ?? []).some((id: number) => scope.has(id)),
    );
  } else {
    const all = await getAssetSegmentList();
    existing.value = all.filter(
      (row) =>
        row.asset_type === props.assetType &&
        rowOwners(row).some((id: number) => scope.has(id)),
    );
  }
  if (resetMeta) {
    form.name = isOffice.value
      ? `办公网-${props.dept?.name ?? ''}`
      : (props.dept?.name ?? '');
    form.gateway = '';
    form.remark = '';
  }
  form.cidr = existing.value.map((row) => row.cidr).join('\n');
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      reload();
    }
  },
);

async function handleSubmit(closeAfter = true) {
  const deptId = props.dept?.id;
  if (!deptId) return;
  if (!form.name.trim()) {
    message.warning('请填写名称');
    return;
  }
  const lines = parseIpRanges(form.cidr);
  if (lines.length === 0) {
    message.warning('请填写IP地址范围');
    return;
  }
  // 行级 diff：按数值区间等值匹配（CIDR / 范围写法视为同一段）。
  const keptKeys = new Set<string>();
  for (const row of existing.value) {
    const range = parseIpRanges(row.cidr)[0];
    if (range) keptKeys.add(`${range.start}-${range.end}`);
  }
  const seen = new Set<string>();
  const addedLines: IpRangeEntry[] = [];
  for (const line of lines) {
    const key = `${line.start}-${line.end}`;
    if (keptKeys.has(key) || seen.has(key)) continue;
    seen.add(key);
    addedLines.push(line);
  }
  const removed = existing.value.filter((row) => {
    const range = parseIpRanges(row.cidr)[0];
    return !range || !seen.has(`${range.start}-${range.end}`);
  });
  // 上级沿用的段受保护：去掉行也不删，刷新后仍在清单里。
  const ownScope = subtreeIds(deptId);
  const removable = removed.filter((row) =>
    rowOwners(row).some((id: number) => ownScope.has(id)),
  );
  const protectedCount = removed.length - removable.length;
  if (addedLines.length === 0 && removable.length === 0) {
    message.success(
      protectedCount > 0
        ? `无变更；${protectedCount} 条上级段受保护保留`
        : '无变更',
    );
    if (closeAfter) {
      close();
    } else {
      await reload(false);
    }
    return;
  }
  submitting.value = true;
  try {
    // 先删后建：删除的段不阻塞新段的重叠校验。
    for (const row of removable) {
      if (isOffice.value) {
        await requestClient.delete(`/infra/vlan/delete?id=${row.id}`);
      } else {
        await deleteAssetSegment(row.id!);
      }
    }
    // 逐行创建：网关只应用到包含它的行（不同段的网关天然不同）。
    const gateway = form.gateway.trim();
    const gwU32 = gateway === '' ? null : ipToU32(gateway);
    for (const line of addedLines) {
      const [first, last] = usableRange(line);
      const inRange = gwU32 === null || (gwU32 >= first && gwU32 <= last);
      if (isOffice.value) {
        await requestClient.post('/infra/vlan/create', {
          cidr: line.expr,
          deptIds: [deptId],
          gateway: inRange ? gateway : '',
          name: form.name,
          remarks: form.remark,
          reservedRanges: '',
          status: 0,
        });
      } else {
        await createAssetSegment({
          asset_type: props.assetType as 'cloud' | 'physical',
          name: form.name,
          cidr: line.expr,
          gateway: inRange ? gateway : '',
          remark: form.remark,
          deptId,
        });
      }
    }
    message.success(
      `已保存：新增 ${addedLines.length} 条、删除 ${removable.length} 条${
        protectedCount > 0 ? `；上级段 ${protectedCount} 条受保护保留` : ''
      }`,
    );
    if (closeAfter) {
      close();
    } else {
      // 保存不关闭：文本框刷新为保存后的清单，可继续编辑。
      await reload(false);
    }
    emit('saved');
  } catch (error: any) {
    message.error(error?.message ?? '保存失败');
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <a-modal
    :open="open"
    title="IP段配置"
    width="640px"
    @update:open="emit('update:open', $event)"
  >
    <a-form
      :label-col="{ span: 5 }"
      :wrapper-col="{ span: 18 }"
      class="mt-4"
    >
      <a-form-item label="名称" required>
        <a-input v-model:value="form.name" placeholder="请输入名称" />
      </a-form-item>
      <a-form-item label="归属部门" required>
        <a-input :value="deptPath" disabled />
      </a-form-item>
      <a-form-item label="IP地址范围" required>
        <div class="flex items-start gap-2">
          <a-textarea
            v-model:value="form.cidr"
            :rows="6"
            placeholder="10.191.0.0-10.191.255.255;&#10;59.205.191.0-59.205.191.127"
          />
          <a-tooltip
            placement="right"
            title="每行一段，支持单 IP、CIDR（如 10.40.0.0/16）或范围；清单为本部门及下级已绑的段（兄弟部门互不可见；上级段不显示，但保存时仍要求包含于上级段）。保存按最终内容同步：新增缺少的行、删除移除的行。"
          >
            <IconifyIcon
              icon="ant-design:info-circle-outlined"
              class="mt-1 shrink-0 cursor-pointer text-base text-[#1677ff]"
            />
          </a-tooltip>
        </div>
      </a-form-item>
      <a-form-item label="描述">
        <a-textarea
          v-model:value="form.remark"
          :rows="3"
          placeholder="请输入描述"
        />
      </a-form-item>
      <a-form-item label="网关" extra="可留空，仅作用于包含它的新增行">
        <a-input v-model:value="form.gateway" placeholder="192.168.1.1" />
      </a-form-item>
    </a-form>
    <template #footer>
      <a-button :disabled="submitting" @click="handleSubmit(false)">
        保存
      </a-button>
      <a-button @click="close">取消</a-button>
      <a-button type="primary" :loading="submitting" @click="handleSubmit(true)">
        确定
      </a-button>
    </template>
  </a-modal>
</template>
