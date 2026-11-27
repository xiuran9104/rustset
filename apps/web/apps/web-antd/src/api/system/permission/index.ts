import { requestClient } from '#/api/request';

export namespace SystemPermissionApi {
  /** 分配用户角色请求 */
  export interface AssignUserRoleReqVO {
    userId: number;
    roleIds: number[];
  }

  /** 按部门批量分配角色请求（合并语义：只增不减） */
  export interface AssignDeptRoleReqVO {
    deptId: number;
    /** 是否覆盖整个子树（含下级部门用户） */
    includeChildren: boolean;
    roleIds: number[];
  }

  /** 分配角色菜单请求 */
  export interface AssignRoleMenuReqVO {
    roleId: number;
    menuIds: number[];
  }

  /** 分配角色数据权限请求 */
  export interface AssignRoleDataScopeReqVO {
    roleId: number;
    dataScope: number;
    dataScopeDeptIds: number[];
  }
}

/** 查询角色拥有的菜单权限 */
export async function getRoleMenuList(roleId: number) {
  return requestClient.get(
    `/system/permission/list-role-menus?roleId=${roleId}`,
  );
}

/** 赋予角色菜单权限 */
export async function assignRoleMenu(
  data: SystemPermissionApi.AssignRoleMenuReqVO,
) {
  return requestClient.post('/system/permission/assign-role-menu', data);
}

/** 赋予角色数据权限 */
export async function assignRoleDataScope(
  data: SystemPermissionApi.AssignRoleDataScopeReqVO,
) {
  return requestClient.post('/system/permission/assign-role-data-scope', data);
}

/** 查询用户拥有的角色数组 */
export async function getUserRoleList(userId: number) {
  return requestClient.get(
    `/system/permission/list-user-roles?userId=${userId}`,
  );
}

/** 赋予用户角色 */
export async function assignUserRole(
  data: SystemPermissionApi.AssignUserRoleReqVO,
) {
  return requestClient.post('/system/permission/assign-user-role', data);
}

/** 按部门批量赋予角色（合并语义，返回受影响用户数） */
export async function assignDeptRole(
  data: SystemPermissionApi.AssignDeptRoleReqVO,
) {
  return requestClient.post<number>(
    '/system/permission/assign-dept-role',
    data,
  );
}
