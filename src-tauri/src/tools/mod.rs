pub mod fs;
pub mod mcp;
pub mod terminal;

use crate::providers::ToolDefinition;
use mcp::McpManager;
use serde_json::{json, Value};

pub async fn build_tool_definitions(mcp: &McpManager, has_workspace: bool) -> Vec<ToolDefinition> {
    let mut defs = Vec::new();

    if has_workspace {
        defs.push(ToolDefinition {
            name: "read_file".to_string(),
            description: "Прочитать содержимое файла в рабочей папке.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Относительный путь к файлу в рабочей папке" }
                },
                "required": ["path"]
            }),
        });

        defs.push(ToolDefinition {
            name: "list_dir".to_string(),
            description: "Показать список файлов и папок в рабочей папке.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Относительный путь к папке (по умолчанию корень рабочей папки)" }
                }
            }),
        });

        defs.push(ToolDefinition {
            name: "search_files".to_string(),
            description: "Поиск файлов по имени или содержимому текста в рабочей папке.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Подстрока для поиска" },
                    "path": { "type": "string", "description": "Необязательная подпапка для ограничения поиска" }
                },
                "required": ["query"]
            }),
        });

        defs.push(ToolDefinition {
            name: "write_file".to_string(),
            description: "Создать или полностью перезаписать файл в рабочей папке (требует подтверждения пользователя).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Относительный путь к файлу" },
                    "content": { "type": "string", "description": "Полное содержимое файла" }
                },
                "required": ["path", "content"]
            }),
        });

        defs.push(ToolDefinition {
            name: "edit_file".to_string(),
            description: "Точечно заменить фрагмент текста old_text на new_text в существующем файле (требует подтверждения пользователя).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Относительный путь к файлу" },
                    "old_text": { "type": "string", "description": "Точный фрагмент существующего текста" },
                    "new_text": { "type": "string", "description": "Новый текст для замены" }
                },
                "required": ["path", "old_text", "new_text"]
            }),
        });

        defs.push(ToolDefinition {
            name: "run_terminal".to_string(),
            description: "Выполнить команду в терминале Windows в рабочей папке (требует подтверждения пользователя).".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Команда для выполнения" }
                },
                "required": ["command"]
            }),
        });
    }

    for tool in mcp.list_all_tools().await {
        defs.push(ToolDefinition {
            name: format!("mcp__{}__{}", tool.server_name, tool.name),
            description: if tool.description.is_empty() {
                format!(
                    "MCP-инструмент '{}' сервера '{}'",
                    tool.name, tool.server_name
                )
            } else {
                tool.description
            },
            parameters: tool.input_schema,
        });
    }

    defs
}

pub fn requires_confirmation(tool_name: &str, auto_approve_reads: bool) -> bool {
    match tool_name {
        "read_file" | "list_dir" | "search_files" => !auto_approve_reads,
        "write_file" | "edit_file" | "run_terminal" => true,
        name if name.starts_with("mcp__") => true,
        _ => true,
    }
}

pub fn parse_mcp_tool_name(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__")?;
    Some((server.to_string(), tool.to_string()))
}

pub fn prepare_tool_change(
    name: &str,
    args: &Value,
    workspace: Option<&str>,
) -> Result<fs::Change, String> {
    let arg = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Не указан параметр {key}"))
    };
    let ws = workspace.ok_or("Рабочая папка не выбрана")?;
    let path = arg("path")?;
    match name {
        "write_file" => fs::prepare_change(ws, path, None, arg("content")?),
        "edit_file" => fs::prepare_change(ws, path, Some(arg("old_text")?), arg("new_text")?),
        _ => Err("Неизвестный тип правки".into()),
    }
}

pub async fn execute_tool(
    tool_name: &str,
    args: &Value,
    workspace: Option<&str>,
    shell: &str,
    mcp: &McpManager,
) -> Result<String, String> {
    match tool_name {
        "read_file" => {
            let ws = workspace.ok_or_else(|| "Рабочая папка не выбрана".to_string())?;
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр path".to_string())?;
            fs::read_file(ws, path)
        }
        "list_dir" => {
            let ws = workspace.ok_or_else(|| "Рабочая папка не выбрана".to_string())?;
            let path = args.get("path").and_then(|v| v.as_str());
            fs::list_dir(ws, path)
        }
        "search_files" => {
            let ws = workspace.ok_or_else(|| "Рабочая папка не выбрана".to_string())?;
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр query".to_string())?;
            let path = args.get("path").and_then(|v| v.as_str());
            fs::search_files(ws, query, path)
        }
        "run_terminal" => {
            let ws = workspace.ok_or_else(|| "Рабочая папка не выбрана".to_string())?;
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр command".to_string())?;
            terminal::run_terminal(ws, command, shell).await
        }
        other => {
            if let Some((server, tool)) = parse_mcp_tool_name(other) {
                mcp.call_tool(&server, &tool, args.clone()).await
            } else {
                Err(format!("Неизвестный инструмент: {other}"))
            }
        }
    }
}
