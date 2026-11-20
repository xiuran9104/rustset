#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
web="$root/apps/web"
# 契约快照目录：仅供 CI 漂移门禁与评审 diff 使用，不进 src（零 import、
# 不参与类型检查与构建）。后端 API 变更后运行本脚本刷新快照并提交。
schema="$web/contract/infra.openapi.json"
types="$web/contract/infra.openapi.ts"

mkdir -p "$(dirname "$schema")"
cargo run --quiet -p rustset-infra-server --example export_openapi > "$schema"
cd "$web"
bunx openapi-typescript@7.13.0 "$schema" --output "$types"
