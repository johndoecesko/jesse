//! Откат правок одной задачи. Задача — это сообщение пользователя и все правки после него.
//! Правки, сделанные человеком после Jesse, сохраняются трёхсторонним слиянием.

use serde::Serialize;
use similar::{capture_diff_slices, Algorithm, DiffOp, DiffTag};

use crate::db::{Database, FileChange};
use crate::tools::fs::{prepare_replacement, read_current};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFile {
    pub path: String,
    pub created: bool,
    pub reverted: bool,
}

/// Изменения одной задачи без содержимого файлов.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskChanges {
    pub task_id: String,
    pub files: Vec<TaskFile>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileDiff {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub path: String,
    /// Причина, по которой файл оставлен без изменений.
    pub error: Option<String>,
}

pub fn list(db: &Database, chat_id: &str) -> Result<Vec<TaskChanges>, String> {
    let mut tasks: Vec<TaskChanges> = Vec::new();
    for change in db.list_file_changes(chat_id)? {
        if tasks.last().is_none_or(|t| t.task_id != change.task_id) {
            tasks.push(TaskChanges {
                task_id: change.task_id,
                files: Vec::new(),
            });
        }
        let files = &mut tasks.last_mut().expect("задача добавлена выше").files;
        match files.iter_mut().find(|f| f.path == change.path) {
            Some(file) => file.reverted &= change.reverted,
            None => files.push(TaskFile {
                path: change.path,
                created: change.created,
                reverted: change.reverted,
            }),
        }
    }
    Ok(tasks)
}

pub fn diff(db: &Database, task_id: &str, path: &str) -> Result<FileDiff, String> {
    let changes: Vec<_> = db
        .task_changes(task_id)?
        .into_iter()
        .filter(|c| c.path == path)
        .collect();
    let (Some(first), Some(last)) = (changes.first(), changes.last()) else {
        return Err("Правка не найдена.".into());
    };
    Ok(FileDiff {
        before: first.before.clone().unwrap_or_default(),
        after: last.after.clone(),
    })
}

/// Отменяет правки по файлам. Конфликт в одном файле не мешает вернуть остальные.
pub fn undo(db: &Database, task_id: &str) -> Result<Vec<UndoResult>, String> {
    let mut groups: Vec<Vec<FileChange>> = Vec::new();
    for change in db.task_changes(task_id)? {
        if change.reverted {
            continue;
        }
        match groups
            .iter_mut()
            .find(|g| g[0].path == change.path && g[0].workspace == change.workspace)
        {
            Some(group) => group.push(change),
            None => groups.push(vec![change]),
        }
    }
    let mut results = Vec::new();
    for group in groups {
        let error = match undo_file(&group) {
            Ok(()) => {
                db.mark_reverted(&group.iter().map(|c| c.id).collect::<Vec<_>>())?;
                None
            }
            Err(error) => Some(error),
        };
        results.push(UndoResult {
            path: group[0].path.clone(),
            error,
        });
    }
    Ok(results)
}

fn undo_file(changes: &[FileChange]) -> Result<(), String> {
    let first = &changes[0];
    let current = read_current(&first.workspace, &first.path)?;
    let mut content = current.clone();
    for change in changes.iter().rev() {
        content = step_back(content, change)?;
    }
    if content == current {
        return Ok(());
    }
    prepare_replacement(&first.workspace, &first.path, current, content)?.apply()?;
    Ok(())
}

fn step_back(current: Option<String>, change: &FileChange) -> Result<Option<String>, String> {
    // Вторая проверка: программа могла закрыться между записью в журнал и записью файла.
    if current.as_ref() == Some(&change.after) || current == change.before {
        return Ok(change.before.clone());
    }
    match (current, &change.before) {
        (None, _) => Err("Файл удалён или перемещён после правки Jesse.".into()),
        (Some(_), None) => Err(
            "Jesse создал этот файл, а вы его изменили. Удалите его сами, если он не нужен.".into(),
        ),
        (Some(current), Some(before)) => revert_lines(&change.after, before, &current)
            .map(Some)
            .ok_or_else(|| {
                "Вы изменили те же или соседние строки, что и Jesse. Файл оставлен как есть.".into()
            }),
    }
}

/// Отменяет переход `before` → `after` в тексте `current`, где есть правки человека.
/// Трогает только строки, которые остались такими, какими их записал Jesse, вместе с
/// соседними строками. Иначе возвращает `None`: лучше отказаться, чем потерять чужую правку.
fn revert_lines(after: &str, before: &str, current: &str) -> Option<String> {
    let lines = |text| str::split_inclusive(text, '\n').collect::<Vec<_>>();
    let (after, before, current) = (lines(after), lines(before), lines(current));
    let kept: Vec<(usize, usize, usize)> = capture_diff_slices(Algorithm::Myers, &after, &current)
        .into_iter()
        .filter_map(|op| match op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => Some((old_index, new_index, len)),
            _ => None,
        })
        .collect();
    let mut result = String::new();
    let mut copied = 0;
    for op in capture_diff_slices(Algorithm::Myers, &after, &before) {
        if op.tag() == DiffTag::Equal {
            continue;
        }
        let edit = op.old_range();
        let (start, position, _) = *kept.iter().find(|(start, position, len)| {
            let end = start + len;
            let left = edit.start > *start || (edit.start == 0 && *start == 0 && *position == 0);
            let right = edit.end < end
                || (edit.end == after.len() && edit.end == end && position + len == current.len());
            left && right
        })?;
        let from = position + edit.start - start;
        result.extend(current[copied..from].iter().copied());
        result.extend(before[op.new_range()].iter().copied());
        copied = from + edit.len();
    }
    result.extend(current[copied..].iter().copied());
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::fs::prepare_change;
    use std::fs::{read_to_string, remove_file, write};

    struct Setup {
        dir: tempfile::TempDir,
        db: Database,
        chat: String,
        task: String,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Database::open(&dir.path().join("data/jesse.db")).unwrap();
            let chat = db.create_chat(None, None).unwrap().id;
            let task = db
                .add_message(&chat, "user", "задача", None, None, None)
                .unwrap()
                .id;
            Self {
                dir,
                db,
                chat,
                task,
            }
        }

        fn ws(&self) -> &str {
            self.dir.path().to_str().unwrap()
        }

        fn edit(&self, path: &str, old: Option<&str>, new: &str) {
            let change = prepare_change(self.ws(), path, old, new).unwrap();
            self.db
                .add_file_change(&self.chat, &self.task, self.ws(), &change)
                .unwrap();
            change.apply().unwrap();
        }

        fn read(&self, path: &str) -> String {
            read_to_string(self.dir.path().join(path)).unwrap()
        }

        fn write(&self, path: &str, text: &str) {
            write(self.dir.path().join(path), text).unwrap();
        }

        fn undo(&self) -> Vec<UndoResult> {
            undo(&self.db, &self.task).unwrap()
        }
    }

    const TEXT: &str = "раз\r\nдва\r\nтри\r\nчетыре\r\nпять\r\nшесть\r\nсемь";

    #[test]
    fn restores_edited_and_removes_created_files() {
        let s = Setup::new();
        s.write("a", TEXT);
        s.edit("a", Some("раз"), "один");
        s.edit("./a", Some("семь"), "7");
        s.edit("new", None, "новый");
        let tasks = list(&s.db, &s.chat).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].files.len(), 2);
        assert!(!tasks[0].files[0].created && tasks[0].files[1].created);
        let shown = diff(&s.db, &s.task, "a").unwrap();
        assert_eq!(shown.before, TEXT);
        assert_eq!(shown.after, s.read("a"));

        assert!(s.undo().iter().all(|r| r.error.is_none()));
        assert_eq!(s.read("a"), TEXT);
        assert!(!s.dir.path().join("new").exists());
        assert!(list(&s.db, &s.chat).unwrap()[0]
            .files
            .iter()
            .all(|f| f.reverted));
        assert!(s.undo().is_empty());
    }

    #[test]
    fn keeps_manual_edits_between_and_after_steps() {
        let s = Setup::new();
        s.write("a", TEXT);
        s.edit("a", Some("раз"), "один");
        s.write("a", &s.read("a").replace("четыре", "моё"));
        s.edit("a", Some("семь"), "7");
        s.write("a", &s.read("a").replace("пять", "тоже моё"));
        assert_eq!(s.undo()[0].error, None);
        assert_eq!(
            s.read("a"),
            TEXT.replace("четыре", "моё").replace("пять", "тоже моё")
        );
    }

    #[test]
    fn repeated_lines_are_not_confused() {
        // Jesse добавил одну из одинаковых строк, человек изменил другую.
        let before = "a\nx\nx\nx\nx\nb\n";
        let after = "a\nx\nx\nx\nx\nx\nb\n";
        let current = "a\nмоё\nx\nx\nx\nx\nb\n";
        if let Some(text) = revert_lines(after, before, current) {
            assert_eq!(text, "a\nмоё\nx\nx\nx\nb\n");
        }
        assert_eq!(revert_lines("a\nb", "a\n", "a\nb!"), None);
        assert_eq!(revert_lines("", "a\n", "моё\n"), None);
    }

    #[test]
    fn conflicts_leave_the_file_but_not_the_others() {
        let s = Setup::new();
        for name in ["same", "gone", "ok"] {
            s.write(name, TEXT);
            s.edit(name, Some("четыре"), "4");
        }
        s.edit("new", None, "новый");
        s.write("same", &s.read("same").replace("4", "моё"));
        s.write("new", "мой текст");
        remove_file(s.dir.path().join("gone")).unwrap();
        let failed: Vec<_> = s.undo().into_iter().map(|r| r.error.is_some()).collect();
        assert_eq!(failed, [true, true, false, true]);
        assert_eq!(s.read("same"), TEXT.replace("четыре", "моё"));
        assert_eq!(s.read("new"), "мой текст");
        assert_eq!(s.read("ok"), TEXT);
        // После возврата строки человеком оставшийся файл можно откатить.
        s.write("same", &TEXT.replace("четыре", "4"));
        assert_eq!(s.undo()[0].error, None);
        assert_eq!(s.read("same"), TEXT);
    }

    #[test]
    fn journal_entry_without_write_is_harmless() {
        let s = Setup::new();
        s.write("a", TEXT);
        let change = prepare_change(s.ws(), "a", Some("раз"), "1").unwrap();
        s.db.add_file_change(&s.chat, &s.task, s.ws(), &change)
            .unwrap();
        assert_eq!(s.undo()[0].error, None);
        assert_eq!(s.read("a"), TEXT);
    }

    #[test]
    fn deleting_a_chat_deletes_its_journal() {
        let s = Setup::new();
        s.edit("new", None, "текст");
        s.db.delete_chat(&s.chat).unwrap();
        assert!(s.db.task_changes(&s.task).unwrap().is_empty());
    }
}
