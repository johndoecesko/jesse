use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;

use super::{ChatMessage, LlmProvider, StreamChunk, ToolCallRequest, ToolDefinition};

pub struct OpenAiCompatProvider {
    client: Client,
    base_url: String,
    api_key: String,
    model: String,
    options: crate::context::Options,
}

impl OpenAiCompatProvider {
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
}

#[derive(Deserialize)]
struct ModelsResponse {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

#[derive(Default)]
struct PartialToolCall {
    id: String,
    name: String,
    arguments: String,
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    async fn stream_chat(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        system_prompt: Option<String>,
        tx: mpsc::UnboundedSender<StreamChunk>,
    ) -> Result<(), String> {
        let url = format!("{}/chat/completions", self.base_url);

        let mut api_messages: Vec<Value> = Vec::new();
        if let Some(sys) = system_prompt.filter(|s| !s.trim().is_empty()) {
            api_messages.push(json!({
                "role": "system",
                "content": sys
            }));
        }

        for msg in messages {
            match msg.role.as_str() {
                "assistant" => {
                    if let Some(tcs) = msg.tool_calls.filter(|v| !v.is_empty()) {
                        let formatted_tcs: Vec<Value> = tcs
                            .into_iter()
                            .map(|tc| {
                                json!({
                                    "id": tc.id,
                                    "type": "function",
                                    "function": {
                                        "name": tc.name,
                                        "arguments": tc.arguments
                                    }
                                })
                            })
                            .collect();
                        let mut obj = json!({
                            "role": "assistant",
                            "tool_calls": formatted_tcs
                        });
                        if !msg.content.is_empty() {
                            obj["content"] = Value::String(msg.content);
                        } else {
                            obj["content"] = Value::Null;
                        }
                        api_messages.push(obj);
                    } else {
                        api_messages.push(json!({
                            "role": "assistant",
                            "content": msg.content
                        }));
                    }
                }
                "tool" => {
                    api_messages.push(json!({
                        "role": "tool",
                        "tool_call_id": msg.tool_call_id.unwrap_or_default(),
                        "content": msg.content
                    }));
                }
                _ => {
                    let content = if msg.images.is_empty() {
                        json!(msg.content)
                    } else {
                        let mut parts = Vec::new();
                        if !msg.content.trim().is_empty() {
                            parts.push(json!({ "type": "text", "text": msg.content }));
                        }
                        parts.extend(msg.images.into_iter().map(|image| {
                            let url = format!("data:{};base64,{}", image.media_type, image.data);
                            json!({ "type": "image_url", "image_url": { "url": url } })
                        }));
                        Value::Array(parts)
                    };
                    api_messages.push(json!({
                        "role": msg.role,
                        "content": content
                    }));
                }
            }
        }

        let mut body = json!({
            "model": self.model,
            "messages": api_messages,
            "max_tokens": self.options.max_output,
            "stream": true
        });

        if self.options.request_usage {
            body["stream_options"] = json!({"include_usage":true});
        }
        if let Some(t) = self.options.temperature {
            body["temperature"] = json!(t);
        }
        if !tools.is_empty() {
            let formatted_tools: Vec<Value> = tools
                .into_iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters
                        }
                    })
                })
                .collect();
            body["tools"] = Value::Array(formatted_tools);
        }

        let mut req = self
            .client
            .post(&url)
            .timeout(std::time::Duration::from_secs(self.options.timeout))
            .json(&body);
        if !self.api_key.trim().is_empty() {
            req = req.bearer_auth(self.api_key.trim());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Ошибка HTTP-запроса к LLM: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(format!("Ошибка API ({status}): {err_text}"));
        }

        let mut stream = resp.bytes_stream();
        let mut buffer = super::SseLines::default();
        let mut tool_calls_map: BTreeMap<usize, PartialToolCall> = BTreeMap::new();

        while let Some(chunk_res) = stream.next().await {
            let bytes = chunk_res.map_err(|e| format!("Ошибка чтения потока: {e}"))?;
            for line in buffer.push(&bytes)? {
                if line.is_empty() || !line.starts_with("data:") {
                    continue;
                }
                let data = line.trim_start_matches("data:").trim();
                if data == "[DONE]" {
                    continue;
                }

                let Ok(val) = serde_json::from_str::<Value>(data) else {
                    continue;
                };

                if let Some(error) = val
                    .get("error")
                    .and_then(|v| v.get("message"))
                    .and_then(Value::as_str)
                {
                    return Err(error.to_owned());
                }
                if let Some(usage) = val.get("usage") {
                    let _ = tx.send(StreamChunk::Usage(
                        usage["prompt_tokens"].as_u64(),
                        usage["completion_tokens"].as_u64(),
                    ));
                }
                if let Some(choices) = val.get("choices").and_then(|c| c.as_array()) {
                    if let Some(choice) = choices.first() {
                        if let Some(delta) = choice.get("delta") {
                            if let Some(content) = delta.get("content").and_then(|c| c.as_str()) {
                                if !content.is_empty() {
                                    let _ = tx.send(StreamChunk::TextDelta(content.to_string()));
                                }
                            }
                            if let Some(tcs) = delta.get("tool_calls").and_then(|t| t.as_array()) {
                                for tc in tcs {
                                    let index =
                                        tc.get("index").and_then(|i| i.as_u64()).unwrap_or(0)
                                            as usize;
                                    let entry = tool_calls_map.entry(index).or_default();
                                    if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                                        entry.id.push_str(id);
                                    }
                                    if let Some(func) = tc.get("function") {
                                        if let Some(name) =
                                            func.get("name").and_then(|v| v.as_str())
                                        {
                                            entry.name.push_str(name);
                                        }
                                        if let Some(args) =
                                            func.get("arguments").and_then(|v| v.as_str())
                                        {
                                            entry.arguments.push_str(args);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        for (_, tc) in tool_calls_map {
            if !tc.name.is_empty() {
                let id = if tc.id.is_empty() {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    tc.id
                };
                let args = if tc.arguments.trim().is_empty() {
                    "{}".to_string()
                } else {
                    tc.arguments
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
        let url = format!("{}/models", self.base_url);
        let mut req = self.client.get(&url);
        if !self.api_key.trim().is_empty() {
            req = req.bearer_auth(self.api_key.trim());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Не удалось получить список моделей: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(format!("Ошибка загрузки моделей ({status}): {err_text}"));
        }

        let parsed: ModelsResponse = resp
            .json()
            .await
            .map_err(|e| format!("Неверный формат списка моделей: {e}"))?;

        let mut ids: Vec<String> = parsed.data.into_iter().map(|m| m.id).collect();
        ids.sort();
        Ok(ids)
    }
}
