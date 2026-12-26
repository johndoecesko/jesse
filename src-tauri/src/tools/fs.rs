use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

const MAX_READ_BYTES: usize = 256 * 1024;
const MAX_SEARCH_RESULTS: usize = 100;

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(c) => out.push(c),
        }
    }
    out
}

pub fn resolve_workspace_path(
    workspace: &str,
    rel_or_abs: &str,
    allow_nonexistent: bool,
) -> Result<PathBuf, String> {
    let ws_canon = std::fs::canonicalize(workspace)
        .map_err(|e| format!("Рабочая папка недоступна ({workspace}): {e}"))?;

    let req_path = Path::new(rel_or_abs);
    let candidate = if req_path.is_absolute() {
        req_path.to_path_buf()
    } else {
        ws_canon.join(req_path)
    };

    if candidate.exists() {
        let canon = std::fs::canonicalize(&candidate)
            .map_err(|e| format!("Не удалось разрешить путь {rel_or_abs}: {e}"))?;
        if !canon.starts_with(&ws_canon) {
            return Err(format!(
                "Доступ запрещён: путь '{rel_or_abs}' выходит за пределы рабочей папки."
            ));
        }
        return Ok(canon);
    }

    if !allow_nonexistent {
        return Err(format!("Файл или папка не найдены: {rel_or_abs}"));
    }

    let lexical = normalize_lexical(&candidate);
    if !lexical.starts_with(&ws_canon) {
        return Err(format!(
            "Доступ запрещён: путь '{rel_or_abs}' выходит за пределы рабочей папки."
        ));
    }

    // Verify nearest existing ancestor is also inside workspace (prevents symlink escapes)
    let mut ancestor = lexical.as_path();
    while let Some(parent) = ancestor.parent() {
        if parent.exists() {
            let parent_canon = std::fs::canonicalize(parent)
                .map_err(|e| format!("Ошибка проверки родительской папки: {e}"))?;
            if !parent_canon.starts_with(&ws_canon) {
                return Err(format!(
                    "Доступ запрещён: путь '{rel_or_abs}' выходит за пределы рабочей папки."
                ));
            }
            break;
        }
        ancestor = parent;
    }

    Ok(lexical)
}

pub fn read_file(workspace: &str, path: &str) -> Result<String, String> {
    let resolved = resolve_workspace_path(workspace, path, false)?;
    let meta = std::fs::metadata(&resolved)
        .map_err(|e| format!("Не удалось прочитать метаданные: {e}"))?;
    if meta.is_dir() {
        return Err(format!("'{path}' является папкой, используйте list_dir."));
    }
    let bytes = std::fs::read(&resolved).map_err(|e| format!("Ошибка чтения файла: {e}"))?;
    if bytes.len() > MAX_READ_BYTES {
        let truncated = String::from_utf8_lossy(&bytes[..MAX_READ_BYTES]);
        return Ok(format!(
            "{truncated}\n\n[...файл обрезан на {} КБ...]",
            MAX_READ_BYTES / 1024
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

pub fn list_dir(workspace: &str, path: Option<&str>) -> Result<String, String> {
    let target = path.unwrap_or(".");
    let resolved = resolve_workspace_path(workspace, target, false)?;
    let entries = std::fs::read_dir(&resolved)
        .map_err(|e| format!("Не удалось прочитать папку '{target}': {e}"))?;

    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            dirs.push(format!("[DIR]  {name}/"));
        } else {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            files.push(format!("[FILE] {name} ({size} Б)"));
        }
    }
    dirs.sort();
    files.sort();
    dirs.extend(files);
    if dirs.is_empty() {
        Ok("(папка пуста)".to_string())
    } else {
        Ok(dirs.join("\n"))
    }
}

pub fn search_files(workspace: &str, query: &str, subpath: Option<&str>) -> Result<String, String> {
    let base = subpath.unwrap_or(".");
    let resolved = resolve_workspace_path(workspace, base, false)?;
    let ws_canon = std::fs::canonicalize(workspace).map_err(|e| e.to_string())?;
    let needle = query.to_lowercase();
    let mut matches = Vec::new();

    for entry in WalkDir::new(&resolved)
        .max_depth(8)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(
                name.as_ref(),
                "node_modules" | "target" | ".git" | "dist" | ".vite"
            )
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&ws_canon)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");

        if rel.to_lowercase().contains(&needle) {
            matches.push(format!("{rel} (совпадение имени)"));
        } else if let Ok(meta) = entry.metadata() {
            if meta.len() <= 256 * 1024 {
                if let Ok(content) = std::fs::read_to_string(entry.path()) {
                    for (idx, line) in content.lines().enumerate() {
                        if line.to_lowercase().contains(&needle) {
                            let preview: String = line.trim().chars().take(120).collect();
                            matches.push(format!("{rel}:{}: {preview}", idx + 1));
                            if matches.len() >= MAX_SEARCH_RESULTS {
                                break;
                            }
                        }
                    }
                }
            }
        }
        if matches.len() >= MAX_SEARCH_RESULTS {
            break;
        }
    }

    if matches.is_empty() {
        Ok(format!("По запросу '{query}' ничего не найдено."))
    } else {
        Ok(matches.join("\n"))
    }
}

pub struct Change {
    target: PathBuf,
    /// Путь относительно рабочей папки.
    pub path: String,
    pub original: Option<String>,
    /// `None` удаляет файл. Так откатывается создание файла.
    pub updated: Option<String>,
}

fn relative(workspace: &str, target: &Path) -> Result<String, String> {
    let root = resolve_workspace_path(workspace, ".", false)?;
    Ok(target
        .strip_prefix(&root)
        .unwrap_or(target)
        .to_string_lossy()
        .replace('\\', "/"))
}

pub fn read_current(workspace: &str, path: &str) -> Result<Option<String>, String> {
    snapshot(&resolve_workspace_path(workspace, path, true)?)
}

/// Готовит замену файла точным содержимым, без подгонки переводов строк.
pub fn prepare_replacement(
    workspace: &str,
    path: &str,
    original: Option<String>,
    updated: Option<String>,
) -> Result<Change, String> {
    let target = resolve_workspace_path(workspace, path, true)?;
    Ok(Change {
        path: relative(workspace, &target)?,
        target,
        original,
        updated,
    })
}

fn snapshot(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!(
            "Не удалось прочитать {} как UTF-8: {err}",
            path.display()
        )),
    }
}

pub fn prepare_change(
    workspace: &str,
    path: &str,
    edit: Option<&str>,
    text: &str,
) -> Result<Change, String> {
    let target = resolve_workspace_path(workspace, path, edit.is_none())?;
    let original = snapshot(&target)?;
    let current = original.as_deref().unwrap_or_default();
    let crlf = current.contains("\r\n") && !current.replace("\r\n", "").contains('\n');
    let lf = current.contains('\n') && !current.contains("\r\n");
    let normalize = |value: &str| {
        if crlf {
            value.replace("\r\n", "\n").replace('\n', "\r\n")
        } else if lf {
            value.replace("\r\n", "\n")
        } else {
            value.to_owned()
        }
    };
    let mut updated = normalize(text);
    if let Some(old) = edit {
        let old = normalize(old);
        if old.is_empty()
            || current.find(&old).is_none()
            || current.find(&old) != current.rfind(&old)
        {
            return Err(format!("Укажите непустой фрагмент old_text, который встречается в '{path}' ровно один раз."));
        }
        updated = current.replacen(&old, &updated, 1);
    }
    if current.starts_with('\u{feff}') && !updated.starts_with('\u{feff}') {
        updated.insert(0, '\u{feff}');
    }
    Ok(Change {
        path: relative(workspace, &target)?,
        target,
        original,
        updated: Some(updated),
    })
}

impl Change {
    pub fn apply(self) -> Result<String, String> {
        use std::io::Write;
        let parent = self.target.parent().ok_or("Нет родительской папки")?;
        let error = |e: std::io::Error| format!("Ошибка сохранения {}: {e}", self.target.display());
        std::fs::create_dir_all(parent).map_err(error)?;
        let tmp = match &self.updated {
            Some(text) => {
                let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
                tmp.write_all(text.as_bytes()).map_err(error)?;
                tmp.as_file().sync_all().map_err(error)?;
                Some(tmp)
            }
            None => None,
        };
        // Serialize the check and replacement across concurrent chats in this process.
        static COMMIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = COMMIT.lock().map_err(|_| "Ошибка блокировки записи")?;
        if snapshot(&self.target)? != self.original {
            return Err(
                "Файл изменился после предпросмотра. Прочитайте его заново и повторите правку."
                    .into(),
            );
        }
        let Some(tmp) = tmp else {
            std::fs::remove_file(&self.target).map_err(error)?;
            return Ok(format!("Файл '{}' удалён.", self.target.display()));
        };
        if self.original.is_some() {
            tmp.persist(&self.target).map_err(|e| error(e.error))?;
        } else {
            tmp.persist_noclobber(&self.target)
                .map_err(|e| error(e.error))?;
        }
        Ok(format!(
            "Файл '{}' сохранён ({} байт).",
            self.target.display(),
            self.updated.as_deref().map_or(0, str::len)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{read_to_string, write};

    #[test]
    fn refuses_concurrent_changes_and_creation() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().to_str().unwrap();
        let file = dir.path().join("a");
        for before in [None, Some(""), Some("исходный")] {
            if let Some(text) = before {
                write(&file, text).unwrap();
            }
            let change = prepare_change(ws, "a", None, "замена").unwrap();
            write(&file, "ручная правка").unwrap();
            assert!(change.apply().is_err());
            assert_eq!(read_to_string(&file).unwrap(), "ручная правка");
            assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        }
    }

    #[test]
    fn creates_and_edits_preserving_crlf_and_bom() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().to_str().unwrap();
        prepare_change(ws, "sub/a", None, "\u{feff}тест\r\nконец")
            .unwrap()
            .apply()
            .unwrap();
        prepare_change(ws, "sub/a", Some("тест\nконец"), "один\nдва")
            .unwrap()
            .apply()
            .unwrap();
        assert_eq!(
            read_to_string(dir.path().join("sub/a")).unwrap(),
            "\u{feff}один\r\nдва"
        );
    }

    #[test]
    fn rejects_ambiguous_edits_and_invalid_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().to_str().unwrap();
        let file = dir.path().join("a");
        write(&file, "aaa").unwrap();
        for old in ["", "aa", "b"] {
            assert!(prepare_change(ws, "a", Some(old), "x").is_err());
        }
        write(file, [255]).unwrap();
        assert!(prepare_change(ws, "a", None, "x").is_err());
    }
}
