import type { VbenFormSchema } from '#/adapter/form';
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { AiAgentPresetApi } from '#/api/ai/model/agent-preset';

import { CommonStatusEnum, DICT_TYPE } from '@vben/constants';
import { getDictOptions } from '@vben/hooks';

import { getModelSimpleList } from '#/api/ai/model/model';
import { getToolSimpleList } from '#/api/ai/model/tool';
import { getSimpleKnowledgeList } from '#/api/ai/knowledge/knowledge';

type ReferenceItem = { id: number; name: string };

/** 模型 / 工具 / 知识库下拉数据源（Promise 缓存，表单与列表共用一次加载） */
let referencesPromise: Promise<{
  knowledges: ReferenceItem[];
  models: ReferenceItem[];
  tools: ReferenceItem[];
}> | null = null;
export function loadPresetReferences() {
  referencesPromise ??= Promise.all([
    getModelSimpleList().catch(() => [] as ReferenceItem[]),
    getToolSimpleList().catch(() => [] as ReferenceItem[]),
    getSimpleKnowledgeList().catch(() => [] as ReferenceItem[]),
  ]).then(([models, tools, knowledges]) => ({
    knowledges,
    models,
    tools,
  }));
  return referencesPromise;
}

/** 列表列名称映射（模块加载即拉取；失败置空，不阻塞页面渲染） */
const presetReferences: Record<
  'knowledges' | 'models' | 'tools',
  ReferenceItem[]
> = { knowledges: [], models: [], tools: [] };
loadPresetReferences().then((refs) => {
  Object.assign(presetReferences, refs);
});

function nameOf(list: ReferenceItem[], id: number) {
  return list.find((item) => item.id === id)?.name || '-';
}

/** 新增/修改的表单 */
export function useFormSchema(): VbenFormSchema[] {
  return [
    {
      component: 'Input',
      fieldName: 'id',
      dependencies: {
        triggerFields: [''],
        show: () => false,
      },
    },
    {
      component: 'Input',
      fieldName: 'name',
      label: '预设名称',
      rules: 'required',
      componentProps: {
        placeholder: '请输入预设名称',
      },
    },
    {
      component: 'Textarea',
      fieldName: 'description',
      label: '预设描述',
      componentProps: {
        placeholder: '请输入预设描述',
      },
    },
    {
      component: 'ApiSelect',
      fieldName: 'modelId',
      label: '模型',
      rules: 'selectRequired',
      componentProps: {
        api: getModelSimpleList,
        labelField: 'name',
        valueField: 'id',
        placeholder: '请选择对话模型',
      },
    },
    {
      component: 'Textarea',
      fieldName: 'systemPrompt',
      label: '系统提示词',
      componentProps: {
        placeholder: '请输入系统提示词（Agent 的人设与行为约束）',
        rows: 4,
      },
    },
    {
      component: 'Select',
      fieldName: 'toolIds',
      label: '可用工具',
      componentProps: {
        allowClear: true,
        labelField: 'name',
        mode: 'multiple',
        optionFilterProp: 'label',
        options: [],
        placeholder: '请选择可用工具（可多选）',
        valueField: 'id',
      },
    },
    {
      component: 'Select',
      fieldName: 'knowledgeIds',
      label: '知识库',
      componentProps: {
        allowClear: true,
        labelField: 'name',
        mode: 'multiple',
        optionFilterProp: 'label',
        options: [],
        placeholder: '请选择知识库（可多选）',
        valueField: 'id',
      },
    },
    {
      component: 'InputNumber',
      fieldName: 'temperature',
      label: '温度',
      componentProps: {
        max: 2,
        min: 0,
        placeholder: '0 - 2，缺省 0.7',
        step: 0.1,
      },
    },
    {
      component: 'InputNumber',
      fieldName: 'maxTokens',
      label: '最大 Token',
      componentProps: {
        min: 1,
        placeholder: '缺省 4096',
      },
    },
    {
      fieldName: 'status',
      label: '状态',
      component: 'RadioGroup',
      componentProps: {
        options: getDictOptions(DICT_TYPE.COMMON_STATUS, 'number'),
        buttonStyle: 'solid',
        optionType: 'button',
      },
      defaultValue: CommonStatusEnum.ENABLE,
    },
  ];
}

/** 列表的搜索表单 */
export function useGridFormSchema(): VbenFormSchema[] {
  return [
    {
      fieldName: 'name',
      label: '预设名称',
      component: 'Input',
      componentProps: {
        allowClear: true,
        placeholder: '请输入预设名称',
      },
    },
    {
      fieldName: 'status',
      label: '状态',
      component: 'Select',
      componentProps: {
        allowClear: true,
        options: getDictOptions(DICT_TYPE.COMMON_STATUS, 'number'),
        placeholder: '请选择状态',
      },
    },
  ];
}

/** 列表的字段 */
export function useGridColumns(): VxeTableGridOptions<AiAgentPresetApi.AgentPreset>['columns'] {
  return [
    {
      field: 'id',
      title: '预设编号',
      minWidth: 90,
    },
    {
      field: 'name',
      title: '预设名称',
      minWidth: 130,
    },
    {
      field: 'description',
      title: '预设描述',
      minWidth: 150,
    },
    {
      field: 'modelId',
      title: '模型',
      minWidth: 120,
      formatter: ({ cellValue }) => nameOf(presetReferences.models, cellValue),
    },
    {
      field: 'toolIds',
      title: '可用工具',
      minWidth: 160,
      formatter: ({ cellValue }) =>
        ((cellValue as number[]) || [])
          .map((id) => nameOf(presetReferences.tools, id))
          .join('、') || '-',
    },
    {
      field: 'knowledgeIds',
      title: '知识库',
      minWidth: 160,
      formatter: ({ cellValue }) =>
        ((cellValue as number[]) || [])
          .map((id) => nameOf(presetReferences.knowledges, id))
          .join('、') || '-',
    },
    {
      field: 'status',
      title: '状态',
      cellRender: {
        name: 'CellDict',
        props: { type: DICT_TYPE.COMMON_STATUS },
      },
      minWidth: 80,
    },
    {
      title: '操作',
      width: 130,
      fixed: 'right',
      slots: { default: 'actions' },
    },
  ];
}
