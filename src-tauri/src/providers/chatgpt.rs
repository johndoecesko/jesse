//! Запросы по подписке ChatGPT через Responses API.

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

use super::{ChatMessage, LlmProvider, StreamChunk, ToolCallRequest, ToolDefinition};
use crate::chatgpt::Account;

pub struct ChatGptProvider {
    client: Client,
    account: Arc<Account>,
    model: String,
    timeout: Duration,
}

impl ChatGptProvider {
    pub fn new(account: Arc<Account>, model: String, timeout: u64) -> Self {
        Self {
            client: Client::new(),
            account,
            model,
            timeout: Duration::from_secs(timeout),
        }
    }

    /// Отправляет запрос. Если токен отклонён, один раз обновляет его и повторяет.
    async fn send(&self, request: RequestBuilder) -> Result<Response, String> {
        let mut rejected = None;
        loop {
            let token = self.account.access_token(rejected.as_deref()).await?;
            let response = request
                .try_clone()
                .ok_or("Запрос нельзя повторить")?
                .bearer_auth(&token)
                .timeout(self.timeout)
                .send()
                .await
                .map_err(|e| format!("Ошибка HTTP-запроса к OpenAI: {e}"))?;
            if response.status() == StatusCode::UNAUTHORIZED && rejected.is_none() {
                rejected = Some(token);
                continue;
            }
            if response.status().is_success() {
                return Ok(response);
            }
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            let body: Value = serde_json::from_str(&text).unwrap_or_default();
            return Err(describe(&body["error"], &format!("{status}: {text}")));
        }
    }
}

fn describe(error: &Value, fallback: &str) -> String {
    let message = error["message"].as_str().unwrap_or(fallback);
    match error["code"].as_str().unwrap_or_default() {
        "subscription_sharing_usage_limit_exceeded" => {
            "Лимит подписки ChatGPT исчерпан. Расход и лимиты видны по ссылке «Управлять расходом» под полем ввода.".into()
        }
        "subscription_sharing_user_not_eligible" => format!(
            "Подписка ChatGPT недоступна для запросов из приложений. Нужен план Plus или Pro. Ответ OpenAI: {message}"
        ),
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => {
            "OpenAI временно не может проверить лимит подписки. Повторите позже.".into()
        }
        "subscription_sharing_unsupported_capability" => format!(
            "Подписка ChatGPT не поддерживает часть запроса ({}). Попробуйте другую модель. Ответ OpenAI: {message}",
            error["param"].as_str().unwrap_or("не указано")
        ),
        code => format!("Ошибка OpenAI {code}: {message}"),
    }
}

fn input_items(messages: Vec<ChatMessage>) -> Vec<Value> {
    let mut items = Vec::new();
    for msg in messages {
        match msg.role.as_str() {
            "user" => {
                let mut content = Vec::new();
                if !msg.content.trim().is_empty() {
                    content.push(json!({ "type": "input_text", "text": msg.content }));
                }
                content.extend(msg.images.into_iter().map(|image| {
                    let url = format!("data:{};base64,{}", image.media_type, image.data);
                    json!({ "type": "input_image", "image_url": url })
                }));
                if !content.is_empty() {
                    items.push(json!({ "role": "user", "content": content }));
                }
            }
            "assistant" => {
                if !msg.content.trim().is_empty() {
                    items.push(json!({
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": msg.content }]
                    }));
                }
                items.extend(msg.tool_calls.into_iter().flatten().map(|call| {
                    json!({
                        "type": "function_call",
                        "call_id": call.id,
                        "name": call.name,
                        "arguments": call.arguments
                    })
                }));
            }
            "tool" => items.push(json!({
                "type": "function_call_output",
                "call_id": msg.tool_call_id.unwrap_or_default(),
                "output": msg.content
            })),
            _ => {}
        }
    }
    items
}

#[async_trait]
impl LlmProvider for ChatGptProvider {
    async fn stream_chat(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        system_prompt: Option<String>,
        tx: mpsc::UnboundedSender<StreamChunk>,
    ) -> Result<(), String> {
        // Лимит ответа и температуру запросы по подписке не принимают.
        let mut body = json!({
            "model": self.model,
            "input": input_items(messages),
            "store": false,
            "stream": true
        });
        if let Some(system) = system_prompt.filter(|s| !s.trim().is_empty()) {
            body["instructions"] = Value::String(system);
        }
        if !tools.is_empty() {
            body["tools"] = tools
                .into_iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                        "strict": false
                    })
                })
                .collect();
        }
        let url = format!("{}/responses", self.account.endpoints.api);
        let response = self.send(self.client.post(url).json(&body)).await?;

        let mut stream = response.bytes_stream();
        let mut buffer = super::SseLines::default();
        let mut calls = Vec::new();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| format!("Ошибка чтения потока: {e}"))?;
            for line in buffer.push(&bytes)? {
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let Ok(event) = serde_json::from_str::<Value>(data.trim()) else {
                    continue;
                };
                match event["type"].as_str().unwrap_or_default() {
                    "response.output_text.delta" | "response.refusal.delta" => {
                        if let Some(text) = event["delta"].as_str() {
                            let _ = tx.send(StreamChunk::TextDelta(text.to_owned()));
                        }
                    }
                    "response.output_item.done" if event["item"]["type"] == "function_call" => {
                        let field = |name: &str| event["item"][name].as_str().unwrap_or_default();
                        calls.push(ToolCallRequest {
                            id: field("call_id").to_owned(),
                            name: field("name").to_owned(),
                            arguments: field("arguments").to_owned(),
                        });
                    }
                    "response.completed" => {
                        let usage = &event["response"]["usage"];
                        let _ = tx.send(StreamChunk::Usage(
                            usage["input_tokens"].as_u64(),
                            usage["output_tokens"].as_u64(),
                        ));
                        // Вызовы выполняем только после полного ответа.
                        for call in calls {
                            let _ = tx.send(StreamChunk::ToolCall(call));
                        }
                        let _ = tx.send(StreamChunk::Done);
                        return Ok(());
                    }
                    "response.failed" => {
                        return Err(describe(&event["response"]["error"], "запрос не выполнен"));
                    }
                    "response.incomplete" => {
                        let reason = event["response"]["incomplete_details"]["reason"]
                            .as_str()
                            .unwrap_or("причина не указана");
                        return Err(format!("OpenAI не закончил ответ: {reason}."));
                    }
                    "error" => {
                        let error = if event["error"].is_object() {
                            &event["error"]
                        } else {
                            &event
                        };
                        return Err(describe(error, "ошибка потока"));
                    }
                    _ => {}
                }
            }
        }
        Err("Соединение с OpenAI прервалось до конца ответа. Повторите запрос.".into())
    }

    async fn list_models(&self) -> Result<Vec<String>, String> {
        let url = format!("{}/models", self.account.endpoints.api);
        let list: Value = self
            .send(self.client.get(url))
            .await?
            .json()
            .await
            .map_err(|e| format!("Неверный формат списка моделей: {e}"))?;
        Ok(list["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|model| model["visibility"] == "list")
            .filter_map(|model| model["slug"].as_str().map(str::to_owned))
            .collect())
    }
}

#[cfg(test)]
mod tests;
