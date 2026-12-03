/**
 * 资产台账部门树过滤（0081）：与用户管理的左树筛选同交互——点部门按
 * 「本部门 + 全部子孙」过滤行。过滤在客户端做（三张台账页均为全量
 * 拉取 + 前端过滤，见 ResourceLedger / terminal 页查询闭包）。
 *
 * 左树 UI 复用 system/dept 的 DeptTreeSelect（自加载树展示）；本组合式
 * 另拉一次部门平表构建子孙映射（部门量级小，开销可忽略）。
 */
import type { SystemDeptApi } from '#/api/system/dept';

import { computed, ref } from 'vue';

import { getSimpleDeptList } from '#/api/system/dept';

export function useDeptTreeFilter() {
  const selectedDeptId = ref<number | undefined>(undefined);
  /** 「未分配」模式：true 时匹配 dept_id 为空的行（存量补挂入口）。 */
  const unassignedOnly = ref(false);
  const depts = ref<SystemDeptApi.Dept[]>([]);
  let loaded = false;

  /** 拉部门平表（一次）；树面板与子孙映射共用同一数据源语义。 */
  async function ensureDeptList() {
    if (loaded) return;
    loaded = true;
    try {
      depts.value = await getSimpleDeptList();
    } catch {
      depts.value = [];
    }
  }

  // parentId → children 映射（根节点 parentId=0/undefined）。
  const childrenMap = computed(() => {
    const map = new Map<number, number[]>();
    for (const dept of depts.value) {
      const parent = dept.parentId ?? 0;
      const list = map.get(parent) ?? [];
      list.push(dept.id!);
      map.set(parent, list);
    }
    return map;
  });

  /** 选中部门 + 全部子孙的 id 集合；未选中为 null（不过滤）。 */
  const deptIdSet = computed<null | Set<number>>(() => {
    if (unassignedOnly.value) return null; // 由 matchesDept 特判空部门
    const root = selectedDeptId.value;
    if (!root) return null;
    const set = new Set<number>();
    const stack = [root];
    while (stack.length > 0) {
      const id = stack.pop()!;
      if (set.has(id)) continue;
      set.add(id);
      for (const child of childrenMap.value.get(id) ?? []) {
        stack.push(child);
      }
    }
    return set;
  });

  /** 左树选择回调：先确保子孙映射就绪再置选中（避免首次点击漏子孙）。 */
  async function selectDept(dept?: SystemDeptApi.Dept) {
    await ensureDeptList();
    selectedDeptId.value = dept?.id;
    unassignedOnly.value = false;
  }

  /** 切到「未分配」模式：匹配部门为空的行（存量补挂入口）。 */
  function selectUnassigned() {
    unassignedOnly.value = true;
    selectedDeptId.value = undefined;
  }

  /** 行是否命中部门过滤；key 按页面行键名（终端页 deptId，台账页 dept_id）。 */
  function matchesDept(row: any, key: 'deptId' | 'dept_id' = 'deptId'): boolean {
    if (unassignedOnly.value) {
      const id = row?.[key];
      return typeof id !== 'number' || id <= 0;
    }
    const set = deptIdSet.value;
    if (!set) return true;
    const id = row?.[key];
    return typeof id === 'number' && set.has(id);
  }

  /** 按部门 id 拼出「根 / ... / 当前部门」只读展示路径。 */
  function getDeptPath(deptId?: number, fallbackName = ''): string {
    if (!deptId) return fallbackName;
    const byId = new Map<number, SystemDeptApi.Dept>();
    for (const dept of depts.value) {
      if (dept.id !== undefined) byId.set(dept.id, dept);
    }
    const parts: string[] = [];
    const seen = new Set<number>();
    let current = byId.get(deptId);
    while (current && current.id !== undefined && !seen.has(current.id)) {
      seen.add(current.id);
      if (current.name) parts.unshift(current.name);
      const parentId = current.parentId;
      current = parentId ? byId.get(parentId) : undefined;
    }
    return parts.length > 0 ? parts.join(' / ') : fallbackName;
  }

  /** 部门子树 id 集合（本部门 + 全部子孙）；需先 ensureDeptList。 */
  function subtreeIds(deptId?: number): Set<number> {
    const set = new Set<number>();
    if (!deptId) return set;
    const stack = [deptId];
    while (stack.length > 0) {
      const id = stack.pop()!;
      if (set.has(id)) continue;
      set.add(id);
      for (const child of childrenMap.value.get(id) ?? []) {
        stack.push(child);
      }
    }
    return set;
  }

  return {
    selectedDeptId,
    deptIdSet,
    unassignedOnly,
    selectDept,
    selectUnassigned,
    matchesDept,
    ensureDeptList,
    getDeptPath,
    subtreeIds,
  };
}
