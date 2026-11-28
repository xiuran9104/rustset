<script lang="ts" setup>
/**
 * 资产台账 Excel 导入弹窗（通用外壳）：模板下载 + 文件上传，提交逻辑由
 * 调用方注入（loadTemplate/submit），导入结果回执由各后端接口返回。
 */
import type { FileType } from 'ant-design-vue/es/upload/interface';

import { ref } from 'vue';

import { useVbenModal } from '@vben/common-ui';
import { downloadFileFromBlobPart } from '@vben/utils';

import { Button, message, Upload } from 'ant-design-vue';

const props = defineProps<{
  /** 导入提交（file → 后端），抛错即失败提示 */
  submit: (file: File) => Promise<unknown>;
  /** 模板下载（blob） */
  loadTemplate: () => Promise<Blob>;
  templateName: string;
  title: string;
}>();

const emit = defineEmits(['success']);

const file = ref<File>();
const submitting = ref(false);

const [Modal, modalApi] = useVbenModal({
  async onConfirm() {
    if (!file.value) {
      message.warning('请先选择 Excel 文件');
      return;
    }
    modalApi.lock();
    submitting.value = true;
    try {
      await props.submit(file.value);
      await modalApi.close();
      emit('success');
      message.success('导入完成（失败行见接口回执）');
    } catch (error: any) {
      message.error(error?.message ?? '导入失败');
    } finally {
      submitting.value = false;
    }
  },
});

function beforeUpload(uploadFile: FileType) {
  file.value = uploadFile;
  return false;
}

async function handleDownload() {
  const data = await props.loadTemplate();
  downloadFileFromBlobPart({ fileName: props.templateName, source: data });
}
</script>

<template>
  <Modal :title="title" class="w-1/3">
    <div class="mx-4 py-2">
      <Upload :before-upload="beforeUpload" :max-count="1" accept=".xlsx">
        <Button type="primary">选择 Excel 文件</Button>
      </Upload>
      <div class="mt-2 text-xs text-gray-400">
        模板列与导出文件对应；失败行会在提交结果中按名称回执，不影响其他行。
      </div>
    </div>
    <template #prepend-footer>
      <div class="flex flex-auto items-center">
        <Button @click="handleDownload">下载导入模板</Button>
      </div>
    </template>
  </Modal>
</template>
