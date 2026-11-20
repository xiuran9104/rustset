/**
 * 流程工单公共逻辑：待办匹配 + 本页直审 + manual 步骤推进。
 *
 * 收编 network-ticket / resource-ticket / office-ip / flow-instance 四页
 * 各自复制的"拉待办 → 行关联 → 审批弹窗 → 提交"状态机：
 * - `absorbTodos`/`loadFlowTodos` 负责待办拉取与过滤（页面 fetchData 并发时用前者）；
 * - `todoFor`/`canApprove` 行关联（工单页按 flowInstanceId，实例页传 row => row.id）；
 * - `flowAction`/`openFlowAction`/`submitFlowAction` 直审弹窗状态机，
 *   approve/reject 为内置动作，其余 manual 动作（如 office-ip 的
 *   assign/deliver）由 `manualActions` 注册——提交时动态解析实例的
 *   active manual 步骤（实例行不携带 stepKey，直接取 row.stepKey 会
 *   打到 /step/undefined/complete）；
 * - `advanceFlowManual` 静默推进（工单页配置/交付后联动流程）；
 * - `resolveFlowDefinitionByName` 按名解析启用中的定义 id（get-by-name 端点）。
 *
 * 本 composable 不注册 onMounted/onActivated——加载时机由页面 fetchData 决定。
 */
import type { AssetOpsFlowApi } from '#/api/asset-ops/flow';

import { reactive, ref } from 'vue';

import { message } from 'ant-design-vue';

import {
  approveFlowStep,
  completeFlowStep,
  getFlowDefinitionIdByName,
  getFlowInstance,
  getFlowTodo,
  rejectFlowStep,
} from '#/api/asset-ops/flow';

export type FlowTodo = AssetOpsFlowApi.FlowTodo;

/** manual 动作配置：提交时走 completeFlowStep（动态解析 active manual 步骤）。 */
export interface FlowManualActionConfig {
  /** 弹窗标题前缀，如「完成配置」 */
  label: string;
  placeholder: string;
  /** 备注是否必填（默认可选） */
  required?: boolean;
  /** complete 的 result 载荷，默认 { note: comment } */
  result?: (comment: string) => Record<string, unknown>;
}

export interface UseFlowTicketOptions<R> {
  /** 待办过滤谓词，默认只留审批步骤 */
  filterTodo?: (todo: FlowTodo) => boolean;
  /** 行 → 流程实例 id；工单页默认 row.flowInstanceId，实例页传 row => row.id */
  getInstanceId?: (row: R) => number | undefined;
  /** 弹窗标题中的行标题；默认 row.ecs_name ?? row.title ?? '' */
  getRowTitle?: (row: R) => string;
  /** 动作成功后的刷新回调 */
  onChanged?: () => unknown | Promise<unknown>;
  /** 扩展 manual 动作注册表（key 即 mode） */
  manualActions?: Record<string, FlowManualActionConfig>;
}

/** 按名解析启用中的流程定义 id；未找到/失败时提示并返回 0（调用方中止）。 */
export async function resolveFlowDefinitionByName(name: string): Promise<number> {
  try {
    return await getFlowDefinitionIdByName(name);
  } catch (error: any) {
    message.error(error?.message ?? `未找到启用中的「${name}」流程定义`);
    return 0;
  }
}

export function useFlowTicket<R = any>(options: UseFlowTicketOptions<R> = {}) {
  const {
    filterTodo = (todo: FlowTodo) => todo.type === 'approval',
    getInstanceId = (row: R) => (row as any)?.flowInstanceId,
    getRowTitle = (row: R) => (row as any)?.ecs_name ?? (row as any)?.title ?? '',
    manualActions = {},
    onChanged,
  } = options;

  const flowTodos = ref<FlowTodo[]>([]);

  /** 消费页面 fetchData Promise.all 里的待办结果（失败已由调用方 catch 成 []）。 */
  function absorbTodos(raw: unknown) {
    flowTodos.value = ((raw ?? []) as FlowTodo[]).filter(filterTodo);
  }

  /** 独立刷新待办（页面局部操作后只想更新待办时用）。 */
  async function loadFlowTodos() {
    try {
      absorbTodos(await getFlowTodo());
    } catch {
      flowTodos.value = [];
    }
  }

  function todoForInstanceId(instanceId?: number): FlowTodo | undefined {
    return instanceId
      ? flowTodos.value.find((t) => t.instanceId === instanceId)
      : undefined;
  }

  function todoFor(row: R): FlowTodo | undefined {
    return todoForInstanceId(getInstanceId(row));
  }

  /** 行存在我的审批待办（工单操作列显隐门槛）。 */
  function canApprove(row: R): boolean {
    return Boolean(todoFor(row));
  }

  /* ---------- 直审弹窗状态机 ---------- */
  const flowAction = reactive({
    comment: '',
    instanceId: 0,
    /** approve / reject / manualActions 的 key */
    mode: 'approve' as string,
    stepKey: '',
    title: '',
    visible: false,
  });

  function actionLabel(mode: string): string {
    if (mode === 'approve') return '通过';
    if (mode === 'reject') return '拒绝';
    return manualActions[mode]?.label ?? mode;
  }

  /** 弹窗输入框占位文案（approve/reject 内置，manual 取注册配置）。 */
  function actionPlaceholder(mode: string): string {
    if (mode === 'approve') return '审批备注（可选）';
    if (mode === 'reject') return '拒绝原因';
    return manualActions[mode]?.placeholder ?? '';
  }

  /**
   * 打开动作弹窗。approve/reject 需要我的待办（stepKey 取自待办或行本身，
   * 例如 flow-instance 直接传 todo 对象、office-ip 传 todoRow 映射行）；
   * manual 动作无需待办，提交时再解析 active 步骤。
   */
  function openFlowAction(row: R, mode: string) {
    const instanceId = getInstanceId(row);
    if (!instanceId) return;
    if (mode === 'approve' || mode === 'reject') {
      const todo = todoForInstanceId(instanceId);
      if (!todo) {
        message.warning('未找到你的审批待办');
        return;
      }
      Object.assign(flowAction, {
        comment: '',
        instanceId,
        mode,
        stepKey: (row as any)?.stepKey ?? todo.stepKey,
        title: getRowTitle(row),
        visible: true,
      });
      return;
    }
    if (!manualActions[mode]) return;
    Object.assign(flowAction, {
      comment: '',
      instanceId,
      mode,
      stepKey: '',
      title: getRowTitle(row),
      visible: true,
    });
  }

  /** 解析实例当前 active 的 manual 步骤（无则 undefined）。 */
  async function activeManualStep(
    instanceId: number,
  ): Promise<AssetOpsFlowApi.FlowStepInstance | undefined> {
    const data = await getFlowInstance(instanceId);
    return (data.steps ?? []).find(
      (s) => s.status === 'active' && s.type === 'manual',
    );
  }

  async function submitFlowAction() {
    const { comment, instanceId, mode, stepKey } = flowAction;
    const trimmed = comment.trim();
    if (mode === 'reject' && !trimmed) {
      message.error('流程审批拒绝必须填写原因');
      return;
    }
    if (manualActions[mode]?.required && !trimmed) {
      message.error('请填写说明');
      return;
    }
    try {
      if (mode === 'approve') {
        await approveFlowStep(instanceId, stepKey, { comment });
      } else if (mode === 'reject') {
        await rejectFlowStep(instanceId, stepKey, { comment });
      } else {
        const config = manualActions[mode]!;
        const step = await activeManualStep(instanceId);
        if (!step) {
          message.error('未找到实例当前待办理的人工步骤');
          return;
        }
        await completeFlowStep(instanceId, step.stepKey, {
          comment,
          result: config.result?.(trimmed) ?? { note: trimmed },
        });
      }
      message.success(
        mode === 'approve' ? '已通过' : mode === 'reject' ? '已拒绝' : '已处理',
      );
      flowAction.visible = false;
      await onChanged?.();
    } catch (error: any) {
      message.error(error?.message ?? '流程操作失败');
    }
  }

  /** 静默推进实例的 active manual 步骤（工单页操作后联动流程；失败不打断工单操作）。 */
  async function advanceFlowManual(
    instanceId?: number,
    note: string = '工单页操作完成',
  ) {
    if (!instanceId) return;
    try {
      const step = await activeManualStep(instanceId);
      if (step) {
        await completeFlowStep(instanceId, step.stepKey, { comment: note });
      }
    } catch {
      /* 静默：runner/流程实例页兜底 */
    }
  }

  return {
    flowTodos,
    absorbTodos,
    loadFlowTodos,
    todoFor,
    todoForInstanceId,
    canApprove,
    flowAction,
    actionLabel,
    actionPlaceholder,
    openFlowAction,
    submitFlowAction,
    advanceFlowManual,
  };
}
