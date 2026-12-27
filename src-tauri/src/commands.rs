use std::sync::Arc;
use tauri::{AppHandle, State};
use tokio_util::sync::CancellationToken;

use crate::agent::{run_chat_turn, AppState};
use crate::chatgpt::{self, Status};
use crate::context::Options;
use crate::db::{AppSettings, ChatSummary, ModelProfile, ProfileInput, StoredMessage};
use crate::images::{self, Image};
use crate::project::{self, Attachment, Rules};
use crate::providers::create_provider;
use crate::tools::mcp::McpServerStatus;
use crate::undo::{self, FileDiff, TaskChanges, UndoResult};

#[tauri::command]
pub fn list_profiles(state: State<'_, Arc<AppState>>) -> Result<Vec<ModelProfile>, String> {
    state.db.list_profiles()
}

#[tauri::command]
pub fn save_profile(
    state: State<'_, Arc<AppState>>,
    input: ProfileInput,
) -> Result<ModelProfile, String> {
    state.db.save_profile(input)
}

#[tauri::command]
pub fn delete_profile(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    state.db.delete_profile(&id)
}

#[tauri::command]
pub fn set_active_profile(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    state.db.set_active_profile(&id)
}

#[tauri::command]
pub async fn fetch_provider_models(
    state: State<'_, Arc<AppState>>,
    protocol: String,
    base_url: String,
    api_key: String,
) -> Result<Vec<String>, String> {
    let dummy = ModelProfile {
        id: String::new(),
        name: String::new(),
        protocol,
        base_url: base_url.trim().trim_end_matches('/').to_string(),
        api_key,
        key_error: false,
        model: String::new(),
        options: Default::default(),
        is_active: false,
        created_at: String::new(),
    };
    let provider = create_provider(&dummy, &state.chatgpt)?;
    provider.list_models().await
}

#[tauri::command]
pub fn chatgpt_status(state: State<'_, Arc<AppState>>) -> Result<Status, String> {
    state.chatgpt.status()
}

/// Входит через браузер. При первом входе создаёт и выбирает профиль с доступной моделью.
#[tauri::command]
pub async fn chatgpt_login(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Status, String> {
    use tauri_plugin_opener::OpenerExt;
    let status = state
        .chatgpt
        .login(|url| {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| format!("Не удалось открыть браузер: {e}"))
        })
        .await?;
    let has_profile = state
        .db
        .list_profiles()?
        .iter()
        .any(|p| p.protocol == chatgpt::PROTOCOL);
    if status.plan && !has_profile {
        let options = Options {
            window: 100_000,
            max_output: 16_000,
            timeout: 600,
            ..Default::default()
        };
        let provider = crate::providers::chatgpt::ChatGptProvider::new(
            Arc::clone(&state.chatgpt),
            String::new(),
            60,
        );
        let models = crate::providers::LlmProvider::list_models(&provider)
            .await
            .map_err(|e| format!("Вход выполнен, но модели не загрузились. {e}"))?;
        let model = models
            .into_iter()
            .next()
            .ok_or("Вход выполнен, но OpenAI не предложил ни одной модели.")?;
        let profile = state.db.save_profile(ProfileInput {
            id: None,
            name: "ChatGPT".into(),
            protocol: chatgpt::PROTOCOL.into(),
            base_url: state.chatgpt.endpoints.api.clone(),
            api_key: String::new(),
            model,
            options,
        })?;
        state.db.set_active_profile(&profile.id)?;
    }
    Ok(status)
}

#[tauri::command]
pub fn chatgpt_cancel_login(state: State<'_, Arc<AppState>>) {
    state.chatgpt.cancel_login();
}

#[tauri::command]
pub async fn chatgpt_logout(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    state.chatgpt.logout().await
}

#[tauri::command]
pub fn chatgpt_open_usage(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(chatgpt::USAGE_URL, None::<&str>)
        .map_err(|e| format!("Не удалось открыть браузер: {e}"))
}

#[tauri::command]
pub fn list_chats(state: State<'_, Arc<AppState>>) -> Result<Vec<ChatSummary>, String> {
    state.db.list_chats()
}

#[tauri::command]
pub fn create_chat(
    state: State<'_, Arc<AppState>>,
    title: Option<String>,
    workspace_path: Option<String>,
) -> Result<ChatSummary, String> {
    state.db.create_chat(title, workspace_path)
}

#[tauri::command]
pub async fn delete_chat(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    let active = state.active_cancel.lock().await;
    if active.contains_key(&id) {
        return Err("Сначала остановите генерацию в этом чате.".into());
    }
    state.db.delete_chat(&id)
}

#[tauri::command]
pub fn update_chat_workspace(
    state: State<'_, Arc<AppState>>,
    id: String,
    workspace_path: Option<String>,
) -> Result<(), String> {
    state.db.update_chat_workspace(&id, workspace_path)
}

#[tauri::command]
pub fn get_chat_messages(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
) -> Result<Vec<StoredMessage>, String> {
    state.db.get_chat_messages(&chat_id)
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    content: String,
    auto_approve_edits: Option<bool>,
    images: Option<Vec<Image>>,
) -> Result<(), String> {
    let images = images.unwrap_or_default();
    if images.len() > images::MAX_IMAGES {
        return Err(format!(
            "К сообщению можно добавить до {} изображений.",
            images::MAX_IMAGES
        ));
    }
    start_turn(
        app,
        &state,
        chat_id,
        Some(content),
        images,
        auto_approve_edits,
    )
    .await
}

/// Повторяет последний запрос чата, который остановила ошибка.
#[tauri::command]
pub async fn retry_message(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    auto_approve_edits: Option<bool>,
) -> Result<(), String> {
    start_turn(app, &state, chat_id, None, Vec::new(), auto_approve_edits).await
}

async fn start_turn(
    app: AppHandle,
    state: &Arc<AppState>,
    chat_id: String,
    content: Option<String>,
    images: Vec<Image>,
    auto_approve_edits: Option<bool>,
) -> Result<(), String> {
    let cancel = CancellationToken::new();
    let mut active = state.active_cancel.lock().await;
    if active.contains_key(&chat_id) {
        return Err("В этом чате уже выполняется запрос.".into());
    }
    active.insert(chat_id.clone(), cancel.clone());
    let state = Arc::clone(state);
    let auto_edits = auto_approve_edits.unwrap_or(false);
    tokio::spawn(async move {
        run_chat_turn(app, state, chat_id, content, images, auto_edits, cancel).await;
    });
    Ok(())
}

#[tauri::command]
pub fn read_attached_file(workspace: String, path: String) -> Result<Attachment, String> {
    project::read_attachment(&workspace, &path)
}

#[tauri::command]
pub async fn suggest_files(workspace: String, query: String) -> Result<Vec<String>, String> {
    // Обход большой папки не должен занимать поток интерфейса.
    tokio::task::spawn_blocking(move || project::suggest_files(&workspace, &query))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_project_rules(workspace: String) -> Result<Option<Rules>, String> {
    project::load_rules(&workspace)
}

#[tauri::command]
pub async fn prepare_image(data: String) -> Result<Image, String> {
    tokio::task::spawn_blocking(move || images::prepare(&data))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_image(state: State<'_, Arc<AppState>>, id: i64) -> Result<Image, String> {
    state.db.get_image(id)
}

#[tauri::command]
pub fn list_task_changes(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
) -> Result<Vec<TaskChanges>, String> {
    undo::list(&state.db, &chat_id)
}

#[tauri::command]
pub fn get_task_diff(
    state: State<'_, Arc<AppState>>,
    task_id: String,
    path: String,
) -> Result<FileDiff, String> {
    undo::diff(&state.db, &task_id, &path)
}

#[tauri::command]
pub async fn undo_task(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
    task_id: String,
) -> Result<Vec<UndoResult>, String> {
    // Блокировка не даёт начать новый запрос в чате во время отката.
    let active = state.active_cancel.lock().await;
    if active.contains_key(&chat_id) {
        return Err("Сначала дождитесь ответа или остановите генерацию в этом чате.".into());
    }
    undo::undo(&state.db, &task_id)
}

#[tauri::command]
pub async fn cancel_generation(
    state: State<'_, Arc<AppState>>,
    chat_id: String,
) -> Result<(), String> {
    if let Some(cancel) = state.active_cancel.lock().await.get(&chat_id) {
        cancel.cancel();
    }
    Ok(())
}

#[tauri::command]
pub async fn respond_tool_approval(
    state: State<'_, Arc<AppState>>,
    approval_id: String,
    approved: bool,
) -> Result<(), String> {
    if let Some(tx) = state.pending_approvals.lock().await.remove(&approval_id) {
        let _ = tx.send(approved);
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> Result<AppSettings, String> {
    state.db.get_settings()
}

#[tauri::command]
pub fn save_settings(state: State<'_, Arc<AppState>>, settings: AppSettings) -> Result<(), String> {
    state.db.save_settings(&settings)
}

#[tauri::command]
pub async fn reload_mcp_servers(
    state: State<'_, Arc<AppState>>,
    config_json: String,
) -> Result<Vec<McpServerStatus>, String> {
    let mut settings = state.db.get_settings()?;
    settings.mcp_config = config_json.clone();
    state.db.save_settings(&settings)?;
    state.mcp.reload_from_json(&config_json).await
}

#[tauri::command]
pub async fn get_mcp_status(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<McpServerStatus>, String> {
    Ok(state.mcp.get_statuses().await)
}
