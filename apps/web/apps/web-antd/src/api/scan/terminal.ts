import { requestClient } from '#/api/request';

/** 导出终端台账（含部门路径；分配 IP 仅参考，导入不修改） */
export function exportTerminal() {
  return requestClient.download('/infra/terminal/export-excel');
}

/** 下载终端导入模板 */
export function importTerminalTemplate() {
  return requestClient.download('/infra/terminal/import-template');
}

/** 导入终端（按 MAC upsert；留空字段保留原值；部门按路径绑定） */
export function importTerminal(file: File) {
  return requestClient.upload('/infra/terminal/import', { file });
}

/** 批量删除终端 */
export function deleteTerminalList(ids: number[]) {
  return requestClient.delete(
    `/infra/terminal/delete-list?ids=${ids.join(',')}`,
  );
}
