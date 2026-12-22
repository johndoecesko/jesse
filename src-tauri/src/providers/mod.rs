pub mod anthropic;
pub mod openai_compat;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{atomic::AtomicBool, Arc};
use tokio::sync::mpsc;

use crate::db::ModelProfile;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub tool_calls: Option<Vec<ToolCallRequest>>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
}

#[derive(Debug, Clone)]
pub enum StreamChunk {
    TextDelta(String),
    ToolCall(ToolCallRequest),
    Done,
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn stream_chat(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        system_prompt: Option<String>,
        tx: mpsc::UnboundedSender<StreamChunk>,
        cancel: Arc<AtomicBool>,
    ) -> Result<(), String>;

    async fn list_models(&self) -> Result<Vec<String>, String>;
}

pub fn create_provider(profile: &ModelProfile) -> Result<Box<dyn LlmProvider>, String> {
    match profile.protocol.as_str() {
        "openai_compat" => Ok(Box::new(openai_compat::OpenAiCompatProvider::new(
            profile.base_url.clone(),
            profile.api_key.clone(),
            profile.model.clone(),
        ))),
        "anthropic" => Ok(Box::new(anthropic::AnthropicProvider::new(
            profile.base_url.clone(),
            profile.api_key.clone(),
            profile.model.clone(),
        ))),
        other => Err(format!("Неизвестный протокол провайдера: {other}")),
    }
}
