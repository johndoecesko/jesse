pub mod anthropic;
pub mod chatgpt;
pub mod openai_compat;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

use crate::chatgpt::Account;
use crate::db::ModelProfile;
use crate::images::Image;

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
    #[serde(default)]
    pub images: Vec<Image>,
}

#[derive(Debug, Clone)]
pub enum StreamChunk {
    TextDelta(String),
    ToolCall(ToolCallRequest),
    Usage(Option<u64>, Option<u64>),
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
    ) -> Result<(), String>;

    async fn list_models(&self) -> Result<Vec<String>, String>;
}

pub fn create_provider(
    profile: &ModelProfile,
    account: &Arc<Account>,
) -> Result<Box<dyn LlmProvider>, String> {
    match profile.protocol.as_str() {
        "openai_compat" => Ok(Box::new(openai_compat::OpenAiCompatProvider::new(
            profile.base_url.clone(),
            profile.api_key.clone(),
            profile.model.clone(),
            profile.options.clone(),
        ))),
        "anthropic" => Ok(Box::new(anthropic::AnthropicProvider::new(
            profile.base_url.clone(),
            profile.api_key.clone(),
            profile.model.clone(),
            profile.options.clone(),
        ))),
        crate::chatgpt::PROTOCOL => Ok(Box::new(chatgpt::ChatGptProvider::new(
            Arc::clone(account),
            profile.model.clone(),
            profile.options.timeout,
        ))),
        other => Err(format!("Неизвестный протокол провайдера: {other}")),
    }
}

#[derive(Default)]
struct SseLines(Vec<u8>);

impl SseLines {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, String> {
        self.0.extend_from_slice(bytes);
        let mut lines = Vec::new();
        let mut start = 0;
        for (i, &byte) in self.0.iter().enumerate() {
            if byte == b'\n' {
                let line = std::str::from_utf8(&self.0[start..i])
                    .map_err(|e| format!("Некорректный UTF-8 в SSE: {e}"))?;
                lines.push(line.trim().to_owned());
                start = i + 1;
            }
        }
        self.0.drain(..start);
        Ok(lines)
    }
}

#[test]
fn sse_preserves_utf8_at_every_split() {
    let data = "data: Привет 🦀\r\ndata: [DONE]\n".as_bytes();
    for split in 0..=data.len() {
        let mut buffer = SseLines::default();
        let mut lines = buffer.push(&data[..split]).unwrap();
        lines.extend(buffer.push(&data[split..]).unwrap());
        assert_eq!(lines, ["data: Привет 🦀", "data: [DONE]"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn message(text: &str) -> ChatMessage {
        ChatMessage {
            role: "user".into(),
            content: text.into(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
            images: vec![Image {
                media_type: "image/png".into(),
                data: "QUJD".into(),
                width: 1,
                height: 1,
            }],
        }
    }

    async fn exercise(protocol: &str, events: &str) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let body = events.to_owned();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            let mut buf = [0; 2048];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                assert_ne!(n, 0);
                data.extend_from_slice(&buf[..n]);
                if let Some(pos) = data.windows(4).position(|v| v == b"\r\n\r\n") {
                    if let Ok(request) = serde_json::from_slice::<Value>(&data[pos + 4..]) {
                        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).as_bytes()).await.unwrap();
                        return request;
                    }
                }
            }
        });
        let profile = ModelProfile {
            id: "id".into(),
            name: "mock".into(),
            protocol: protocol.into(),
            base_url,
            api_key: String::new(),
            key_error: false,
            model: "test".into(),
            is_active: true,
            created_at: String::new(),
            options: crate::context::Options {
                max_output: 512,
                request_usage: true,
                temperature: Some(0.3),
                timeout: 5,
                ..Default::default()
            },
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::Database::open(&dir.path().join("jesse.db")).unwrap();
        let account = Arc::new(Account::new(Arc::new(db), Default::default()));
        create_provider(&profile, &account)
            .unwrap()
            .stream_chat(vec![message("что это?"), message(" ")], vec![], None, tx)
            .await
            .unwrap();
        let request = server.await.unwrap();
        assert_eq!(request["max_tokens"], 512);
        assert_eq!(request["temperature"], 0.3);
        assert_eq!(
            request.get("stream_options").is_some(),
            protocol == "openai_compat"
        );
        let (with_text, image_only) = (
            &request["messages"][0]["content"],
            &request["messages"][1]["content"],
        );
        assert_eq!(image_only.as_array().unwrap().len(), 1);
        if protocol == "anthropic" {
            assert_eq!(with_text[0]["source"]["media_type"], "image/png");
            assert_eq!(with_text[0]["source"]["data"], "QUJD");
            assert_eq!(with_text[1]["text"], "что это?");
        } else {
            assert_eq!(with_text[0]["text"], "что это?");
            assert_eq!(
                with_text[1]["image_url"]["url"],
                "data:image/png;base64,QUJD"
            );
        }
        let (mut input, mut output) = (None, None);
        let mut text = String::new();
        while let Some(chunk) = rx.recv().await {
            match chunk {
                StreamChunk::Usage(i, o) => {
                    input = i.or(input);
                    output = o.or(output);
                }
                StreamChunk::TextDelta(t) => text.push_str(&t),
                _ => {}
            }
        }
        assert_eq!((input, output), (Some(200), Some(17)));
        assert_eq!(text, "Привет");
    }

    #[tokio::test]
    async fn openai_stream_usage() {
        exercise(
            "openai_compat",
            r#"data: {"choices":[{"delta":{"content":"Привет"}}]}

data: {"choices":[],"usage":{"prompt_tokens":200,"completion_tokens":17}}

data: [DONE]

"#,
        )
        .await;
    }

    #[tokio::test]
    async fn anthropic_cumulative_usage() {
        exercise("anthropic",r#"data: {"type":"message_start","message":{"usage":{"input_tokens":180,"cache_read_input_tokens":20,"output_tokens":1}}}

data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"Привет"}}

data: {"type":"message_delta","usage":{"output_tokens":17}}

"#).await;
    }
}
