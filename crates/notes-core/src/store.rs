//! SQLite storage: Loro snapshots and updates, plus a rebuildable index for lists and search.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub struct Store {
    conn: Connection,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteRow {
    pub id: String,
    pub folder_id: String,
    pub title: String,
    pub snippet: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub pinned: bool,
    pub deleted_at: Option<i64>,
    pub has_attachments: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AttachmentRow {
    pub note_id: String,
    pub hash: String,
    pub key: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS docs (
    doc_id TEXT PRIMARY KEY,
    snapshot BLOB,
    version BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS doc_updates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    doc_id TEXT NOT NULL,
    bytes BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS doc_updates_doc ON doc_updates(doc_id);
CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY,
    folder_id TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL DEFAULT '',
    snippet TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0,
    pinned INTEGER NOT NULL DEFAULT 0,
    deleted_at INTEGER
);
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
    id UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TABLE IF NOT EXISTS note_attachments (
    note_id TEXT NOT NULL,
    hash TEXT NOT NULL,
    key TEXT NOT NULL,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    size INTEGER NOT NULL,
    PRIMARY KEY (note_id, hash)
);
CREATE INDEX IF NOT EXISTS note_attachments_hash ON note_attachments(hash);
"#;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    // ---- meta ----

    pub fn meta_get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn meta_set(&self, key: &str, value: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ---- docs ----

    pub fn doc_ids(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT doc_id FROM docs")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn doc_versions(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut stmt = self.conn.prepare("SELECT doc_id, version FROM docs")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn doc_exists(&self, doc_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM docs WHERE doc_id = ?1", [doc_id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// Returns the snapshot (if any) and all updates stored after it.
    pub fn doc_load(&self, doc_id: &str) -> Result<Option<(Option<Vec<u8>>, Vec<Vec<u8>>)>> {
        let snapshot: Option<Option<Vec<u8>>> = self
            .conn
            .query_row("SELECT snapshot FROM docs WHERE doc_id = ?1", [doc_id], |r| r.get(0))
            .optional()?;
        let Some(snapshot) = snapshot else { return Ok(None) };
        let mut stmt = self
            .conn
            .prepare("SELECT bytes FROM doc_updates WHERE doc_id = ?1 ORDER BY id")?;
        let updates = stmt
            .query_map([doc_id], |r| r.get(0))?
            .collect::<Result<Vec<Vec<u8>>, _>>()?;
        Ok(Some((snapshot, updates)))
    }

    pub fn doc_append_update(&self, doc_id: &str, bytes: &[u8], version: &[u8]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO docs(doc_id, snapshot, version) VALUES (?1, NULL, ?2)
             ON CONFLICT(doc_id) DO UPDATE SET version = excluded.version",
            params![doc_id, version],
        )?;
        tx.execute(
            "INSERT INTO doc_updates(doc_id, bytes) VALUES (?1, ?2)",
            params![doc_id, bytes],
        )?;
        let count: usize = tx.query_row(
            "SELECT COUNT(*) FROM doc_updates WHERE doc_id = ?1",
            [doc_id],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(count)
    }

    /// Replaces the stored history of a doc with one snapshot.
    pub fn doc_compact(&self, doc_id: &str, snapshot: &[u8], version: &[u8]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO docs(doc_id, snapshot, version) VALUES (?1, ?2, ?3)
             ON CONFLICT(doc_id) DO UPDATE SET snapshot = excluded.snapshot, version = excluded.version",
            params![doc_id, snapshot, version],
        )?;
        tx.execute("DELETE FROM doc_updates WHERE doc_id = ?1", [doc_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn doc_delete(&self, doc_id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM doc_updates WHERE doc_id = ?1", [doc_id])?;
        self.conn.execute("DELETE FROM docs WHERE doc_id = ?1", [doc_id])?;
        Ok(())
    }

    // ---- index ----

    #[allow(clippy::too_many_arguments)]
    pub fn index_note_content(
        &self,
        id: &str,
        title: &str,
        snippet: &str,
        body: &str,
        attachments: &[AttachmentRow],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO notes(id, title, snippet, body) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, snippet = excluded.snippet, body = excluded.body",
            params![id, title, snippet, body],
        )?;
        tx.execute("DELETE FROM notes_fts WHERE id = ?1", [id])?;
        tx.execute(
            "INSERT INTO notes_fts(id, title, body) VALUES (?1, ?2, ?3)",
            params![id, title, body],
        )?;
        tx.execute("DELETE FROM note_attachments WHERE note_id = ?1", [id])?;
        for a in attachments {
            tx.execute(
                "INSERT OR REPLACE INTO note_attachments(note_id, hash, key, name, mime, size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, a.hash, a.key, a.name, a.mime, a.size as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn index_note_meta(
        &self,
        id: &str,
        folder_id: &str,
        created_at: i64,
        updated_at: i64,
        pinned: bool,
        deleted_at: Option<i64>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO notes(id, folder_id, created_at, updated_at, pinned, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET folder_id = excluded.folder_id,
                created_at = excluded.created_at, updated_at = excluded.updated_at,
                pinned = excluded.pinned, deleted_at = excluded.deleted_at",
            params![id, folder_id, created_at, updated_at, pinned, deleted_at],
        )?;
        Ok(())
    }

    pub fn index_remove_note(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM notes WHERE id = ?1", [id])?;
        self.conn.execute("DELETE FROM notes_fts WHERE id = ?1", [id])?;
        self.conn.execute("DELETE FROM note_attachments WHERE note_id = ?1", [id])?;
        Ok(())
    }

    pub fn list_notes(
        &self,
        folder: Option<&str>,
        query: Option<&str>,
        trash: bool,
    ) -> Result<Vec<NoteRow>> {
        let mut sql = String::from(
            "SELECT n.id, n.folder_id, n.title, n.snippet, n.created_at, n.updated_at, n.pinned, n.deleted_at,
                    EXISTS(SELECT 1 FROM note_attachments a WHERE a.note_id = n.id)
             FROM notes n WHERE ",
        );
        sql.push_str(if trash { "n.deleted_at IS NOT NULL" } else { "n.deleted_at IS NULL" });
        let mut args: Vec<String> = Vec::new();
        if let Some(f) = folder {
            args.push(f.to_string());
            sql.push_str(&format!(" AND n.folder_id = ?{}", args.len()));
        }
        if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
            args.push(fts_query(q));
            sql.push_str(&format!(
                " AND n.id IN (SELECT id FROM notes_fts WHERE notes_fts MATCH ?{})",
                args.len()
            ));
        }
        sql.push_str(" ORDER BY n.pinned DESC, n.updated_at DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |r| {
            Ok(NoteRow {
                id: r.get(0)?,
                folder_id: r.get(1)?,
                title: r.get(2)?,
                snippet: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
                pinned: r.get(6)?,
                deleted_at: r.get(7)?,
                has_attachments: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn attachments_all(&self) -> Result<Vec<AttachmentRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.note_id, a.hash, a.key, a.name, a.mime, a.size FROM note_attachments a
             JOIN notes n ON n.id = a.note_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AttachmentRow {
                note_id: r.get(0)?,
                hash: r.get(1)?,
                key: r.get(2)?,
                name: r.get(3)?,
                mime: r.get(4)?,
                size: r.get::<_, i64>(5)? as u64,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn attachment_referenced(&self, hash: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM note_attachments WHERE hash = ?1 LIMIT 1",
                [hash],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

/// Turns free text into an FTS5 prefix query: every word must match the start of a word.
fn fts_query(q: &str) -> String {
    q.split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_cyrillic_prefix() {
        let s = Store::open_in_memory().unwrap();
        s.index_note_meta("a", "", 1, 1, false, None).unwrap();
        s.index_note_content("a", "Список покупок", "молоко", "Список покупок\nмолоко хлеб", &[])
            .unwrap();
        assert_eq!(s.list_notes(None, Some("мол"), false).unwrap().len(), 1);
        assert_eq!(s.list_notes(None, Some("СПИСОК"), false).unwrap().len(), 1);
        assert_eq!(s.list_notes(None, Some("сыр"), false).unwrap().len(), 0);
    }
}
