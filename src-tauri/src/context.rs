use crate::providers::{ChatMessage, ToolDefinition};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub window: u64,
    pub max_output: u64,
    pub temperature: Option<f64>,
    pub input_price: Option<f64>,
    pub output_price: Option<f64>,
    pub timeout: u64,
    pub request_usage: bool,
    pub prompt: String,
    /// Модель принимает изображения.
    pub images: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            window: 32768,
            max_output: 4096,
            temperature: None,
            input_price: None,
            output_price: None,
            timeout: 120,
            request_usage: false,
            prompt: String::new(),
            images: true,
        }
    }
}

impl Options {
    pub fn validate(&self) -> Result<(), String> {
        if !(1024..=10000000).contains(&self.window)
            || self.max_output == 0
            || self.max_output >= self.window
        {
            return Err("Контекст должен быть от 1024 до 10 млн токенов, лимит ответа — больше нуля и меньше окна.".into());
        }
        if !(5..=3600).contains(&self.timeout)
            || self.temperature.is_some_and(|v| !(0.0..=1.0).contains(&v))
        {
            return Err("Укажите таймаут от 5 до 3600 секунд и температуру от 0 до 1.".into());
        }
        match (self.input_price, self.output_price) {
            (None, None) => Ok(()),
            (Some(i), Some(o)) if (0.0..=1e6).contains(&i) && (0.0..=1e6).contains(&o) => Ok(()),
            _ => Err(
                "Заполните оба тарифа неотрицательными числами или оставьте оба поля пустыми."
                    .into(),
            ),
        }
    }

    pub fn cost(&self, input: u64, output: u64) -> Option<f64> {
        Some((input as f64 * self.input_price? + output as f64 * self.output_price?) / 1e6)
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub estimated: bool,
    pub cost: Option<f64>,
    pub last_cost: Option<f64>,
    pub last_input: u64,
    pub window: u64,
    pub omitted: usize,
    pub requests: u64,
}

pub fn estimate(text: &str) -> u64 {
    // Heuristic only. Provider tokenizers and message wrappers differ.
    (text.len() as u64).div_ceil(3)
}

pub struct Plan {
    pub messages: Vec<ChatMessage>,
    pub input: u64,
    pub omitted: usize,
}

pub fn plan(
    mut messages: Vec<ChatMessage>,
    system: &str,
    tools: &[ToolDefinition],
    options: &Options,
    compact_before: usize,
) -> Result<Plan, String> {
    options.validate()?;
    let limit = options.window - options.max_output;
    let mut total =
        16 + estimate(system) + estimate(&serde_json::to_string(tools).map_err(|e| e.to_string())?);
    let mut start = messages.len();
    let mut input = total;
    // Only advance at user boundaries. Never separate tool calls from their results.
    for (index, msg) in messages.iter().enumerate().rev() {
        if index < compact_before {
            break;
        }
        let size = message_size(msg);
        if total + size > limit {
            break;
        }
        total += size;
        if msg.role == "user" {
            start = index;
            input = total;
        }
    }
    if start == messages.len() {
        return Err("Текущий запрос с инструментами не помещается в контекст. Сократите вложения или правила проекта либо увеличьте окно профиля.".into());
    }
    messages.drain(..start);
    Ok(Plan {
        messages,
        input,
        omitted: start,
    })
}

fn message_size(msg: &ChatMessage) -> u64 {
    8 + estimate(&msg.content)
        + msg.tool_calls.as_ref().map_or(0, |calls| {
            estimate(&serde_json::to_string(calls).unwrap_or_default())
        })
        + msg.tool_call_id.as_deref().map_or(0, estimate)
        + msg.images.iter().map(|i| i.tokens()).sum::<u64>()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(role: &str, text: &str) -> ChatMessage {
        ChatMessage {
            role: role.into(),
            content: text.into(),
            tool_calls: None,
            tool_call_id: None,
            tool_name: None,
            images: Vec::new(),
        }
    }

    #[test]
    fn keeps_only_complete_turns() {
        let options = Options {
            window: 1024,
            max_output: 500,
            ..Default::default()
        };
        let history = vec![
            msg("user", &"я".repeat(900)),
            msg("assistant", "call"),
            msg("tool", "result"),
            msg("user", "now"),
        ];
        let result = plan(history, "", &[], &options, 0).unwrap();
        assert_eq!(result.omitted, 3);
        assert_eq!(result.messages.len(), 1);
        assert!(plan(vec![msg("user", &"x".repeat(2000))], "", &[], &options, 0).is_err());
    }

    #[test]
    fn explicit_boundary_and_pricing() {
        let opts = Options {
            input_price: Some(1.0),
            output_price: Some(3.0),
            ..Default::default()
        };
        assert_eq!(opts.cost(1000, 2000), Some(0.007));
        assert_eq!(Options::default().cost(0, 0), None);
        assert_eq!(
            plan(
                vec![msg("user", "old"), msg("user", "new")],
                "",
                &[],
                &opts,
                1
            )
            .unwrap()
            .omitted,
            1
        );
        assert!(Options {
            max_output: opts.window,
            ..opts
        }
        .validate()
        .is_err());
    }
}
