//! 统一密码服务入口（信创方案 §4.4.2）：MCP 鉴权令牌等敏感列的封存与解封。
//!
//! 主密钥就绪时写 v3 认证密文，否则 v2 兼容；已封存/空值原样返回。

pub fn seal_secret(value: &str) -> String {
    match rustset_framework_gm::secrets::SealingSecrets::from_env() {
        Ok(provider) => provider.seal(value),
        Err(error) => {
            tracing::warn!(%error, "sealing provider unavailable; storing mcp token unsealed");
            value.to_owned()
        }
    }
}

pub fn open_secret(sealed: &str) -> String {
    match rustset_framework_gm::secrets::SealingSecrets::from_env() {
        Ok(provider) => provider.open(sealed),
        Err(error) => {
            tracing::warn!(%error, "sealing provider unavailable; cannot open mcp token");
            String::new()
        }
    }
}
