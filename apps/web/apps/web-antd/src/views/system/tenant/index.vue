<script lang="ts" setup>
import type { VxeTableGridOptions } from '#/adapter/vxe-table';
import type { SystemTenantApi } from '#/api/system/tenant';

import { reactive, ref } from 'vue';

import { confirm, DocAlert, Page, useVbenModal } from '@vben/common-ui';
import { downloadFileFromBlobPart, isEmpty } from '@vben/utils';

import { Button, message, Space, Upload } from 'ant-design-vue';

import { ACTION_ICON, TableAction, useVbenVxeGrid } from '#/adapter/vxe-table';
import {
  deleteTenant,
  deleteTenantList,
  exportTenant,
  getTenantAdminUser,
  getTenantPage,
  importTenantCsv,
  resetTenantAdminPassword,
  tenantImportTemplate,
  updateTenantAdminUser,
} from '#/api/system/tenant';
import { $t } from '#/locales';

import { useGridColumns, useGridFormSchema } from './data';
import Form from './modules/form.vue';
import NetZone from './modules/net-zone.vue';

const [FormModal, formModalApi] = useVbenModal({
  connectedComponent: Form,
  destroyOnClose: true,
});

const [NetZoneModal, netZoneModalApi] = useVbenModal({
  connectedComponent: NetZone,
  destroyOnClose: true,
});

/* ---------- 管理员账号（平台救援通道）：查看 / 改资料 / 重置密码 ----------
 * 用户管理按租户隔离，平台超管只能经此入口托管各租户的引导管理员；
 * 引导管理员本身不可删除（随租户删除级联移除）。 */
const adminVisible = ref(false);
const adminSaving = ref(false);
const adminTenantId = ref(0);
const adminTenantName = ref('');
const adminForm = reactive({
  email: '',
  mobile: '',
  nickname: '',
  status: 0,
  username: '',
});
const resetPassword = ref('');

async function openAdmin(row: SystemTenantApi.Tenant) {
  adminTenantId.value = row.id!;
  adminTenantName.value = row.name;
  resetPassword.value = '';
  adminVisible.value = true;
  try {
    const admin = await getTenantAdminUser(row.id!);
    Object.assign(adminForm, admin);
  } catch (error: any) {
    adminVisible.value = false;
    message.error(error?.message ?? '该租户未生成管理员账号');
  }
}

async function saveAdmin() {
  adminSaving.value = true;
  try {
    await updateTenantAdminUser({
      email: adminForm.email,
      mobile: adminForm.mobile,
      nickname: adminForm.nickname,
      status: adminForm.status,
      tenantId: adminTenantId.value,
    });
    message.success('管理员资料已更新');
  } catch (error: any) {
    message.error(error?.message ?? '更新失败');
  } finally {
    adminSaving.value = false;
  }
}

async function handleResetPassword() {
  const password = resetPassword.value.trim();
  if (!password) {
    message.warning('请填写新密码');
    return;
  }
  adminSaving.value = true;
  try {
    await resetTenantAdminPassword(adminTenantId.value, password);
    resetPassword.value = '';
    message.success('密码已重置，原登录令牌已失效');
  } catch (error: any) {
    message.error(error?.message ?? '重置失败');
  } finally {
    adminSaving.value = false;
  }
}

/** 刷新表格 */
function handleRefresh() {
  gridApi.query();
}

/** 导出表格 */
async function handleExport() {
  const data = await exportTenant(await gridApi.formApi.getValues());
  downloadFileFromBlobPart({ fileName: '租户.csv', source: data });
}

async function handleTemplate() {
  const data = await tenantImportTemplate();
  downloadFileFromBlobPart({ fileName: '租户导入模板.csv', source: data });
}

async function handleImport(file: File) {
  const result: any = await importTenantCsv(file);
  message.success(
    `导入完成：成功 ${result.created || 0} 条，失败 ${result.failed || 0} 条`,
  );
  handleRefresh();
  return false;
}

/** 创建租户 */
function handleCreate() {
  formModalApi.setData(null).open();
}

/** 编辑租户 */
function handleEdit(row: SystemTenantApi.Tenant) {
  formModalApi.setData(row).open();
}

function handleNetZones(row: SystemTenantApi.Tenant) {
  netZoneModalApi.setData(row).open();
}

/** 删除租户 */
async function handleDelete(row: SystemTenantApi.Tenant) {
  const hideLoading = message.loading({
    content: $t('ui.actionMessage.deleting', [row.name]),
    duration: 0,
  });
  try {
    await deleteTenant(row.id!);
    message.success($t('ui.actionMessage.deleteSuccess', [row.name]));
    handleRefresh();
  } finally {
    hideLoading();
  }
}

/** 批量删除租户 */
async function handleDeleteBatch() {
  await confirm($t('ui.actionMessage.deleteBatchConfirm'));
  const hideLoading = message.loading({
    content: $t('ui.actionMessage.deletingBatch'),
    duration: 0,
  });
  try {
    await deleteTenantList(checkedIds.value);
    checkedIds.value = [];
    message.success($t('ui.actionMessage.deleteSuccess'));
    handleRefresh();
  } finally {
    hideLoading();
  }
}

const checkedIds = ref<number[]>([]);
function handleRowCheckboxChange({
  records,
}: {
  records: SystemTenantApi.Tenant[];
}) {
  checkedIds.value = records.map((item) => item.id!);
}

const [Grid, gridApi] = useVbenVxeGrid({
  formOptions: {
    schema: useGridFormSchema(),
  },
  gridOptions: {
    columns: useGridColumns(),
    height: 'auto',
    keepSource: true,
    proxyConfig: {
      ajax: {
        query: async ({ page }, formValues) => {
          return await getTenantPage({
            pageNo: page.currentPage,
            pageSize: page.pageSize,
            ...formValues,
          });
        },
      },
    },
    rowConfig: {
      keyField: 'id',
      isHover: true,
    },
    toolbarConfig: {
      refresh: true,
      search: true,
    },
  } as VxeTableGridOptions<SystemTenantApi.Tenant>,
  gridEvents: {
    checkboxAll: handleRowCheckboxChange,
    checkboxChange: handleRowCheckboxChange,
  },
});
</script>
<template>
  <Page auto-content-height>
    <template #doc>
      <DocAlert title="SaaS 多租户" url="https://doc.iocoder.cn/saas-tenant/" />
    </template>

    <FormModal @success="handleRefresh" />
    <NetZoneModal />
    <Grid table-title="租户列表">
      <template #toolbar-tools>
        <Space>
          <TableAction
            :actions="[
            {
              label: $t('ui.actionTitle.create', ['租户']),
              type: 'primary',
              icon: ACTION_ICON.ADD,
              auth: ['system:tenant:create'],
              onClick: handleCreate,
            },
            {
              label: $t('ui.actionTitle.export'),
              type: 'primary',
              icon: ACTION_ICON.DOWNLOAD,
              auth: ['system:tenant:export'],
              onClick: handleExport,
            },
            {
              label: $t('ui.actionTitle.deleteBatch'),
              type: 'primary',
              danger: true,
              icon: ACTION_ICON.DELETE,
              disabled: isEmpty(checkedIds),
              auth: ['system:tenant:delete'],
              onClick: handleDeleteBatch,
            },
            ]"
          />
          <Button v-access:code="['system:tenant:create']" @click="handleTemplate">
            下载 CSV 模板
          </Button>
          <Upload
            :show-upload-list="false"
            accept=".csv,text/csv"
            :before-upload="handleImport"
          >
            <Button v-access:code="['system:tenant:create']">导入 CSV</Button>
          </Upload>
        </Space>
      </template>
      <template #actions="{ row }">
        <TableAction
          :actions="[
            {
              label: '管理员',
              type: 'link',
              icon: ACTION_ICON.VIEW,
              auth: ['system:tenant:query'],
              onClick: openAdmin.bind(null, row),
            },
            {
              label: '网段',
              type: 'link',
              icon: 'lucide:network',
              auth: ['cmdb:net-zone:query'],
              onClick: handleNetZones.bind(null, row),
            },
            {
              label: $t('common.edit'),
              type: 'link',
              icon: ACTION_ICON.EDIT,
              auth: ['system:tenant:update'],
              onClick: handleEdit.bind(null, row),
            },
            {
              label: $t('common.delete'),
              type: 'link',
              danger: true,
              icon: ACTION_ICON.DELETE,
              auth: ['system:tenant:delete'],
              popConfirm: {
                title: $t('ui.actionMessage.deleteConfirm', [row.name]),
                confirm: handleDelete.bind(null, row),
              },
            },
          ]"
        />
      </template>
    </Grid>

    <!-- 管理员账号（平台救援通道）：查看/改资料/重置密码 -->
    <a-modal
      v-model:open="adminVisible"
      :title="`租户管理员：${adminTenantName}`"
      :footer="null"
      width="520px"
    >
      <a-form layout="vertical">
        <a-form-item label="账号">
          <a-input :value="adminForm.username" disabled />
        </a-form-item>
        <a-form-item label="昵称">
          <a-input v-model:value="adminForm.nickname" />
        </a-form-item>
        <a-form-item label="手机号">
          <a-input v-model:value="adminForm.mobile" />
        </a-form-item>
        <a-form-item label="邮箱">
          <a-input v-model:value="adminForm.email" />
        </a-form-item>
        <a-form-item label="状态">
          <a-select v-model:value="adminForm.status">
            <a-select-option :value="0">开启</a-select-option>
            <a-select-option :value="1">停用（停用后该租户将无人可登录，用于冻结）</a-select-option>
          </a-select>
        </a-form-item>
        <div class="flex justify-end">
          <a-button
            :loading="adminSaving"
            type="primary"
            @click="saveAdmin"
            v-access:code="['system:tenant:update']"
          >
            保存资料
          </a-button>
        </div>
        <a-divider class="my-3" orientation="left">重置密码</a-divider>
        <a-form-item
          label="新密码"
          extra="该管理员忘记密码时的平台救援路径；重置后其现有登录立即失效"
        >
          <a-input-password v-model:value="resetPassword" placeholder="新密码" />
        </a-form-item>
        <div class="flex justify-end">
          <a-button
            :loading="adminSaving"
            danger
            type="primary"
            @click="handleResetPassword"
            v-access:code="['system:tenant:update-password']"
          >
            重置密码
          </a-button>
        </div>
      </a-form>
    </a-modal>
  </Page>
</template>
