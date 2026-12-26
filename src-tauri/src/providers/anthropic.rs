use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;

use super::{ChatMessage, LlmProvider, StreamChunk, ToolCallRequest, ToolDefinition};

pub struct AnthropicProvider {
    client: Client,
    base_url: String,
    api_key: String,
    model: String,
    options: crate::context::Options,
}

impl AnthropicProvider {
    pub fn new(
        base_url: String,
        api_key: String,
        model: String,
        options: crate::context::Options,
    ) -> Self {
        Self {
            client: Client::new(),
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            model,
            options,
        }
    }

    fn endpoint(&self, suffix: &str) -> String {
        if self.base_url.ends_with("/v1") {
            format!("{}{}", self.base_url, suffix)
        } else {
            format!("{}/v1{}", self.base_url, suffix)
        }
    }
}

#[derive(Default)]
struct PartialAnthropicTool {
    id: String,
    name: String,
    input_json: String,
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    async fn stream_chat(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        system_prompt: Option<String>,
        tx: mpsc::UnboundedSender<StreamChunk>,
    ) -> Result<(), String> {
        let url = self.endpoint("/messages");

        let mut api_messages: Vec<Value> = Vec::new();
        for msg in messages {
            match msg.role.as_str() {
                "assistant" => {
                    let mut blocks: Vec<Value> = Vec::new();
                    if !msg.content.is_empty() {
                        blocks.push(json!({
                            "type": "text",
                            "text": msg.content
                        }));
                    }
                    if let Some(tcs) = msg.tool_calls {
                        for tc in tcs {
                            let input_val: Value =
                                serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
                            blocks.push(json!({
                                "type": "tool_use",
                                "id": tc.id,
                                "name": tc.name,
                                "input": input_val
                            }));
                        }
                    }
                    if !blocks.is_empty() {
                        api_messages.push(json!({
                            "role": "assistant",
                            "content": blocks
                        }));
                    }
                }
                "tool" => {
                    let tool_result_block = json!({
                        "type": "tool_result",
                        "tool_use_id": msg.tool_call_id.unwrap_or_default(),
                        "content": msg.content
                    });
                    // Merge consecutive tool results into a single user message per Anthropic spec
                    let can_merge = api_messages
                        .last()
                        .and_then(|m| m.get("role"))
                        .and_then(|r| r.as_str())
                        == Some("user")
                        && api_messages
                            .last()
                            .and_then(|m| m.get("content"))
                            .map(|c| c.is_array())
                            .unwrap_or(false);

                    if can_merge {
                        if let Some(arr) = api_messages
                            .last_mut()
                            .and_then(|m| m.get_mut("content"))
                            .and_then(|c| c.as_array_mut())
                        {
                            arr.push(tool_result_block);
                        }
                    } else {
                        api_messages.push(json!({
                            "role": "user",
                            "content": [tool_result_block]
                        }));
                    }
                }
                "user" => {
                    let content = if msg.images.is_empty() {
                        json!(msg.content)
                    } else {
                        let mut blocks: Vec<Value> = msg
                            .images
                            .into_iter()
                            .map(|image| {
                                json!({
                                    "type": "image",
                                    "source": {
                                        "type": "base64",
                                        "media_type": image.media_type,
                                        "data": image.data
                                    }
                                })
                            })
                            .collect();
                        if !msg.content.trim().is_empty() {
                            blocks.push(json!({ "type": "text", "text": msg.content }));
                        }
                        Value::Array(blocks)
                    };
                    api_messages.push(json!({
                        "role": "user",
                        "content": content
                    }));
                }
                _ => {}
            }
        }

        let mut body = json!({
            "model": self.model,
            "max_tokens": self.options.max_output,
            "messages": api_messages,
            "stream": true
        });

        if let Some(sys) = system_prompt.filter(|s| !s.trim().is_empty()) {
            body["system"] = Value::String(sys);
        }

        if let Some(t) = self.options.temperature {
            body["temperature"] = json!(t);
        }
        if !tools.is_empty() {
            let formatted_tools: Vec<Value> = tools
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.parameters
                    })
                })
                .collect();
            body["tools"] = Value::Array(formatted_tools);
        }

        let mut req = self
            .client
            .post(&url)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .timeout(std::time::Duration::from_secs(self.options.timeout))
            .json(&body);

        if !self.api_key.trim().is_empty() {
            req = req.header("x-api-key", self.api_key.trim());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Ошибка HTTP-запроса к Anthropic API: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(format!("Ошибка Anthropic API ({status}): {err_text}"));
        }

        let mut stream = resp.bytes_stream();
        let mut buffer = super::SseLines::default();
        let mut tool_blocks: BTreeMap<usize, PartialAnthropicTool> = BTreeMap::new();

        while let Some(chunk_res) = stream.next().await {
            let bytes = chunk_res.map_err(|e| format!("Ошибка чтения потока: {e}"))?;
            for line in buffer.push(&bytes)? {
                if line.is_empty() || !line.starts_with("data:") {
                    continue;
                }
                let data = line.trim_start_matches("data:").trim();
                let Ok(val) = serde_json::from_str::<Value>(data) else {
                    continue;
                };

                let event_type = val.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match event_type {
                    "message_start" | "message_delta" => {
                        let usage = if event_type == "message_start" {
                            &val["message"]["usage"]
                        } else {
                            &val["usage"]
                        };
                        let input = usage["input_tokens"].as_u64().map(|n| {
                            n.saturating_add(usage["cache_read_input_tokens"].as_u64().unwrap_or(0))
                                .saturating_add(
                                    usage["cache_creation_input_tokens"].as_u64().unwrap_or(0),
                                )
                        });
                        let _ = tx.send(StreamChunk::Usage(input, usage["output_tokens"].as_u64()));
                    }
                    "content_block_start" => {
                        let index = val.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        if let Some(block) = val.get("content_block") {
                            if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                                let id = block
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let name = block
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                tool_blocks.insert(
                                    index,
                                    PartialAnthropicTool {
                                        id,
                                        name,
                                        input_json: String::new(),
                                    },
                                );
                            }
                        }
                    }
                    "content_block_delta" => {
                        let index = val.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        if let Some(delta) = val.get("delta") {
                            let delta_type =
                                delta.get("type").and_then(|t| t.as_str()).unwrap_or("");
                            match delta_type {
                                "text_delta" => {
                                    if let Some(t) = delta.get("text").and_then(|v| v.as_str()) {
                                        if !t.is_empty() {
                                            let _ = tx.send(StreamChunk::TextDelta(t.to_string()));
                                        }
                                    }
                                }
                                "input_json_delta" => {
                                    if let Some(part) =
                                        delta.get("partial_json").and_then(|v| v.as_str())
                                    {
                                        if let Some(entry) = tool_blocks.get_mut(&index) {
                                            entry.input_json.push_str(part);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    "error" => {
                        let msg = val
                            .get("error")
                            .and_then(|e| e.get("message"))
                            .and_then(|m| m.as_str())
                            .unwrap_or("Неизвестная ошибка потока Anthropic");
                        return Err(msg.to_string());
                    }
                    _ => {}
                }
            }
        }

        for (_, tc) in tool_blocks {
            if !tc.name.is_empty() {
                let id = if tc.id.is_empty() {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    tc.id
                };
                let args = if tc.input_json.trim().is_empty() {
                    "{}".to_string()
                } else {
                    tc.input_json
                };
                let _ = tx.send(StreamChunk::ToolCall(ToolCallRequest {
                    id,
                    name: tc.name,
                    arguments: args,
                }));
            }
        }

        let _ = tx.send(StreamChunk::Done);
        Ok(())
    }

    async fn list_models(&self) -> Result<Vec<String>, String> {
        let url = self.endpoint("/models");
        let mut req = self
            .client
            .get(&url)
            .header("anthropic-version", "2023-06-01");
        if !self.api_key.trim().is_empty() {
            req = req.header("x-api-key", self.api_key.trim());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Не удалось загрузить модели: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Шлюз не поддерживает список моделей ({status}): {err_text}"
            ));
        }

        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("Неверный формат ответа моделей: {e}"))?;
        let mut ids = Vec::new();
        if let Some(arr) = val.get("data").and_then(|d| d.as_array()) {
            for item in arr {
                if let Some(id) = item.get("id").and_then(|i| i.as_str()) {
                    ids.push(id.to_string());
                }
            }
        }
        ids.sort();
        Ok(ids)
    }
}
