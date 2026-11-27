import type { PageParam, PageResult } from '@vben/request';

import { requestClient } from '#/api/request';

export namespace SystemRoleApi {
  /** 角色信息 */
  export interface Role {
    id?: number;
    name: string;
    code: string;
    sort: number;
    status: number;
    type: number;
    dataScope: number;
    dataScopeDeptIds: number[];
    /** 挂载部门（0/未填 = 全局角色，不挂载部门树） */
    deptId?: number;
    deptName?: string;
    createTime?: Date;
  }
}

/** 查询角色列表 */
export function getRolePage(params: PageParam) {
  return requestClient.get<PageResult<SystemRoleApi.Role>>(
    '/system/role/page',
    { params },
  );
}

/** 查询角色（精简)列表 */
export function getSimpleRoleList(params?: {
  /** 只返回可分配给该部门的角色（挂载规则过滤；0 = 无部门） */
  assignableDeptId?: number;
  /** 并集该用户已持有的角色（编辑视图不出现幽灵 id） */
  includeUserHeld?: number;
}) {
  return requestClient.get<SystemRoleApi.Role[]>('/system/role/simple-list', {
    params,
  });
}

/** 查询角色详情 */
export function getRole(id: number) {
  return requestClient.get<SystemRoleApi.Role>(`/system/role/get?id=${id}`);
}

/** 新增角色 */
export function createRole(data: SystemRoleApi.Role) {
  return requestClient.post('/system/role/create', data);
}

/** 修改角色 */
export function updateRole(data: SystemRoleApi.Role) {
  return requestClient.put('/system/role/update', data);
}

/** 删除角色 */
export function deleteRole(id: number) {
  return requestClient.delete(`/system/role/delete?id=${id}`);
}

/** 批量删除角色 */
export function deleteRoleList(ids: number[]) {
  return requestClient.delete(`/system/role/delete-list?ids=${ids.join(',')}`);
}

/** 导出角色 */
export function exportRole(params: any) {
  return requestClient.download('/system/role/export-excel', {
    params,
  });
}

/** 下载角色导入模板 */
export function importRoleTemplate() {
  return requestClient.download('/system/role/get-import-template');
}

/** 导入角色（按「角色标识」定位） */
export function importRole(file: File, updateSupport: boolean) {
  return requestClient.upload('/system/role/import', {
    file,
    updateSupport,
  });
}
