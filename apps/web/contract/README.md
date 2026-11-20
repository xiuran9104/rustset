# Infra API 契约快照

本目录是 CI 漂移门禁的产物，**不是可导入的前端代码**：

- `infra.openapi.json` —— 由 `rustset-infra-server` 的 `export_openapi`
  示例导出的 OpenAPI 3.1 schema；
- `infra.openapi.ts` —— `openapi-typescript` 从 schema 确定性生成的类型。

CI（`.github/workflows/ci.yml` 的 `api-contract` job）重新生成这两个文件并
断言与提交内容零 diff：后端 API 变更必须运行 `script/generate-infra-api-types.sh`
刷新快照并随 PR 提交，评审通过 diff 直接看到 API 契约变化。

历史位置在 `apps/web-antd/src/api/generated/`（零 import 却参与
`check:type`），2026-11 移出 src，脱离类型检查与构建。
