use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;

pub async fn run_terminal(workspace: &str, command: &str, shell: &str) -> Result<String, String> {
    let mut cmd = if shell == "cmd" {
        let mut c = Command::new("cmd.exe");
        let full = format!("chcp 65001 >nul && {command}");
        c.args(["/C", &full]);
        c
    } else {
        let mut c = Command::new("powershell.exe");
        let full = format!(
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; {command}"
        );
        c.args(["-NoProfile", "-NonInteractive", "-Command", &full]);
        c
    };

    cmd.current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let child = cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить терминал ({shell}): {e}"))?;

    let output = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .map_err(|_| "Превышен таймаут выполнения команды (60 сек).".to_string())?
        .map_err(|e| format!("Ошибка ожидания команды: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let code = output.status.code().unwrap_or(-1);

    let mut combined = String::new();
    combined.push_str(&format!("Код выхода: {code}\n"));
    if !stdout.trim().is_empty() {
        combined.push_str(&format!("--- STDOUT ---\n{stdout}\n"));
    }
    if !stderr.trim().is_empty() {
        combined.push_str(&format!("--- STDERR ---\n{stderr}\n"));
    }
    if combined.len() > MAX_OUTPUT_BYTES {
        combined.truncate(MAX_OUTPUT_BYTES);
        combined.push_str("\n[...вывод обрезан...]");
    }

    Ok(combined)
}
