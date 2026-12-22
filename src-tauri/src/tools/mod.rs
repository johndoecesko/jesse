pub mod fs;
pub mod mcp;
pub mod terminal;

use serde_json::{json, Value};
use crate::providers::ToolDefinition;
use mcp::McpManager;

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
                format!("MCP-инструмент '{}' сервера '{}'", tool.name, tool.server_name)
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

pub fn preview_tool_action(
    tool_name: &str,
    args: &Value,
    workspace: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    match tool_name {
        "write_file" => {
            if let (Some(ws), Some(path), Some(content)) = (
                workspace,
                args.get("path").and_then(|v| v.as_str()),
                args.get("content").and_then(|v| v.as_str()),
            ) {
                if let Ok((old_c, new_c)) = fs::preview_write_file(ws, path, content) {
                    return (Some(old_c), Some(new_c), None);
                }
            }
            (None, None, None)
        }
        "edit_file" => {
            if let (Some(ws), Some(path), Some(old_t), Some(new_t)) = (
                workspace,
                args.get("path").and_then(|v| v.as_str()),
                args.get("old_text").and_then(|v| v.as_str()),
                args.get("new_text").and_then(|v| v.as_str()),
            ) {
                if let Ok((old_c, new_c)) = fs::preview_edit_file(ws, path, old_t, new_t) {
                    return (Some(old_c), Some(new_c), None);
                }
            }
            (None, None, None)
        }
        "run_terminal" => {
            let cmd = args
                .get("command")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            (None, None, cmd)
        }
        _ => (None, None, None),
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
        "write_file" => {
            let ws = workspace.ok_or_else(|| "Рабочая папка не выбрана".to_string())?;
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр path".to_string())?;
            let content = args
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр content".to_string())?;
            fs::apply_write_file(ws, path, content)
        }
        "edit_file" => {
            let ws = workspace.ok_or_else(|| "Рабочая папка не выбрана".to_string())?;
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр path".to_string())?;
            let old_text = args
                .get("old_text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр old_text".to_string())?;
            let new_text = args
                .get("new_text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Не указан параметр new_text".to_string())?;
            fs::apply_edit_file(ws, path, old_text, new_text)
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
