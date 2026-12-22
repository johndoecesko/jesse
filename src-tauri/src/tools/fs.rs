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
    let meta =
        std::fs::metadata(&resolved).map_err(|e| format!("Не удалось прочитать метаданные: {e}"))?;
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

pub fn preview_write_file(
    workspace: &str,
    path: &str,
    new_content: &str,
) -> Result<(String, String), String> {
    let resolved = resolve_workspace_path(workspace, path, true)?;
    let old_content = if resolved.exists() {
        std::fs::read_to_string(&resolved).unwrap_or_default()
    } else {
        String::new()
    };
    Ok((old_content, new_content.to_string()))
}

pub fn apply_write_file(workspace: &str, path: &str, content: &str) -> Result<String, String> {
    let resolved = resolve_workspace_path(workspace, path, true)?;
    if let Some(parent) = resolved.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Не удалось создать родительскую папку: {e}"))?;
    }
    std::fs::write(&resolved, content.as_bytes())
        .map_err(|e| format!("Не удалось записать файл '{path}': {e}"))?;
    Ok(format!("Файл '{path}' успешно сохранён ({} байт).", content.len()))
}

pub fn preview_edit_file(
    workspace: &str,
    path: &str,
    old_text: &str,
    new_text: &str,
) -> Result<(String, String), String> {
    let resolved = resolve_workspace_path(workspace, path, false)?;
    let current = std::fs::read_to_string(&resolved)
        .map_err(|e| format!("Не удалось прочитать файл '{path}': {e}"))?;

    if !current.contains(old_text) {
        return Err(format!(
            "Фрагмент old_text не найден в файле '{path}'. Проверьте точное совпадение."
        ));
    }

    let updated = current.replacen(old_text, new_text, 1);
    Ok((current, updated))
}

pub fn apply_edit_file(
    workspace: &str,
    path: &str,
    old_text: &str,
    new_text: &str,
) -> Result<String, String> {
    let resolved = resolve_workspace_path(workspace, path, false)?;
    let (_, updated) = preview_edit_file(workspace, path, old_text, new_text)?;
    std::fs::write(&resolved, updated.as_bytes())
        .map_err(|e| format!("Не удалось обновить файл '{path}': {e}"))?;
    Ok(format!("Файл '{path}' успешно обновлён."))
}
