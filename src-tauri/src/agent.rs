use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::db::{Database, StoredMessage};
use crate::errors::{self, ErrorView};
use crate::images::Image;
use crate::providers::{create_provider, ChatMessage, StreamChunk, ToolCallRequest};
use crate::tools::mcp::McpManager;
use crate::tools::{
    build_tool_definitions, execute_tool, prepare_tool_change, requires_confirmation,
};

const MAX_TOOL_ITERATIONS: usize = 12;
const SKIPPED_IMAGE_NOTE: &str =
    "\n[Изображения из этого сообщения не переданы: в профиле модели они отключены.]";
const KEY_ERROR: &str = "Не удалось расшифровать API-ключ профиля: он сохранён в другой учётной записи Windows. Откройте Настройки → Профили моделей → Изм. и введите ключ заново.";
const REVERTED_NOTE: &str =
    "\n[Пользователь позже откатил эту правку. Прочитайте файл заново, прежде чем его менять.]";

pub struct AppState {
    pub chatgpt: Arc<crate::chatgpt::Account>,
    pub db: Arc<Database>,
    pub mcp: Arc<McpManager>,
    pub pending_approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub active_cancel: Arc<Mutex<HashMap<String, CancellationToken>>>,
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
    error: ErrorView,
}

/// Выполняет запрос. Без `user_text` повторяет последний запрос, который прервала ошибка.
pub async fn run_chat_turn(
    app: AppHandle,
    state: Arc<AppState>,
    chat_id: String,
    user_text: Option<String>,
    images: Vec<Image>,
    auto_approve_edits: bool,
    cancel: CancellationToken,
) {
    let result = run_chat_turn_inner(
        &app,
        &state,
        &chat_id,
        user_text.as_deref(),
        &images,
        auto_approve_edits,
        &cancel,
    )
    .await;

    {
        let mut guard = state.active_cancel.lock().await;
        guard.remove(&chat_id);
    }

    match result {
        Ok(()) => {
            let _ = app.emit("chat:done", ChatDoneEvent { chat_id });
        }
        Err(err) => {
            let profile = state.db.get_active_profile().ok().flatten();
            let service = profile.map_or_else(|| "Модель".to_string(), |p| p.name);
            let _ = app.emit(
                "chat:error",
                ChatErrorEvent {
                    chat_id,
                    error: errors::describe(&err, &service),
                },
            );
        }
    }
}

/// Сообщение пользователя, на которое ещё нет ответа.
fn unanswered_task(messages: &[StoredMessage]) -> Result<String, String> {
    match messages.last() {
        Some(last) if last.role != "assistant" => messages
            .iter()
            .rfind(|m| m.role == "user")
            .map(|m| m.id.clone()),
        _ => None,
    }
    .ok_or_else(|| "Повторять нечего: на последнее сообщение уже есть ответ".into())
}

/// Сохраняет сообщение пользователя и называет по нему новый чат.
fn save_request(
    db: &Database,
    chat_id: &str,
    user_text: &str,
    images: &[Image],
) -> Result<String, String> {
    let task_id = db
        .add_message(chat_id, "user", user_text, None, None, None)?
        .id;
    db.add_images(&task_id, images)?;

    let short_title: String = user_text.trim().chars().take(48).collect();
    let short_title = if short_title.is_empty() && !images.is_empty() {
        "Изображение".to_owned()
    } else {
        short_title
    };
    if !short_title.is_empty() {
        let _ = db.update_chat_title_if_default(chat_id, &short_title);
    }
    Ok(task_id)
}

async fn run_chat_turn_inner(
    app: &AppHandle,
    state: &Arc<AppState>,
    chat_id: &str,
    user_text: Option<&str>,
    images: &[Image],
    auto_approve_edits: bool,
    cancel: &CancellationToken,
) -> Result<(), String> {
    if let Some(command @ ("/compact" | "/restore")) = user_text.map(str::trim) {
        return state.db.compact(chat_id, command == "/restore");
    }
    let chat = state
        .db
        .get_chat(chat_id)?
        .ok_or_else(|| "Чат не найден".to_string())?;

    // Сообщение сохраняем до проверки профиля: после ошибки его можно повторить.
    let task_id = match user_text {
        Some(text) => save_request(&state.db, chat_id, text, images)?,
        None => unanswered_task(&state.db.get_chat_messages(chat_id)?)?,
    };

    let profile = state.db.get_active_profile()?.ok_or_else(|| {
        "Не выбран активный профиль модели. Откройте Настройки → Профили моделей.".to_string()
    })?;

    if profile.key_error {
        return Err(KEY_ERROR.into());
    }

    let mut usage = chat.usage;
    let settings = state.db.get_settings()?;

    let provider = create_provider(&profile, &state.chatgpt)?;
    let workspace = chat.workspace_path.as_deref();
    let tools = build_tool_definitions(&state.mcp, workspace.is_some()).await;

    let mut sys_prompt = settings.system_prompt.clone();
    if !profile.options.prompt.trim().is_empty() {
        sys_prompt.push_str("\n\n");
        sys_prompt.push_str(&profile.options.prompt);
    }
    if let Some(ws) = workspace {
        sys_prompt.push_str(&format!("\n\nАктивная рабочая папка (Workspace): {ws}"));
        // Ошибку чтения правил показывает интерфейс. Чат при этом продолжает работать.
        if let Ok(Some(rules)) = crate::project::load_rules(ws) {
            sys_prompt.push_str(&rules.prompt());
        }
    } else {
        sys_prompt
            .push_str("\n\nРабочая папка не выбрана. Файловые инструменты и терминал недоступны.");
    }

    let chat_images = state.db.chat_images(chat_id)?;
    for iteration in 0..MAX_TOOL_ITERATIONS {
        if cancel.is_cancelled() {
            break;
        }

        let stored = state.db.get_chat_messages(chat_id)?;
        let reverted = state.db.reverted_messages(chat_id)?;
        let api_messages: Vec<ChatMessage> = stored
            .into_iter()
            .map(|mut m| {
                if reverted.contains(&m.id) {
                    m.content.push_str(REVERTED_NOTE);
                }
                let mut images = chat_images.get(&m.id).cloned().unwrap_or_default();
                if !images.is_empty() && !profile.options.images {
                    images.clear();
                    m.content.push_str(SKIPPED_IMAGE_NOTE);
                }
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
                    images,
                }
            })
            .collect();

        let plan = crate::context::plan(
            api_messages,
            &sys_prompt,
            &tools,
            &profile.options,
            chat.compact_before,
        )?;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let stream_fut =
            provider.stream_chat(plan.messages, tools.clone(), Some(sys_prompt.clone()), tx);

        let stream_fut = async move {
            tokio::select! {
                _ = cancel.cancelled() => Ok(()),
                result = stream_fut => result,
            }
        };
        let app_clone = app.clone();
        let chat_id_owned = chat_id.to_string();

        let collect_fut = async move {
            let (mut measured_in, mut measured_out) = (None, None);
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
                    StreamChunk::Usage(i, o) => {
                        measured_in = i.or(measured_in);
                        measured_out = o.or(measured_out);
                    }
                    StreamChunk::Done => break,
                }
            }
            (full_text, tool_calls, measured_in, measured_out)
        };

        let (stream_res, (assistant_text, tool_calls, measured_in, measured_out)) =
            tokio::join!(stream_fut, collect_fut);
        if (stream_res.is_ok() && !cancel.is_cancelled())
            || !assistant_text.is_empty()
            || measured_in.is_some()
        {
            let input = measured_in.unwrap_or(plan.input);
            let output = measured_out.unwrap_or_else(|| {
                crate::context::estimate(&assistant_text)
                    + tool_calls
                        .iter()
                        .map(|tc| {
                            crate::context::estimate(&tc.arguments)
                                + crate::context::estimate(&tc.name)
                        })
                        .sum::<u64>()
            });
            usage.input = usage.input.saturating_add(input);
            usage.output = usage.output.saturating_add(output);
            usage.estimated |= measured_in.is_none() || measured_out.is_none();
            usage.last_cost = profile.options.cost(input, output);
            usage.cost = if usage.requests == 0 {
                usage.last_cost
            } else {
                usage
                    .cost
                    .zip(usage.last_cost)
                    .map(|(prev, inc)| prev + inc)
            };
            usage.requests += 1;
            usage.last_input = input;
            usage.window = profile.options.window;
            usage.omitted = plan.omitted;
            state.db.save_usage(chat_id, &usage)?;
        }
        stream_res?;

        if cancel.is_cancelled() {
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
            // Complete every recorded call so the next request has valid tool history.
            if cancel.is_cancelled() {
                state.db.add_message(
                    chat_id,
                    "tool",
                    "Отменено.",
                    None,
                    Some(&tc.id),
                    Some(&tc.name),
                )?;
                continue;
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

            let change = is_edit_tool.then(|| prepare_tool_change(&tc.name, &args_val, workspace));
            let approved = if needs_confirm && !matches!(change, Some(Err(_))) {
                let approval_id = Uuid::new_v4().to_string();
                let preview = change.as_ref().and_then(|c| c.as_ref().ok());
                let old_content = preview.map(|c| c.original.clone().unwrap_or_default());
                let new_content = preview.and_then(|c| c.updated.clone());
                let command = args_val
                    .get("command")
                    .and_then(Value::as_str)
                    .map(str::to_owned);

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

                tokio::select! {
                    _ = cancel.cancelled() => {
                        state.pending_approvals.lock().await.remove(&approval_id);
                        false
                    },
                    answer = rx_app => answer.unwrap_or_default(),
                }
            } else {
                true
            };

            let mut change_id = None;
            let (output, is_error) = if cancel.is_cancelled() {
                ("Отменено.".into(), true)
            } else if !approved {
                ("Действие отклонено пользователем.".to_string(), true)
            } else {
                let result = if let Some(change) = change {
                    change.and_then(|c| {
                        let ws = workspace.ok_or("Рабочая папка не выбрана")?;
                        let id = state.db.add_file_change(chat_id, &task_id, ws, &c)?;
                        match c.apply() {
                            Ok(saved) => {
                                change_id = Some(id);
                                Ok(saved)
                            }
                            Err(error) => {
                                state.db.delete_file_change(id)?;
                                Err(error)
                            }
                        }
                    })
                } else {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => Err("Отменено.".into()),
                        result = execute_tool(&tc.name, &args_val, workspace, &settings.shell, &state.mcp) => result,
                    }
                };
                match result {
                    Ok(res) => (res, false),
                    Err(err) => (format!("Ошибка выполнения инструмента: {err}"), true),
                }
            };

            let message = state.db.add_message(
                chat_id,
                "tool",
                &output,
                None,
                Some(&tc.id),
                Some(&tc.name),
            )?;
            if let Some(id) = change_id {
                state.db.link_file_change(id, &message.id)?;
            }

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
        if iteration + 1 == MAX_TOOL_ITERATIONS && !cancel.is_cancelled() {
            return Err(format!("Достигнут лимит в {MAX_TOOL_ITERATIONS} шагов. Отправьте «Продолжай», чтобы продолжить."));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_request_can_be_repeated_without_a_new_message() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("test.db")).unwrap();
        let chat = db.create_chat(None, None).unwrap().id;
        let task = save_request(&db, &chat, "Проверь тесты", &[]).unwrap();
        let find = || unanswered_task(&db.get_chat_messages(&chat).unwrap());
        assert_eq!(find().unwrap(), task);

        // Ошибка после вызова инструмента: задача остаётся той же.
        let add = |role, text| db.add_message(&chat, role, text, None, None, None).unwrap();
        add("assistant", "Смотрю");
        assert!(find().is_err());
        add("tool", "Готово");
        assert_eq!(find().unwrap(), task);
        assert_eq!(db.list_chats().unwrap()[0].title, "Проверь тесты");
    }
}
