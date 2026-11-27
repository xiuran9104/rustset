import { requestClient } from '#/api/request';

/** VLAN 配置（0078）：按部门绑定的网段，终端 IP 从中自动分配。 */
export interface VlanConfig {
  id?: number;
  name: string;
  vlanId: number;
  cidr: string;
  gateway: string;
  reservedRanges?: string;
  deptIds?: number[];
  status: number;
  remarks?: string;
  /** 列表聚合列（page 端点直出）：绑定部门名与在用地址数。 */
  deptNames?: string[];
  usedCount?: number;
}

export interface VlanDeptBinding {
  deptId: number;
  deptName: string;
  id: number;
}

/** 地址池使用情况（/infra/vlan/usage）。 */
export interface VlanUsage {
  allocations: Array<{
    applicantName: string;
    department: string;
    flowInstanceId?: null | number;
    id: number;
    ipAddress: string;
    macAddress: string;
    status: string;
    terminalId?: null | number;
  }>;
  cidr: string;
  free: number;
  gateway: string;
  id: number;
  name: string;
  total: number;
  used: number;
  vlanId: number;
}

/** 申报表单数据源：申请人部门链上可用的 VLAN（/infra/terminal-ip/eligible-vlans）。 */
export interface EligibleVlan {
  boundDeptName: string;
  cidr: string;
  gateway: string;
  id: number;
  name: string;
  reservedRanges?: string;
}

/** 部门管理页只读视图：指定部门（含上级链）可用的 VLAN（/infra/vlan/eligible）。 */
export interface DeptEligibleVlan {
  boundDeptName: string;
  cidr: string;
  gateway: string;
  id: number;
  name: string;
  vlanKey: number;
}

export function getVlans() {
  return requestClient.get<{ list: VlanConfig[] }>('/infra/vlan/page', {
    params: { pageNo: 1, pageSize: 200 },
  });
}

export function getEligibleVlans() {
  return requestClient.get<EligibleVlan[]>('/infra/terminal-ip/eligible-vlans');
}

export function getDeptEligibleVlans(deptId: number) {
  return requestClient.get<DeptEligibleVlan[]>('/infra/vlan/eligible', {
    params: { deptId },
  });
}

export function getVlanDeptList(vlanId: number) {
  return requestClient.get<VlanDeptBinding[]>('/infra/vlan/dept-list', {
    params: { vlanId },
  });
}

export function getVlanUsage(id: number) {
  return requestClient.get<VlanUsage>('/infra/vlan/usage', { params: { id } });
}

export function createVlan(data: VlanConfig) {
  return requestClient.post('/infra/vlan/create', data);
}

export function updateVlan(id: number, data: VlanConfig) {
  return requestClient.put('/infra/vlan/update', { ...data, id });
}

export function deleteVlan(id: number) {
  return requestClient.delete('/infra/vlan/delete', { params: { id } });
}

export function releaseIpAllocation(id: number, comment?: string) {
  return requestClient.post('/infra/ip-allocation/release', { comment, id });
}

export function updateIpAllocation(id: number, ipAddress: string, comment?: string) {
  return requestClient.put('/infra/ip-allocation/update', { comment, id, ipAddress });
}
