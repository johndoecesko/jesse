use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, Mutex};
use uuid::Uuid;

use crate::db::Database;
use crate::providers::{create_provider, ChatMessage, StreamChunk, ToolCallRequest};
use crate::tools::mcp::McpManager;
use crate::tools::{
    build_tool_definitions, execute_tool, preview_tool_action, requires_confirmation,
};

const MAX_TOOL_ITERATIONS: usize = 12;

pub struct AppState {
    pub db: Arc<Database>,
    pub mcp: Arc<McpManager>,
    pub pending_approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub active_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatDeltaEvent {
    chat_id: String,
    delta: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolCallEvent {
    chat_id: String,
    tool_call_id: String,
    name: String,
    arguments: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ApprovalRequestEvent {
    chat_id: String,
    approval_id: String,
    tool_name: String,
    arguments: String,
    old_content: Option<String>,
    new_content: Option<String>,
    command: Option<String>,
    cwd: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolResultEvent {
    chat_id: String,
    tool_call_id: String,
    name: String,
    output: String,
    is_error: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatDoneEvent {
    chat_id: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatErrorEvent {
    chat_id: String,
    error: String,
}

pub async fn run_chat_turn(
    app: AppHandle,
    state: Arc<AppState>,
    chat_id: String,
    user_text: String,
    auto_approve_edits: bool,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut guard = state.active_cancel.lock().await;
        if let Some(prev) = guard.take() {
            prev.store(true, Ordering::Relaxed);
        }
        *guard = Some(Arc::clone(&cancel));
    }

    let result =
        run_chat_turn_inner(&app, &state, &chat_id, &user_text, auto_approve_edits, &cancel).await;

    {
        let mut guard = state.active_cancel.lock().await;
        *guard = None;
    }

    match result {
        Ok(()) => {
            let _ = app.emit("chat:done", ChatDoneEvent { chat_id });
        }
        Err(err) => {
            let _ = app.emit("chat:error", ChatErrorEvent { chat_id, error: err });
        }
    }
}

async fn run_chat_turn_inner(
    app: &AppHandle,
    state: &Arc<AppState>,
    chat_id: &str,
    user_text: &str,
    auto_approve_edits: bool,
    cancel: &Arc<AtomicBool>,
) -> Result<(), String> {
    let profile = state
        .db
        .get_active_profile()?
        .ok_or_else(|| "Не выбран активный профиль модели. Откройте Настройки → Профили моделей.".to_string())?;

    let chat = state
        .db
        .get_chat(chat_id)?
        .ok_or_else(|| "Чат не найден".to_string())?;

    let settings = state.db.get_settings()?;

    // Save user message & auto-title
    state
        .db
        .add_message(chat_id, "user", user_text, None, None, None)?;

    let short_title: String = user_text.trim().chars().take(48).collect();
    if !short_title.is_empty() {
        let _ = state.db.update_chat_title_if_default(chat_id, &short_title);
    }

    let provider = create_provider(&profile)?;
    let workspace = chat.workspace_path.as_deref();
    let tools = build_tool_definitions(&state.mcp, workspace.is_some()).await;

    let mut sys_prompt = settings.system_prompt.clone();
    if let Some(ws) = workspace {
        sys_prompt.push_str(&format!("\n\nАктивная рабочая папка (Workspace): {ws}"));
    } else {
        sys_prompt.push_str("\n\nРабочая папка не выбрана. Файловые инструменты и терминал недоступны.");
    }

    for _ in 0..MAX_TOOL_ITERATIONS {
        if cancel.load(Ordering::Relaxed) {
            break;
        }

        let stored = state.db.get_chat_messages(chat_id)?;
        let api_messages: Vec<ChatMessage> = stored
            .into_iter()
            .map(|m| {
                let tcs = m
                    .tool_calls_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<Vec<ToolCallRequest>>(s).ok());
                ChatMessage {
                    role: m.role,
                    content: m.content,
                    tool_calls: tcs,
                    tool_call_id: m.tool_call_id,
                    tool_name: m.tool_name,
                }
            })
            .collect();

        let (tx, mut rx) = mpsc::unbounded_channel();
        let stream_fut = provider.stream_chat(
            api_messages,
            tools.clone(),
            Some(sys_prompt.clone()),
            tx,
            Arc::clone(cancel),
        );

        let app_clone = app.clone();
        let chat_id_owned = chat_id.to_string();

        let collect_fut = async move {
            let mut full_text = String::new();
            let mut tool_calls = Vec::new();
            while let Some(chunk) = rx.recv().await {
                match chunk {
                    StreamChunk::TextDelta(delta) => {
                        full_text.push_str(&delta);
                        let _ = app_clone.emit(
                            "chat:delta",
                            ChatDeltaEvent {
                                chat_id: chat_id_owned.clone(),
                                delta,
                            },
                        );
                    }
                    StreamChunk::ToolCall(tc) => {
                        tool_calls.push(tc);
                    }
                    StreamChunk::Done => break,
                }
            }
            (full_text, tool_calls)
        };

        let (stream_res, (assistant_text, tool_calls)) = tokio::join!(stream_fut, collect_fut);
        stream_res?;

        if cancel.load(Ordering::Relaxed) {
            if !assistant_text.is_empty() {
                state
                    .db
                    .add_message(chat_id, "assistant", &assistant_text, None, None, None)?;
            }
            break;
        }

        let tcs_json = if tool_calls.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&tool_calls).map_err(|e| e.to_string())?)
        };

        state.db.add_message(
            chat_id,
            "assistant",
            &assistant_text,
            tcs_json.as_deref(),
            None,
            None,
        )?;

        if tool_calls.is_empty() {
            break;
        }

        for tc in tool_calls {
            if cancel.load(Ordering::Relaxed) {
                break;
            }

            let _ = app.emit(
                "chat:tool-call",
                ToolCallEvent {
                    chat_id: chat_id.to_string(),
                    tool_call_id: tc.id.clone(),
                    name: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                },
            );

            let args_val: Value =
                serde_json::from_str(&tc.arguments).unwrap_or_else(|_| serde_json::json!({}));

            let is_edit_tool = matches!(tc.name.as_str(), "write_file" | "edit_file");
            let needs_confirm = if auto_approve_edits && is_edit_tool {
                false
            } else {
                requires_confirmation(&tc.name, settings.auto_approve_reads)
            };

            let approved = if needs_confirm {
                let approval_id = Uuid::new_v4().to_string();
                let (old_content, new_content, command) =
                    preview_tool_action(&tc.name, &args_val, workspace);

                let (tx_app, rx_app) = oneshot::channel();
                state
                    .pending_approvals
                    .lock()
                    .await
                    .insert(approval_id.clone(), tx_app);

                let _ = app.emit(
                    "chat:approval-request",
                    ApprovalRequestEvent {
                        chat_id: chat_id.to_string(),
                        approval_id: approval_id.clone(),
                        tool_name: tc.name.clone(),
                        arguments: tc.arguments.clone(),
                        old_content,
                        new_content,
                        command,
                        cwd: workspace.map(|s| s.to_string()),
                    },
                );

                rx_app.await.unwrap_or_default()
            } else {
                true
            };

            let (output, is_error) = if !approved {
                (
                    "Действие отклонено пользователем.".to_string(),
                    true,
                )
            } else {
                match execute_tool(&tc.name, &args_val, workspace, &settings.shell, &state.mcp)
                    .await
                {
                    Ok(res) => (res, false),
                    Err(err) => (format!("Ошибка выполнения инструмента: {err}"), true),
                }
            };

            state.db.add_message(
                chat_id,
                "tool",
                &output,
                None,
                Some(&tc.id),
                Some(&tc.name),
            )?;

            let _ = app.emit(
                "chat:tool-result",
                ToolResultEvent {
                    chat_id: chat_id.to_string(),
                    tool_call_id: tc.id,
                    name: tc.name,
                    output,
                    is_error,
                },
            );
        }
    }

    Ok(())
}
