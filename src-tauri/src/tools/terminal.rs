use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;

pub async fn run_terminal(workspace: &str, command: &str, shell: &str) -> Result<String, String> {
    run_with_timeout(workspace, command, shell, Duration::from_secs(60)).await
}

async fn run_with_timeout(
    workspace: &str,
    command: &str,
    shell: &str,
    timeout: Duration,
) -> Result<String, String> {
    let mut cmd = if shell == "cmd" {
        let mut c = Command::new("cmd.exe");
        let full = format!("chcp 65001 >nul && {command}");
        // cmd /S removes the outer pair and preserves quotes inside the command.
        #[cfg(windows)]
        c.args(["/D", "/S", "/C"]).raw_arg(format!("\"{full}\""));
        #[cfg(not(windows))]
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

    cmd.kill_on_drop(true)
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить терминал ({shell}): {e}"))?;

    #[cfg(windows)]
    let mut job =
        Job::attach(&child).map_err(|e| format!("Не удалось создать группу процессов: {e}"))?;
    let stdout = child.stdout.take().ok_or("Недоступен stdout")?;
    let stderr = child.stderr.take().ok_or("Недоступен stderr")?;
    let (status, out, err) = tokio::time::timeout(timeout, async {
        tokio::try_join!(child.wait(), read_output(stdout), read_output(stderr))
    })
    .await
    .map_err(|_| {
        format!(
            "Превышен таймаут выполнения команды ({} сек).",
            timeout.as_secs()
        )
    })?
    .map_err(|e| format!("Ошибка ожидания команды: {e}"))?;
    #[cfg(windows)]
    {
        job.completed = true;
    }
    let stdout = String::from_utf8_lossy(&out);
    let stderr = String::from_utf8_lossy(&err);
    let code = status.code().unwrap_or(-1);

    let mut combined = String::new();
    combined.push_str(&format!("Код выхода: {code}\n"));
    if !stdout.trim().is_empty() {
        combined.push_str(&format!("--- STDOUT ---\n{stdout}\n"));
    }
    if !stderr.trim().is_empty() {
        combined.push_str(&format!("--- STDERR ---\n{stderr}\n"));
    }
    Ok(limit_output(combined))
}

fn limit_output(mut combined: String) -> String {
    if combined.len() > MAX_OUTPUT_BYTES {
        let mut end = MAX_OUTPUT_BYTES;
        while !combined.is_char_boundary(end) {
            end -= 1;
        }
        combined.truncate(end);
        combined.push_str("\n[...вывод обрезан...]");
    }

    combined
}

// Drain both pipes even after reaching the display limit so the process cannot block on output.
async fn read_output(mut reader: impl tokio::io::AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::new();
    let mut buf = [0; 8192];
    loop {
        let count = reader.read(&mut buf).await?;
        if count == 0 {
            return Ok(bytes);
        }
        let keep = count.min(MAX_OUTPUT_BYTES + 4 - bytes.len());
        bytes.extend_from_slice(&buf[..keep]);
    }
}

#[cfg(windows)]
struct Job {
    handle: std::os::windows::io::OwnedHandle,
    completed: bool,
}

#[cfg(windows)]
impl Job {
    fn attach(child: &tokio::process::Child) -> std::io::Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        let process = child
            .raw_handle()
            .ok_or_else(|| std::io::Error::other("Процесс завершён"))?;
        // SAFETY: null arguments request an unnamed job with default attributes.
        // Transfer its sole handle to OwnedHandle; child owns the borrowed process handle.
        unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(raw);
            if AssignProcessToJobObject(handle.as_raw_handle(), process) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self {
                handle,
                completed: false,
            })
        }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        use std::os::windows::io::AsRawHandle;
        if !self.completed {
            // SAFETY: the job handle remains owned and open until this method returns.
            unsafe {
                windows_sys::Win32::System::JobObjects::TerminateJobObject(
                    self.handle.as_raw_handle(),
                    1,
                );
            }
        }
    }
}

#[test]
fn truncate_utf8() {
    let prefix = "x".repeat(MAX_OUTPUT_BYTES - 1);
    assert_eq!(
        limit_output(format!("{prefix}Я")),
        format!("{prefix}\n[...вывод обрезан...]")
    );
}

#[cfg(windows)]
#[tokio::test]
async fn timeout_stops_command() {
    let dir = tempfile::tempdir().unwrap();
    let result = run_with_timeout(dir.path().to_str().unwrap(),
        "echo started > started.txt & powershell.exe -NoProfile -Command \"Start-Sleep -Seconds 2; Set-Content finished.txt done\"",
        "cmd", Duration::from_secs(1)).await;
    assert!(result.unwrap_err().contains("таймаут"));
    assert!(dir.path().join("started.txt").exists());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!dir.path().join("finished.txt").exists());
}
