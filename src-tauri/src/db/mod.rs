use crate::context::{Options, Usage};
use crate::images::Image;
use crate::secrets;
use crate::tools::fs::Change;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProfile {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    /// Ключ сохранён, но эта учётная запись Windows не может его расшифровать.
    pub key_error: bool,
    pub model: String,
    #[serde(default)]
    pub options: Options,
    pub is_active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInput {
    pub id: Option<String>,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    #[serde(default)]
    pub options: Options,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub workspace_path: Option<String>,
    pub profile_id: Option<String>,
    pub usage: Usage,
    pub compact_before: usize,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    pub id: String,
    pub chat_id: String,
    pub role: String,
    pub content: String,
    pub tool_calls_json: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub created_at: String,
    /// Номера изображений. Само содержимое интерфейс запрашивает отдельно.
    pub image_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub mcp_config: String,
    pub shell: String,
    pub auto_approve_reads: bool,
    pub system_prompt: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            mcp_config: "{\n  \"mcpServers\": {}\n}".to_string(),
            shell: "powershell".to_string(),
            auto_approve_reads: true,
            system_prompt: "Ты — Jesse, опытный локальный AI-напарник для разработки и системного администрирования на Windows 11. Отвечай на русском языке, кратко и по делу. Используй доступные инструменты для чтения и правки файлов в рабочей папке, запуска команд в терминале и вызова MCP-инструментов.".to_string(),
        }
    }
}

/// Правка файла, сделанная Jesse.
#[derive(Debug, Clone)]
pub struct FileChange {
    pub id: i64,
    pub workspace: String,
    pub path: String,
    pub before: Option<String>,
    pub after: String,
    pub reverted: bool,
}

/// То же без содержимого, для списка в интерфейсе.
#[derive(Debug, Clone)]
pub struct FileChangeSummary {
    pub task_id: String,
    pub path: String,
    pub created: bool,
    pub reverted: bool,
}

/// Шифрует ключи прежних версий. Меняются либо все записи, либо ни одной.
fn protect_saved_keys(conn: &Connection) -> Result<(), String> {
    let keys: Vec<(String, String)> = conn
        .prepare("SELECT id, api_key FROM profiles WHERE api_key <> ''")
        .and_then(|mut stmt| {
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut changed = false;
    for (id, key) in keys {
        if secrets::is_protected(&key) {
            continue;
        }
        let stored = secrets::protect(&key)?;
        changed |= stored != key;
        tx.execute(
            "UPDATE profiles SET api_key = ?1 WHERE id = ?2",
            params![stored, id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    if changed {
        // Старые копии ключей могли остаться в свободных страницах файла.
        conn.execute_batch("VACUUM").map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn profile_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelProfile> {
    // Один нечитаемый ключ не должен скрывать остальные профили.
    let key = secrets::reveal(&row.get::<_, String>(4)?);
    Ok(ModelProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        protocol: row.get(2)?,
        base_url: row.get(3)?,
        key_error: key.is_err(),
        api_key: key.unwrap_or_default(),
        model: row.get(5)?,
        is_active: row.get::<_, i64>(6)? != 0,
        created_at: row.get(7)?,
        options: from_json(row, 8)?,
    })
}

fn image_from_row(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<Image> {
    Ok(Image {
        media_type: row.get(first)?,
        data: row.get(first + 1)?,
        width: row.get(first + 2)?,
        height: row.get(first + 3)?,
    })
}

fn from_json<T: serde::de::DeserializeOwned + Default>(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    let Some(value) = row.get::<_, Option<String>>(index)? else {
        return Ok(T::default());
    };
    serde_json::from_str(&value).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку данных: {e}"))?;
        }
        let conn =
            Connection::open(db_path).map_err(|e| format!("Не удалось открыть SQLite: {e}"))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            PRAGMA foreign_keys = ON;
            PRAGMA secure_delete = ON;

            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                protocol TEXT NOT NULL,
                base_url TEXT NOT NULL,
                api_key TEXT NOT NULL DEFAULT '',
                model TEXT NOT NULL,
                is_active INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chats (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                workspace_path TEXT,
                profile_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                chat_id TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                tool_calls_json TEXT,
                tool_call_id TEXT,
                tool_name TEXT,
                created_at TEXT NOT NULL,
                FOREIGN KEY (chat_id) REFERENCES chats(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS images (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                message_id TEXT NOT NULL,
                media_type TEXT NOT NULL,
                data TEXT NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                FOREIGN KEY (message_id) REFERENCES messages(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS images_message ON images(message_id);

            CREATE TABLE IF NOT EXISTS file_changes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                chat_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                message_id TEXT,
                workspace TEXT NOT NULL,
                path TEXT NOT NULL,
                before TEXT,
                after TEXT NOT NULL,
                reverted INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (chat_id) REFERENCES chats(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS file_changes_chat ON file_changes(chat_id);
            CREATE INDEX IF NOT EXISTS file_changes_task ON file_changes(task_id);

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| format!("Ошибка инициализации схемы SQLite: {e}"))?;
        for (table, name, column) in [
            ("profiles", "options", "TEXT NOT NULL DEFAULT '{}'"),
            ("chats", "usage", "TEXT"),
            ("chats", "compact_before", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            if !conn
                .query_row::<bool, _, _>(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
                    params![table, name],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?
            {
                conn.execute(
                    &format!("ALTER TABLE {table} ADD COLUMN {name} {column}"),
                    [],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        // Если шифрование не сработало, ключи остаются прежними, и Jesse запускается как обычно.
        if let Err(error) = protect_saved_keys(&conn) {
            eprintln!("API-ключи не зашифрованы: {error}");
        }
        Ok(())
    }

    pub fn list_profiles(&self) -> Result<Vec<ModelProfile>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, protocol, base_url, api_key, model, is_active, created_at, options
                 FROM profiles ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], profile_from_row)
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_active_profile(&self) -> Result<Option<ModelProfile>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, protocol, base_url, api_key, model, is_active, created_at, options
                 FROM profiles WHERE is_active = 1 LIMIT 1",
            )
            .map_err(|e| e.to_string())?;

        stmt.query_row([], profile_from_row)
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn get_profile_by_id(&self, id: &str) -> Result<Option<ModelProfile>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, protocol, base_url, api_key, model, is_active, created_at, options
                 FROM profiles WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;

        stmt.query_row(params![id], profile_from_row)
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn save_profile(&self, input: ProfileInput) -> Result<ModelProfile, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        input.options.validate()?;
        let options = serde_json::to_string(&input.options).map_err(|e| e.to_string())?;
        let trimmed_url = input.base_url.trim().trim_end_matches('/').to_string();

        let mut stored_key = secrets::protect(input.api_key.trim())?;
        if let Some(existing_id) = input.id.filter(|s| !s.is_empty()) {
            if stored_key.is_empty() {
                // Нечитаемый ключ форма показывает пустым. Не стираем его без замены.
                let old: String = conn
                    .query_row(
                        "SELECT api_key FROM profiles WHERE id = ?1",
                        params![existing_id],
                        |row| row.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                if secrets::reveal(&old).is_err() {
                    stored_key = old;
                }
            }
            conn.execute(
                "UPDATE profiles SET name = ?1, protocol = ?2, base_url = ?3, api_key = ?4, model = ?5, options = ?7 WHERE id = ?6",
                params![
                    input.name.trim(),
                    input.protocol,
                    trimmed_url,
                    stored_key,
                    input.model.trim(),
                    existing_id, options
                ],
            )
            .map_err(|e| e.to_string())?;
            drop(conn);
            return self
                .get_profile_by_id(&existing_id)?
                .ok_or_else(|| "Профиль не найден после обновления".to_string());
        }

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let is_active = if count == 0 { 1 } else { 0 };
        let id = Uuid::new_v4().to_string();

        conn.execute(
            "INSERT INTO profiles (id, name, protocol, base_url, api_key, model, is_active, created_at, options)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                input.name.trim(),
                input.protocol,
                trimmed_url,
                stored_key,
                input.model.trim(),
                is_active,
                now, options
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(ModelProfile {
            id,
            name: input.name.trim().to_string(),
            protocol: input.protocol,
            base_url: trimmed_url,
            api_key: input.api_key.trim().to_string(),
            key_error: false,
            model: input.model.trim().to_string(),
            is_active: is_active != 0,
            options: input.options,
            created_at: now,
        })
    }

    pub fn set_active_profile(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("UPDATE profiles SET is_active = 0", [])
            .map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE profiles SET is_active = 1 WHERE id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_profile(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM profiles WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        // Ensure at least one profile remains active if any exist
        let active_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM profiles WHERE is_active = 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if active_count == 0 {
            conn.execute(
                "UPDATE profiles SET is_active = 1 WHERE id = (SELECT id FROM profiles ORDER BY created_at ASC LIMIT 1)",
                [],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn list_chats(&self) -> Result<Vec<ChatSummary>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, workspace_path, profile_id, created_at, updated_at, usage, compact_before
                 FROM chats ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                Ok(ChatSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    workspace_path: row.get(2)?,
                    profile_id: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                    usage: from_json(row, 6)?,
                    compact_before: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_chat(&self, id: &str) -> Result<Option<ChatSummary>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, workspace_path, profile_id, created_at, updated_at, usage, compact_before
                 FROM chats WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_row(params![id], |row| {
            Ok(ChatSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                workspace_path: row.get(2)?,
                profile_id: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
                usage: from_json(row, 6)?,
                compact_before: row.get(7)?,
            })
        })
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn create_chat(
        &self,
        title: Option<String>,
        workspace_path: Option<String>,
    ) -> Result<ChatSummary, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let chat_title = title.unwrap_or_else(|| "Новый чат".to_string());

        conn.execute(
            "INSERT INTO chats (id, title, workspace_path, profile_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5)",
            params![id, chat_title, workspace_path, now, now],
        )
        .map_err(|e| e.to_string())?;

        Ok(ChatSummary {
            id,
            title: chat_title,
            workspace_path,
            profile_id: None,
            usage: Usage::default(),
            compact_before: 0,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn save_usage(&self, id: &str, usage: &Usage) -> Result<(), String> {
        let data = serde_json::to_string(usage).map_err(|e| e.to_string())?;
        self.conn
            .lock()
            .map_err(|e| e.to_string())?
            .execute("UPDATE chats SET usage=?1 WHERE id=?2", params![data, id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn compact(&self, id: &str, reset: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("UPDATE chats SET compact_before=CASE WHEN ?1 THEN 0 ELSE (SELECT count(*) FROM messages WHERE chat_id=?2) END WHERE id=?2",params![reset,id]).map_err(|e|e.to_string())?;
        Ok(())
    }

    pub fn delete_chat(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM chats WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_chat_workspace(
        &self,
        id: &str,
        workspace_path: Option<String>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE chats SET workspace_path = ?1, updated_at = ?2 WHERE id = ?3",
            params![workspace_path, now, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_chat_title_if_default(&self, id: &str, new_title: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE chats SET title = ?1, updated_at = ?2 WHERE id = ?3 AND title = 'Новый чат'",
            params![new_title, now, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_chat_messages(&self, chat_id: &str) -> Result<Vec<StoredMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut image_ids: HashMap<String, Vec<i64>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT i.message_id, i.id FROM images i
                     JOIN messages m ON m.id = i.message_id
                     WHERE m.chat_id = ?1 ORDER BY i.id",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![chat_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| e.to_string())?;
            for row in rows {
                let (message, id): (String, i64) = row.map_err(|e| e.to_string())?;
                image_ids.entry(message).or_default().push(id);
            }
        }
        let mut stmt = conn
            .prepare(
                "SELECT id, chat_id, role, content, tool_calls_json, tool_call_id, tool_name, created_at
                 FROM messages WHERE chat_id = ?1 ORDER BY created_at ASC, rowid ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![chat_id], |row| {
                let id: String = row.get(0)?;
                Ok(StoredMessage {
                    image_ids: image_ids.remove(&id).unwrap_or_default(),
                    id,
                    chat_id: row.get(1)?,
                    role: row.get(2)?,
                    content: row.get(3)?,
                    tool_calls_json: row.get(4)?,
                    tool_call_id: row.get(5)?,
                    tool_name: row.get(6)?,
                    created_at: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn add_message(
        &self,
        chat_id: &str,
        role: &str,
        content: &str,
        tool_calls_json: Option<&str>,
        tool_call_id: Option<&str>,
        tool_name: Option<&str>,
    ) -> Result<StoredMessage, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO messages (id, chat_id, role, content, tool_calls_json, tool_call_id, tool_name, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, chat_id, role, content, tool_calls_json, tool_call_id, tool_name, now],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "UPDATE chats SET updated_at = ?1 WHERE id = ?2",
            params![now, chat_id],
        )
        .map_err(|e| e.to_string())?;

        Ok(StoredMessage {
            id,
            chat_id: chat_id.to_string(),
            role: role.to_string(),
            content: content.to_string(),
            tool_calls_json: tool_calls_json.map(|s| s.to_string()),
            tool_call_id: tool_call_id.map(|s| s.to_string()),
            tool_name: tool_name.map(|s| s.to_string()),
            created_at: now,
            image_ids: Vec::new(),
        })
    }

    pub fn add_images(&self, message_id: &str, images: &[Image]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for image in images {
            tx.execute(
                "INSERT INTO images (message_id, media_type, data, width, height)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    message_id,
                    image.media_type,
                    image.data,
                    image.width,
                    image.height
                ],
            )
            .map_err(|e| format!("Не удалось сохранить изображение: {e}"))?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn get_image(&self, id: i64) -> Result<Image, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT media_type, data, width, height FROM images WHERE id = ?1",
            params![id],
            |row| image_from_row(row, 0),
        )
        .map_err(|e| format!("Изображение не найдено: {e}"))
    }

    /// Изображения чата по номерам сообщений.
    pub fn chat_images(&self, chat_id: &str) -> Result<HashMap<String, Vec<Image>>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT i.message_id, i.media_type, i.data, i.width, i.height FROM images i
                 JOIN messages m ON m.id = i.message_id
                 WHERE m.chat_id = ?1 ORDER BY i.id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![chat_id], |row| {
                Ok((row.get::<_, String>(0)?, image_from_row(row, 1)?))
            })
            .map_err(|e| e.to_string())?;
        let mut images: HashMap<String, Vec<Image>> = HashMap::new();
        for row in rows {
            let (message, image) = row.map_err(|e| e.to_string())?;
            images.entry(message).or_default().push(image);
        }
        Ok(images)
    }

    /// Записывает правку до изменения файла, чтобы сбой не оставил её без возможности отката.
    pub fn add_file_change(
        &self,
        chat_id: &str,
        task_id: &str,
        workspace: &str,
        change: &Change,
    ) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO file_changes (chat_id, task_id, workspace, path, before, after)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                chat_id,
                task_id,
                workspace,
                change.path,
                change.original,
                change.updated
            ],
        )
        .map_err(|e| format!("Не удалось сохранить данные для отката: {e}"))?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_file_change(&self, id: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM file_changes WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Связывает правку с ответом инструмента, чтобы модель узнала об откате.
    pub fn link_file_change(&self, id: i64, message_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE file_changes SET message_id = ?1 WHERE id = ?2",
            params![message_id, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_file_changes(&self, chat_id: &str) -> Result<Vec<FileChangeSummary>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT task_id, path, before IS NULL, reverted
                 FROM file_changes WHERE chat_id = ?1 ORDER BY id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![chat_id], |row| {
                Ok(FileChangeSummary {
                    task_id: row.get(0)?,
                    path: row.get(1)?,
                    created: row.get(2)?,
                    reverted: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    pub fn task_changes(&self, task_id: &str) -> Result<Vec<FileChange>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, workspace, path, before, after, reverted
                 FROM file_changes WHERE task_id = ?1 ORDER BY id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![task_id], |row| {
                Ok(FileChange {
                    id: row.get(0)?,
                    workspace: row.get(1)?,
                    path: row.get(2)?,
                    before: row.get(3)?,
                    after: row.get(4)?,
                    reverted: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    pub fn mark_reverted(&self, ids: &[i64]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for id in ids {
            tx.execute(
                "UPDATE file_changes SET reverted = 1 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Ответы инструментов, правки которых пользователь откатил.
    pub fn reverted_messages(&self, chat_id: &str) -> Result<HashSet<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT message_id FROM file_changes
                 WHERE chat_id = ?1 AND reverted = 1 AND message_id IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![chat_id], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    pub fn get_settings(&self) -> Result<AppSettings, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut settings = AppSettings::default();
        let mut stmt = conn
            .prepare("SELECT key, value FROM settings")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;

        for row in rows {
            let (k, v) = row.map_err(|e| e.to_string())?;
            match k.as_str() {
                "theme" => settings.theme = v,
                "mcp_config" => settings.mcp_config = v,
                "shell" => settings.shell = v,
                "auto_approve_reads" => settings.auto_approve_reads = v == "true",
                "system_prompt" => settings.system_prompt = v,
                _ => {}
            }
        }
        Ok(settings)
    }

    pub fn get_value(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn set_value(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_value(&self, key: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM settings WHERE key = ?1", params![key])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let pairs = [
            ("theme", settings.theme.as_str()),
            ("mcp_config", settings.mcp_config.as_str()),
            ("shell", settings.shell.as_str()),
            (
                "auto_approve_reads",
                if settings.auto_approve_reads {
                    "true"
                } else {
                    "false"
                },
            ),
            ("system_prompt", settings.system_prompt.as_str()),
        ];

        for (k, v) in pairs {
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[test]
fn migrate_and_reopen_legacy_profile_and_chat() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE profiles(id TEXT PRIMARY KEY, name TEXT, protocol TEXT, base_url TEXT, api_key TEXT,model TEXT,is_active INTEGER,created_at TEXT);
    INSERT INTO profiles VALUES('id','test','anthropic','localhost','','test',1,'now');
    CREATE TABLE chats(id TEXT PRIMARY KEY,title TEXT,workspace_path TEXT,profile_id TEXT,created_at TEXT,updated_at TEXT);
    INSERT INTO chats VALUES('chat','title',NULL,NULL,'now','now');").unwrap();
    drop(conn);
    let db = Database::open(&path).unwrap();
    let profile = db.get_active_profile().unwrap().unwrap();
    assert_eq!(profile.options.window, 32768);
    assert_eq!(db.list_chats().unwrap()[0].usage.requests, 0);
    let mut input: ProfileInput =
        serde_json::from_value(serde_json::to_value(profile).unwrap()).unwrap();
    input.options.window = 64000;
    db.save_profile(input.clone()).unwrap();
    input.id = None;
    db.save_profile(input).unwrap();
    db.add_message("chat", "user", "Привет", None, None, None)
        .unwrap();
    db.compact("chat", false).unwrap();
    db.save_usage(
        "chat",
        &Usage {
            input: 123,
            ..Default::default()
        },
    )
    .unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    assert!(db
        .list_profiles()
        .unwrap()
        .iter()
        .all(|p| p.options.window == 64000));
    let chat = db.get_chat("chat").unwrap().unwrap();
    assert_eq!(chat.usage.input, 123);
    assert_eq!(chat.compact_before, 1);
    db.compact("chat", true).unwrap();
    assert_eq!(db.list_chats().unwrap()[0].compact_before, 0);
    assert_eq!(db.get_chat_messages("chat").unwrap()[0].content, "Привет");
}

#[test]
fn images_follow_their_message() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("jesse.db")).unwrap();
    let chat = db.create_chat(None, None).unwrap().id;
    let message = db
        .add_message(&chat, "user", "", None, None, None)
        .unwrap()
        .id;
    let image = |data: &str| Image {
        media_type: "image/png".into(),
        data: data.into(),
        width: 1,
        height: 2,
    };
    db.add_images(&message, &[image("a"), image("b")]).unwrap();
    let ids = db.get_chat_messages(&chat).unwrap()[0].image_ids.clone();
    assert_eq!(ids.len(), 2);
    assert_eq!(db.get_image(ids[1]).unwrap(), image("b"));
    assert_eq!(
        db.chat_images(&chat).unwrap()[&message],
        [image("a"), image("b")]
    );
    db.delete_chat(&chat).unwrap();
    assert!(db.get_image(ids[0]).is_err());
}

#[test]
fn saved_keys_are_encrypted_without_loss() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("jesse.db");
    let input = |id: Option<String>, name: &str, key: &str| ProfileInput {
        id,
        name: name.into(),
        protocol: "anthropic".into(),
        base_url: "x".into(),
        api_key: key.into(),
        model: "m".into(),
        options: Options::default(),
    };
    let db = Database::open(&path).unwrap();
    for name in ["a", "b", "local"] {
        db.save_profile(input(None, name, "")).unwrap();
    }
    // Состояние базы прежней версии: ключи записаны открытым текстом.
    db.conn
        .lock()
        .unwrap()
        .execute_batch("UPDATE profiles SET api_key = 'sk-secret-' || name WHERE name <> 'local'")
        .unwrap();
    drop(db);
    let contains = |text: &str| {
        let bytes = std::fs::read(&path).unwrap();
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    };
    assert!(contains("sk-secret"));

    for _ in 0..2 {
        let db = Database::open(&path).unwrap();
        let profiles = db.list_profiles().unwrap();
        let keys: Vec<_> = profiles.iter().map(|p| p.api_key.as_str()).collect();
        assert_eq!(keys, ["sk-secret-a", "sk-secret-b", ""]);
        assert!(profiles.iter().all(|p| !p.key_error));
        drop(db);
        assert!(!contains("sk-secret"));
    }

    let db = Database::open(&path).unwrap();
    let id = db.list_profiles().unwrap()[0].id.clone();
    db.save_profile(input(Some(id.clone()), "a", " sk-secret-new "))
        .unwrap();
    assert_eq!(db.list_profiles().unwrap()[0].api_key, "sk-secret-new");
    assert!(!contains("sk-secret"));

    // Ключ другой учётной записи: профиль виден, запись не стирается пустым полем.
    let raw = |db: &Database| -> String {
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT api_key FROM profiles WHERE id = ?1", [&id], |r| {
                r.get(0)
            })
            .unwrap()
    };
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE profiles SET api_key = 'dpapi:AAAA' WHERE id = ?1",
            [&id],
        )
        .unwrap();
    assert!(db.get_profile_by_id(&id).unwrap().unwrap().key_error);
    assert!(
        db.save_profile(input(Some(id.clone()), "a", ""))
            .unwrap()
            .key_error
    );
    assert_eq!(raw(&db), "dpapi:AAAA");
    let fixed = db
        .save_profile(input(Some(id.clone()), "a", "sk-2"))
        .unwrap();
    assert!(!fixed.key_error && fixed.api_key == "sk-2" && raw(&db) != "sk-2");
}
