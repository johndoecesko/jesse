use tauri::AppHandle;

#[cfg(windows)]
async fn latest(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    use tauri_plugin_updater::UpdaterExt;
    app.updater_builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| format!("Не удалось получить подписанный манифест обновления: {e}"))
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(windows)]
    return Ok(latest(&app).await?.map(|update| update.version));
    #[cfg(not(windows))]
    Ok(None)
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    version: String,
    state: tauri::State<'_, std::sync::Arc<crate::agent::AppState>>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let update = latest(&app)
            .await?
            .filter(|u| u.version == version)
            .ok_or("Версия изменилась. Проверьте обновления снова.")?;
        let bytes = update
            .download(|_, _| {}, || {})
            .await
            .map_err(|e| e.to_string())?;
        let active = state.active_cancel.lock().await;
        if !active.is_empty() {
            return Err("Завершите активные запросы перед установкой.".into());
        }
        update.install(bytes).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    Err("Обновления доступны в Windows".into())
}
