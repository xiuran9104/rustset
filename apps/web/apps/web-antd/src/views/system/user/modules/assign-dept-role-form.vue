<script lang="ts" setup>
import type { VbenFormSchema } from '#/adapter/form';

import { useVbenModal } from '@vben/common-ui';
import { handleTree } from '@vben/utils';

import { message } from 'ant-design-vue';

import { useVbenForm } from '#/adapter/form';
import { getDeptList } from '#/api/system/dept';
import { assignDeptRole } from '#/api/system/permission';
import { getSimpleRoleList } from '#/api/system/role';

const emit = defineEmits(['success']);

/** 表单：目标部门 + 是否含子树 + 角色（选项随所选部门按挂载规则过滤） */
function useFormSchema(): VbenFormSchema[] {
  return [
    {
      component: 'ApiTreeSelect',
      fieldName: 'deptId',
      label: '目标部门',
      componentProps: {
        api: async () => {
          const data = await getDeptList();
          return handleTree(data);
        },
        labelField: 'name',
        valueField: 'id',
        childrenField: 'children',
        placeholder: '请选择目标部门',
        treeDefaultExpandAll: true,
      },
      rules: 'required',
    },
    {
      component: 'Switch',
      fieldName: 'includeChildren',
      label: '含下级部门',
      componentProps: {
        checkedChildren: '是',
        unCheckedChildren: '否',
      },
      defaultValue: true,
      help: '开启时对整个子树内的用户生效',
    },
    {
      component: 'ApiSelect',
      fieldName: 'roleIds',
      label: '角色',
      dependencies: {
        triggerFields: ['deptId'],
      },
      componentProps: (values: Record<string, any>) => ({
        api: () =>
          getSimpleRoleList({
            assignableDeptId: values.deptId ?? 0,
          }),
        labelField: 'name',
        valueField: 'id',
        mode: 'multiple',
        placeholder: '请先选择部门，再选择角色',
      }),
      rules: 'required',
      help: '合并语义：只把所选角色并入用户现有角色，不移除已有角色；有不满足挂载规则的用户时整体失败并回滚',
    },
  ];
}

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
    // 提交表单
    const values = await formApi.getValues();
    try {
      const affected = await assignDeptRole({
        deptId: values.deptId,
        includeChildren: values.includeChildren ?? true,
        roleIds: values.roleIds,
      });
      // 关闭并提示
      await modalApi.close();
      emit('success');
      message.success(
        `已为 ${affected} 个用户分配角色（已持有的用户不重复计入）`,
      );
    } finally {
      modalApi.unlock();
    }
  },
  async onOpenChange(isOpen: boolean) {
    if (!isOpen) {
      return;
    }
    await formApi.resetForm();
  },
});
</script>

<template>
  <Modal title="按部门分配角色">
    <Form class="mx-4" />
  </Modal>
</template>
