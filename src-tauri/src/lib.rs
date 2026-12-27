mod context;
mod updates;
mod agent;
mod chatgpt;
mod commands;
mod db;
mod errors;
mod images;
mod project;
mod secrets;
mod providers;
mod tools;
mod undo;

use agent::AppState;
use db::Database;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::Mutex;
use tools::mcp::McpManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(windows)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("Не удалось получить AppData: {e}"))?;
            let db_path = data_dir.join("jesse.db");
            let db = Arc::new(Database::open(&db_path)?);
            let mcp = Arc::new(McpManager::new());

            // Auto-connect configured MCP servers on startup
            if let Ok(settings) = db.get_settings() {
                let mcp_clone = Arc::clone(&mcp);
                let cfg = settings.mcp_config;
                tauri::async_runtime::spawn(async move {
                    let _ = mcp_clone.reload_from_json(&cfg).await;
                });
            }

            let account = chatgpt::Account::new(Arc::clone(&db), Default::default());
            let state = Arc::new(AppState {
                chatgpt: Arc::new(account),
                db,
                mcp,
                pending_approvals: Arc::new(Mutex::new(HashMap::new())),
                active_cancel: Arc::new(Mutex::new(HashMap::new())),
            });

            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            updates::check_update,
            updates::install_update,
            commands::list_profiles,
            commands::save_profile,
            commands::delete_profile,
            commands::set_active_profile,
            commands::fetch_provider_models,
            commands::list_chats,
            commands::create_chat,
            commands::delete_chat,
            commands::update_chat_workspace,
            commands::get_chat_messages,
            commands::send_message,
            commands::retry_message,
            commands::read_attached_file,
            commands::suggest_files,
            commands::get_project_rules,
            commands::chatgpt_status,
            commands::chatgpt_login,
            commands::chatgpt_cancel_login,
            commands::chatgpt_logout,
            commands::chatgpt_open_usage,
            commands::prepare_image,
            commands::get_image,
            commands::list_task_changes,
            commands::get_task_diff,
            commands::undo_task,
            commands::cancel_generation,
            commands::respond_tool_approval,
            commands::get_settings,
            commands::save_settings,
            commands::reload_mcp_servers,
            commands::get_mcp_status,
        ])
        .run(tauri::generate_context!())
        .expect("Ошибка запуска Jesse");
}
