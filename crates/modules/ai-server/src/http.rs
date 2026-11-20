//! 出站 HTTP 共享客户端。
//!
//! 所有对第三方 AI/MCP 服务的请求复用同一连接池客户端，避免每次调用重新
//! TCP/TLS 握手并重建连接池。按语义区分三类：
//! * [`shared`] —— 常规 AI/媒体请求：只设连接超时，不设整体超时（长生成
//!   与流式响应可能持续数分钟，整体超时会误杀）；
//! * [`image`] —— 图片任务：Ark 偶发重置协商好的 HTTP/2 POST 流，锁定
//!   HTTP/1.1 的保守传输；
//! * [`probe`] —— 模型列表探测/工具类短请求：整体超时，失败快速返回。

use std::{sync::OnceLock, time::Duration};

const CONNECT_TIMEOUT_SECONDS: u64 = 15;

fn pooled(builder: reqwest::ClientBuilder) -> reqwest::Client {
    builder
        .pool_idle_timeout(Duration::from_secs(90))
        .build()
        .expect("reqwest client")
}

pub fn shared() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            pooled(reqwest::Client::builder().connect_timeout(Duration::from_secs(
                CONNECT_TIMEOUT_SECONDS,
            )))
        })
        .clone()
}

pub fn image() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            pooled(
                reqwest::Client::builder()
                    .http1_only()
                    .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS)),
            )
        })
        .clone()
}

pub fn probe() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            pooled(
                reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    // 探测类请求不该占住请求线程：整体 15s 强制返回。
                    .timeout(Duration::from_secs(15)),
            )
        })
        .clone()
}
