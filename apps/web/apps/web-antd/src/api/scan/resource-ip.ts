import { requestClient } from '#/api/request';
import { fromInfraResponse } from './compat';

/** 资源 IP 子表（0089）：一台资产多行地址，类型走字典 infra_resource_ip_type。 */
export namespace ScanResourceIpApi {
  export type ResourceType = 'cloud' | 'physical';
  export interface ResourceIp {
    id?: number;
    resource_id?: number;
    resource_type?: ResourceType;
    ip: string;
    ip_type: string;
    remark?: string;
  }
  /** 保存载荷（camelCase，后端直读）。 */
  export interface IpPayload {
    ip: string;
    ipType: string;
    remark?: string;
  }
}

const path = (resourceType: ScanResourceIpApi.ResourceType, action: string) =>
  `/infra/${resourceType}-resource/ip/${action}`;

/** resourceId 缺省时返回该资源类型全量行（台账页关键字联搜用）。 */
export async function getResourceIpList(
  resourceType: ScanResourceIpApi.ResourceType,
  resourceId?: number,
) {
  const rows = await requestClient.get<unknown[]>(path(resourceType, 'list'), {
    params: resourceId ? { resourceId } : {},
  });
  return fromInfraResponse(rows) as ScanResourceIpApi.ResourceIp[];
}

/** 整体替换该资产的 IP 行（软删旧行 + 插入新行，后端事务内完成）。 */
export function replaceResourceIps(
  resourceType: ScanResourceIpApi.ResourceType,
  resourceId: number,
  ips: ScanResourceIpApi.IpPayload[],
) {
  return requestClient.put(path(resourceType, 'replace'), {
    ips,
    resourceId,
  });
}
