<script lang="ts" setup>
/**
 * 流程步骤动作弹窗（useFlowTicket 的直审/办理 UI）。
 * 标题/占位/必填由调用方按 mode 计算，提交逻辑在 composable 的 submitFlowAction。
 */
import { Modal, Textarea } from 'ant-design-vue';

defineProps<{
  open: boolean;
  placeholder?: string;
  required?: boolean;
  title?: string;
}>();

const emit = defineEmits<{ ok: []; 'update:open': [value: boolean] }>();

const comment = defineModel<string>('comment', { default: '' });
</script>

<template>
  <Modal
    :mask-closable="false"
    :open="open"
    :title="title"
    @cancel="emit('update:open', false)"
    @ok="emit('ok')"
  >
    <slot></slot>
    <Textarea
      v-model:value="comment"
      :rows="3"
      :placeholder="required ? `${placeholder}（必填）` : placeholder"
    />
  </Modal>
</template>
