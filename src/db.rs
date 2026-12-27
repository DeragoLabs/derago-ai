//! Local conversation history (SQLite via rusqlite, bundled).

use crate::config::data_dir;
use rusqlite::Connection;

#[derive(Clone, serde::Serialize)]
pub struct Convo {
    pub id: i64,
    pub title: String,
    pub folder: String,
    pub pinned: bool,
}

#[derive(Clone, serde::Serialize)]
pub struct Msg {
    pub id: i64,
    pub role: String,
    pub content: String,
}

#[derive(Clone, serde::Serialize)]
pub struct Memory {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub text: String,
    pub enabled: bool,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open() -> rusqlite::Result<Db> {
        let conn = Connection::open(data_dir().join("history.sqlite"))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS conversations (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 title TEXT NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS messages (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 convo_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
                 role TEXT NOT NULL,
                 content TEXT NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS memories (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 text TEXT NOT NULL,
                 enabled INTEGER NOT NULL DEFAULT 1,
                 created_at INTEGER NOT NULL
             );",
        )?;
        // Add the per-conversation project folder (ignored if it already exists).
        let _ = conn.execute(
            "ALTER TABLE conversations ADD COLUMN folder TEXT NOT NULL DEFAULT ''",
            [],
        );
        // Add the pinned flag (ignored if it already exists).
        let _ = conn.execute(
            "ALTER TABLE conversations ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
            [],
        );
        // Memory: name & description columns (ignored if they already exist).
        let _ = conn.execute("ALTER TABLE memories ADD COLUMN name TEXT NOT NULL DEFAULT ''", []);
        let _ = conn.execute("ALTER TABLE memories ADD COLUMN description TEXT NOT NULL DEFAULT ''", []);
        Ok(Db { conn })
    }

    fn now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    pub fn list_convos(&self) -> Vec<Convo> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT id, title, folder, pinned FROM conversations ORDER BY pinned DESC, id DESC")
        {
            let rows = stmt.query_map([], |r| {
                Ok(Convo {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    folder: r.get(2)?,
                    pinned: r.get::<_, i64>(3)? != 0,
                })
            });
            if let Ok(rows) = rows {
                for c in rows.flatten() {
                    out.push(c);
                }
            }
        }
        out
    }

    pub fn create_convo(&self, title: &str, folder: &str) -> i64 {
        let _ = self.conn.execute(
            "INSERT INTO conversations (title, folder, created_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![title, folder, Self::now()],
        );
        self.conn.last_insert_rowid()
    }

    pub fn folder_of(&self, id: i64) -> String {
        self.conn
            .query_row("SELECT folder FROM conversations WHERE id=?1", [id], |r| r.get(0))
            .unwrap_or_default()
    }

    pub fn set_convo_folder(&self, id: i64, folder: &str) {
        let _ = self.conn.execute(
            "UPDATE conversations SET folder=?1 WHERE id=?2",
            rusqlite::params![folder, id],
        );
    }

    pub fn rename_convo(&self, id: i64, title: &str) {
        let _ = self.conn.execute(
            "UPDATE conversations SET title=?1 WHERE id=?2",
            rusqlite::params![title, id],
        );
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) {
        let _ = self.conn.execute(
            "UPDATE conversations SET pinned=?1 WHERE id=?2",
            rusqlite::params![pinned as i64, id],
        );
    }

    pub fn delete_convo(&self, id: i64) {
        let _ = self
            .conn
            .execute("DELETE FROM messages WHERE convo_id=?1", [id]);
        let _ = self
            .conn
            .execute("DELETE FROM conversations WHERE id=?1", [id]);
    }

    pub fn load_messages(&self, convo_id: i64) -> Vec<Msg> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare(
            "SELECT id, role, content FROM messages WHERE convo_id=?1 ORDER BY id ASC",
        ) {
            let rows = stmt.query_map([convo_id], |r| {
                Ok(Msg {
                    id: r.get(0)?,
                    role: r.get(1)?,
                    content: r.get(2)?,
                })
            });
            if let Ok(rows) = rows {
                for m in rows.flatten() {
                    out.push(m);
                }
            }
        }
        out
    }

    pub fn add_message(&self, convo_id: i64, role: &str, content: &str) {
        let _ = self.conn.execute(
            "INSERT INTO messages (convo_id, role, content, created_at) VALUES (?1,?2,?3,?4)",
            rusqlite::params![convo_id, role, content, Self::now()],
        );
    }

    /// Like add_message but returns the new row id (for live UI actions).
    pub fn add_message_id(&self, convo_id: i64, role: &str, content: &str) -> i64 {
        let _ = self.conn.execute(
            "INSERT INTO messages (convo_id, role, content, created_at) VALUES (?1,?2,?3,?4)",
            rusqlite::params![convo_id, role, content, Self::now()],
        );
        self.conn.last_insert_rowid()
    }

    pub fn convo_of(&self, msg_id: i64) -> Option<i64> {
        self.conn
            .query_row("SELECT convo_id FROM messages WHERE id=?1", [msg_id], |r| r.get(0))
            .ok()
    }

    /// Delete a message and everything after it in its conversation.
    pub fn delete_from(&self, msg_id: i64) {
        if let Some(cid) = self.convo_of(msg_id) {
            let _ = self.conn.execute(
                "DELETE FROM messages WHERE convo_id=?1 AND id>=?2",
                rusqlite::params![cid, msg_id],
            );
        }
    }

    /// Delete only the messages after this one (keep it).
    pub fn delete_after(&self, msg_id: i64) {
        if let Some(cid) = self.convo_of(msg_id) {
            let _ = self.conn.execute(
                "DELETE FROM messages WHERE convo_id=?1 AND id>?2",
                rusqlite::params![cid, msg_id],
            );
        }
    }

    pub fn update_message(&self, msg_id: i64, content: &str) {
        let _ = self.conn.execute(
            "UPDATE messages SET content=?1 WHERE id=?2",
            rusqlite::params![content, msg_id],
        );
    }

    /// Drop assistant/tool/context messages produced after the last user turn.
    pub fn delete_trailing_nonuser(&self, convo_id: i64) {
        let _ = self.conn.execute(
            "DELETE FROM messages WHERE convo_id=?1 AND id > \
             (SELECT COALESCE(MAX(id),0) FROM messages WHERE convo_id=?1 AND role='user')",
            [convo_id],
        );
    }

    // ---- memory ----

    pub fn list_memories(&self) -> Vec<Memory> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT id, name, description, text, enabled FROM memories ORDER BY id DESC")
        {
            let rows = stmt.query_map([], |r| {
                Ok(Memory {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    text: r.get(3)?,
                    enabled: r.get::<_, i64>(4)? != 0,
                })
            });
            if let Ok(rows) = rows {
                for m in rows.flatten() {
                    out.push(m);
                }
            }
        }
        out
    }

    pub fn add_memory(&self, name: &str, description: &str, text: &str) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        // Avoid exact duplicates (by content).
        let exists: bool = self
            .conn
            .query_row("SELECT 1 FROM memories WHERE text=?1 LIMIT 1", [t], |_| Ok(true))
            .unwrap_or(false);
        if exists {
            return;
        }
        let _ = self.conn.execute(
            "INSERT INTO memories (name, description, text, enabled, created_at) VALUES (?1, ?2, ?3, 1, ?4)",
            rusqlite::params![name.trim(), description.trim(), t, Self::now()],
        );
    }

    pub fn update_memory(&self, id: i64, name: &str, description: &str, text: &str) {
        let _ = self.conn.execute(
            "UPDATE memories SET name=?1, description=?2, text=?3 WHERE id=?4",
            rusqlite::params![name.trim(), description.trim(), text.trim(), id],
        );
    }

    pub fn delete_memory(&self, id: i64) {
        let _ = self.conn.execute("DELETE FROM memories WHERE id=?1", [id]);
    }

    pub fn set_memory_enabled(&self, id: i64, on: bool) {
        let _ = self.conn.execute(
            "UPDATE memories SET enabled=?1 WHERE id=?2",
            rusqlite::params![on as i64, id],
        );
    }
}
