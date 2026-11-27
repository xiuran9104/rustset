<script lang="ts" setup>
import type { AiAgentPresetApi } from '#/api/ai/model/agent-preset';

import { computed, ref } from 'vue';

import { useVbenModal } from '@vben/common-ui';

import { message } from 'ant-design-vue';

import { useVbenForm } from '#/adapter/form';
import {
  createAgentPreset,
  getAgentPreset,
  updateAgentPreset,
} from '#/api/ai/model/agent-preset';
import { $t } from '#/locales';

import { loadPresetReferences, useFormSchema } from '../data';

const emit = defineEmits(['success']);
const formData = ref<AiAgentPresetApi.AgentPreset>();
const getTitle = computed(() => {
  return formData.value?.id
    ? $t('ui.actionTitle.edit', ['Agent 预设'])
    : $t('ui.actionTitle.create', ['Agent 预设']);
});

const [Form, formApi] = useVbenForm({
  commonConfig: {
    componentProps: {
      class: 'w-full',
    },
    formItemClass: 'col-span-2',
    labelWidth: 100,
  },
  layout: 'horizontal',
  schema: useFormSchema(),
  showDefaultActions: false,
});

const [Modal, modalApi] = useVbenModal({
  async onConfirm() {
    const { valid } = await formApi.validate();
    if (!valid) {
      return;
    }
    modalApi.lock();
    const data = (await formApi.getValues()) as AiAgentPresetApi.AgentPreset;
    try {
      await (formData.value?.id ? updateAgentPreset(data) : createAgentPreset(data));
      await modalApi.close();
      emit('success');
      message.success($t('ui.actionMessage.operationSuccess'));
    } finally {
      modalApi.unlock();
    }
  },
  async onOpenChange(isOpen: boolean) {
    if (!isOpen) {
      formData.value = undefined;
      return;
    }
    modalApi.lock();
    try {
      // 工具/知识库下拉数据源（缓存加载，失败置空不阻塞表单）
      const { knowledges, tools } = await loadPresetReferences();
      await formApi.updateSchema([
        {
          fieldName: 'toolIds',
          componentProps: {
            options: tools.map((item) => ({ label: item.name, value: item.id })),
          },
        },
        {
          fieldName: 'knowledgeIds',
          componentProps: {
            options: knowledges.map((item) => ({
              label: item.name,
              value: item.id,
            })),
          },
        },
      ]);
      const data = modalApi.getData<AiAgentPresetApi.AgentPreset>();
      if (!data || !data.id) {
        return;
      }
      formData.value = await getAgentPreset(data.id);
      await formApi.setValues(formData.value);
    } finally {
      modalApi.unlock();
    }
  },
});
</script>

<template>
  <Modal :title="getTitle" class="w-2/5">
    <Form class="mx-4" />
  </Modal>
</template>
