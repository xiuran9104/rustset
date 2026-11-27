import type { PageParam, PageResult } from '@vben/request';

import { requestClient } from '#/api/request';

export namespace SystemTenantApi {
  /** 租户信息 */
  export interface Tenant {
    id?: number;
    name: string;
    packageId: number;
    contactName: string;
    contactMobile: string;
    accountCount: number;
    expireTime: Date;
    websites: string[];
    status: number;
  }
}

/** 租户列表 */
export function getTenantPage(params: PageParam) {
  return requestClient.get<PageResult<SystemTenantApi.Tenant>>(
    '/system/tenant/page',
    { params },
  );
}

/** 获取租户精简信息列表 */
export function getSimpleTenantList() {
  return requestClient.get<SystemTenantApi.Tenant[]>(
    '/system/tenant/simple-list',
  );
}

/** 查询租户详情 */
export function getTenant(id: number) {
  return requestClient.get<SystemTenantApi.Tenant>(
    `/system/tenant/get?id=${id}`,
  );
}

/** 获取租户精简信息列表 */
export function getTenantList() {
  return requestClient.get<SystemTenantApi.Tenant[]>(
    '/system/tenant/simple-list',
  );
}

/** 新增租户 */
export function createTenant(data: SystemTenantApi.Tenant) {
  return requestClient.post('/system/tenant/create', data);
}

/** 修改租户 */
export function updateTenant(data: SystemTenantApi.Tenant) {
  return requestClient.put('/system/tenant/update', data);
}

/** 删除租户 */
export function deleteTenant(id: number) {
  return requestClient.delete(`/system/tenant/delete?id=${id}`);
}

/** 批量删除租户 */
export function deleteTenantList(ids: number[]) {
  return requestClient.delete(
    `/system/tenant/delete-list?ids=${ids.join(',')}`,
  );
}

/** 导出租户 */
export function exportTenant(params: any) {
  return requestClient.download('/system/tenant/export-csv', {
    params,
  });
}

export function tenantImportTemplate() {
  return requestClient.download('/system/tenant/import-template');
}

export function importTenantCsv(file: File) {
  return requestClient.upload('/system/tenant/import-csv', { file });
}

/** 租户管理员账号信息（平台救援通道） */
export function getTenantAdminUser(tenantId: number) {
  return requestClient.get<{
    email: string;
    id: number;
    mobile: string;
    nickname: string;
    status: number;
    username: string;
  }>('/system/tenant/admin-user', { params: { tenantId } });
}

/** 变更租户管理员资料（昵称/联系方式/状态） */
export function updateTenantAdminUser(data: {
  email: string;
  mobile: string;
  nickname: string;
  status: number;
  tenantId: number;
}) {
  return requestClient.put('/system/tenant/update-admin-user', data);
}

/** 重置租户管理员密码（平台救援：唯一管理员锁死时的恢复路径） */
export function resetTenantAdminPassword(tenantId: number, password: string) {
  return requestClient.put('/system/tenant/reset-admin-password', {
    password,
    tenantId,
  });
}
