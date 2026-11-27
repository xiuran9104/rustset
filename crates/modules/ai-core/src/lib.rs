//! AI 域核心库：模型工厂、供应商适配、RAG 检索、工具执行与聊天编排。
//!
//! 从 ai-server 拆出的无 HTTP 服务依赖的部分，供 ai-server（HTTP 处理器）、
//! infra-server（流程引擎 AI 节点）与 mcp-server（对外 MCP 工具）复用。

pub mod chat;
pub mod factory;
pub mod http;
pub mod knowledge;
// media_sync 供 ai-server 复用媒体任务轮询（音乐/Midjourney 同步入口）。
pub mod media_sync;
pub mod mcp_client;
pub mod model_config;
pub mod permission;
pub mod provider;
pub mod secrets;
pub mod tools;
pub mod vector;

pub use factory::AiModelFactory;

pub use model_config::{enabled_models, normalize_type, row_model};
pub use permission::require;
