//! Файлы проекта для подсказки через @, вложения и правила из рабочей папки.

use ignore::WalkBuilder;
use serde::Serialize;
use std::path::Path;

use crate::tools::fs::{read_file, resolve_workspace_path};

const MAX_SCANNED_FILES: usize = 20_000;
const MAX_SUGGESTIONS: usize = 12;
const MAX_RULES_BYTES: usize = 16 * 1024;
/// Используется первый найденный файл с непустым содержимым.
const RULE_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
const SKIPPED_DIRS: [&str; 5] = [".git", "node_modules", "target", "dist", ".vite"];

#[derive(Clone, Debug, Serialize)]
pub struct Attachment {
    pub path: String,
    pub name: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Rules {
    pub name: String,
    pub content: String,
    pub truncated: bool,
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Чем меньше число, тем выше файл в списке. `None` — файл не подходит.
fn rank(path: &str, needle: &str) -> Option<u8> {
    let path = path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    if needle.is_empty() || name == needle || path == needle {
        Some(0)
    } else if name.starts_with(needle) {
        Some(1)
    } else if name.contains(needle) {
        Some(2)
    } else if path.contains(needle) {
        Some(3)
    } else {
        None
    }
}

/// Ищет файлы по имени и пути. Учитывает .gitignore, даже если папка не в git.
pub fn suggest_files(workspace: &str, query: &str) -> Result<Vec<String>, String> {
    let root = resolve_workspace_path(workspace, ".", false)?;
    let needle = query.replace('\\', "/").to_lowercase();
    let mut found: Vec<(u8, usize, String)> = WalkBuilder::new(&root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|entry| {
            let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0 || !is_dir || !SKIPPED_DIRS.contains(&name.as_ref())
        })
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .take(MAX_SCANNED_FILES)
        .filter_map(|entry| {
            let path = relative(&root, entry.path());
            rank(&path, &needle).map(|rank| (rank, path.matches('/').count(), path))
        })
        .collect();
    found.sort();
    found.truncate(MAX_SUGGESTIONS);
    Ok(found.into_iter().map(|(_, _, path)| path).collect())
}

/// Читает вложение и приводит путь к виду относительно рабочей папки,
/// чтобы один файл не прикреплялся дважды через @ и через диалог.
pub fn read_attachment(workspace: &str, path: &str) -> Result<Attachment, String> {
    let root = resolve_workspace_path(workspace, ".", false)?;
    let resolved = resolve_workspace_path(workspace, path, false)?;
    let path = relative(&root, &resolved);
    let content = read_file(workspace, &path)?;
    if content.contains('\0') {
        return Err(format!(
            "Файл '{path}' не текстовый, его нельзя прикрепить."
        ));
    }
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    Ok(Attachment {
        path,
        name,
        content,
    })
}

/// Загружает правила из корня рабочей папки.
pub fn load_rules(workspace: &str) -> Result<Option<Rules>, String> {
    let root = resolve_workspace_path(workspace, ".", false)?;
    for name in RULE_FILES {
        if !root.join(name).is_file() {
            continue;
        }
        let path = resolve_workspace_path(workspace, name, false)?;
        let bytes =
            std::fs::read(path).map_err(|e| format!("Не удалось прочитать правила {name}: {e}"))?;
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            continue;
        }
        let mut end = text.len().min(MAX_RULES_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        return Ok(Some(Rules {
            name: name.to_owned(),
            content: text[..end].to_owned(),
            truncated: end < text.len(),
        }));
    }
    Ok(None)
}

impl Rules {
    pub fn prompt(&self) -> String {
        let note = if self.truncated {
            "\n\n[Файл правил обрезан. Полный текст можно прочитать через read_file.]"
        } else {
            ""
        };
        format!(
            "\n\nПравила проекта из файла {}. Следуйте им, если они не противоречат просьбе пользователя:\n\n{}{note}",
            self.name, self.content
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};

    fn workspace(files: &[(&str, &str)]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            create_dir_all(path.parent().unwrap()).unwrap();
            write(path, text).unwrap();
        }
        let ws = dir.path().to_str().unwrap().to_owned();
        (dir, ws)
    }

    #[test]
    fn suggests_by_name_first_and_respects_gitignore() {
        let (_dir, ws) = workspace(&[
            (".gitignore", "secret.txt\n"),
            ("secret.txt", ""),
            ("node_modules/app.js", ""),
            ("app/readme.md", ""),
            ("src/my_app.rs", ""),
            ("src/App.tsx", ""),
            ("docs/Отчёт.md", ""),
        ]);
        assert_eq!(
            suggest_files(&ws, "app").unwrap(),
            ["src/App.tsx", "src/my_app.rs", "app/readme.md"]
        );
        assert_eq!(suggest_files(&ws, "отч").unwrap(), ["docs/Отчёт.md"]);
        assert_eq!(suggest_files(&ws, "src\\app").unwrap(), ["src/App.tsx"]);
        assert!(suggest_files(&ws, "secret").unwrap().is_empty());
        assert_eq!(suggest_files(&ws, "").unwrap()[0], ".gitignore");
    }

    #[test]
    fn attachments_share_one_relative_path() {
        let (dir, ws) = workspace(&[("src/a.rs", "код"), ("img.bin", "\0\u{1}")]);
        let absolute = dir.path().join("src/a.rs");
        for path in ["src/a.rs", "./src/a.rs", absolute.to_str().unwrap()] {
            let file = read_attachment(&ws, path).unwrap();
            assert_eq!(
                (
                    file.path.as_str(),
                    file.name.as_str(),
                    file.content.as_str()
                ),
                ("src/a.rs", "a.rs", "код")
            );
        }
        assert!(read_attachment(&ws, "img.bin").is_err());
        let (other, _) = workspace(&[("x", "чужой")]);
        let outside = other.path().join("x");
        assert!(read_attachment(&ws, outside.to_str().unwrap()).is_err());
    }

    #[test]
    fn rules_prefer_agents_and_skip_empty() {
        let (dir, ws) = workspace(&[("CLAUDE.md", "запасные")]);
        assert_eq!(load_rules(&ws).unwrap().unwrap().name, "CLAUDE.md");
        write(dir.path().join("AGENTS.md"), "\u{feff} \n").unwrap();
        assert_eq!(load_rules(&ws).unwrap().unwrap().name, "CLAUDE.md");
        write(dir.path().join("AGENTS.md"), "\u{feff}Пиши на Rust\n").unwrap();
        let rules = load_rules(&ws).unwrap().unwrap();
        assert_eq!(rules.content, "Пиши на Rust");
        assert!(!rules.truncated && rules.prompt().contains("AGENTS.md"));
        let (_empty, ws) = workspace(&[]);
        assert!(load_rules(&ws).unwrap().is_none());
    }

    #[test]
    fn long_rules_are_cut_on_a_character() {
        let (_dir, ws) = workspace(&[("AGENTS.md", &format!("a{}", "я".repeat(MAX_RULES_BYTES)))]);
        let rules = load_rules(&ws).unwrap().unwrap();
        assert!(rules.truncated);
        assert_eq!(rules.content.len(), MAX_RULES_BYTES - 1);
        assert!(rules.prompt().contains("обрезан"));
    }
}
