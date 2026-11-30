import { infraCreate, infraDelete, infraList, infraUpdate } from './compat';

/** 资产网段（0094）：云资产/物理资产各自独立的网段池，扫描新发现按
 * 最长前缀匹配判定归属，未匹配部门的新建行落「未分配」。 */
export namespace ScanAssetSegmentApi {
  export interface AssetSegment {
    id?: number;
    asset_type: 'cloud' | 'physical';
    name?: string;
    cidr: string;
    deptId?: number;
    gateway?: string;
    remark?: string;
  }
}

export function getAssetSegmentList() {
  return infraList<ScanAssetSegmentApi.AssetSegment>('asset-segment');
}
export function createAssetSegment(data: ScanAssetSegmentApi.AssetSegment) {
  return infraCreate('asset-segment', data);
}
export function updateAssetSegment(
  id: number,
  data: ScanAssetSegmentApi.AssetSegment,
) {
  return infraUpdate('asset-segment', id, data);
}
export function deleteAssetSegment(id: number) {
  return infraDelete('asset-segment', id);
}
