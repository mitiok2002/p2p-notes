//! SQLite storage: Loro snapshots and updates, plus a rebuildable index for lists and search.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::{
    index::{normalize_tag, ExtractedCheckItem},
    tasks::{NoteCheckItem, NoteChecklist},
};

pub struct Store {
    conn: Connection,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PdfMatch {
    pub name: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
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
    pub source: String,
    pub has_attachments: bool,
    pub has_pdf: bool,
    pub tags: Vec<String>,
    pub thumb_hash: Option<String>,
    pub thumb_key: Option<String>,
    pub thumb_mime: Option<String>,
    pub pdf_match: Option<PdfMatch>,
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
    deleted_at INTEGER,
    is_checklist INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT ''
);
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
    id UNINDEXED, title, body, pdf_text, tokenize = 'unicode61 remove_diacritics 2'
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
CREATE TABLE IF NOT EXISTS attachment_text (
    hash TEXT PRIMARY KEY,
    text TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS note_tags (
    note_id TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (note_id, tag)
);
CREATE INDEX IF NOT EXISTS note_tags_tag ON note_tags(tag);
CREATE TABLE IF NOT EXISTS note_explicit_tags (
    note_id TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (note_id, tag)
);
CREATE TABLE IF NOT EXISTS note_inline_tags (
    note_id TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (note_id, tag)
);
CREATE TABLE IF NOT EXISTS note_suppressed_tags (
    note_id TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (note_id, tag)
);
CREATE TABLE IF NOT EXISTS note_tasks (
    note_id TEXT NOT NULL,
    item_idx INTEGER NOT NULL,
    text TEXT NOT NULL,
    checked INTEGER NOT NULL,
    due TEXT,
    PRIMARY KEY (note_id, item_idx)
);
CREATE TABLE IF NOT EXISTS vault_packets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    doc_id TEXT NOT NULL,
    data BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS vault_packets_doc ON vault_packets(doc_id);
"#;

impl Store {
    /// Opens the database. With a key it is a SQLCipher database; an existing unencrypted
    /// database at `path` is encrypted in place first.
    pub fn open(path: &Path, key: Option<&[u8; 32]>) -> Result<Self> {
        if let Some(key) = key {
            if path.exists() && is_plaintext(path) {
                encrypt_existing(path, key).context("encrypt existing database")?;
            }
        }
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        if let Some(key) = key {
            apply_key(&conn, key)?;
        }
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
            .context("the database key does not match")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(SCHEMA)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn has_column(&self, table: &str, col: &str) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?;
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(cols.iter().any(|c| c == col))
    }

    fn migrate(&self) -> Result<()> {
        if !self.has_column("notes", "is_checklist")? {
            self.conn
                .execute("ALTER TABLE notes ADD COLUMN is_checklist INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("notes", "source")? {
            if let Err(err) = self
                .conn
                .execute("ALTER TABLE notes ADD COLUMN source TEXT NOT NULL DEFAULT ''", [])
            {
                if !err.to_string().to_ascii_lowercase().contains("duplicate column") {
                    return Err(err.into());
                }
            }
        }
        if !self.has_column("notes_fts", "pdf_text")? {
            self.conn.execute_batch(
                "DROP TABLE notes_fts;
                 CREATE VIRTUAL TABLE notes_fts USING fts5(
                     id UNINDEXED, title, body, pdf_text, tokenize = 'unicode61 remove_diacritics 2'
                 );
                 INSERT INTO notes_fts(id, title, body, pdf_text)
                 SELECT n.id, n.title, n.body,
                        COALESCE((SELECT group_concat(at.text, ' ')
                                  FROM note_attachments na
                                  JOIN attachment_text at ON at.hash = na.hash
                                  WHERE na.note_id = n.id), '')
                 FROM notes n;",
            )?;
        }
        Ok(())
    }

    // ---- vault packets (ciphertext only) ----

    pub fn vpacket_doc_ids(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT doc_id FROM vault_packets")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn vpackets(&self, doc_id: &str) -> Result<Vec<(i64, Vec<u8>)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, data FROM vault_packets WHERE doc_id = ?1 ORDER BY id")?;
        let rows = stmt.query_map([doc_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn vpackets_all(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut stmt = self.conn.prepare("SELECT doc_id, data FROM vault_packets ORDER BY id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn vpacket_add(&self, doc_id: &str, data: &[u8]) -> Result<()> {
        self.conn
            .execute("INSERT INTO vault_packets(doc_id, data) VALUES (?1, ?2)", params![doc_id, data])?;
        Ok(())
    }

    /// Replaces some packets of a document with one (compaction), atomically.
    pub fn vpackets_replace(&self, doc_id: &str, remove: &[i64], add: &[u8]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for id in remove {
            tx.execute("DELETE FROM vault_packets WHERE id = ?1", [id])?;
        }
        tx.execute("INSERT INTO vault_packets(doc_id, data) VALUES (?1, ?2)", params![doc_id, add])?;
        tx.commit()?;
        Ok(())
    }

    pub fn vpackets_delete_doc(&self, doc_id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM vault_packets WHERE doc_id = ?1", [doc_id])?;
        Ok(())
    }

    /// Every document with its full history, for backups: (doc_id, snapshot, updates).
    pub fn docs_all(&self) -> Result<Vec<(String, Option<Vec<u8>>, Vec<Vec<u8>>)>> {
        let mut out = Vec::new();
        for id in self.doc_ids()? {
            if let Some((snap, updates)) = self.doc_load(&id)? {
                out.push((id, snap, updates));
            }
        }
        Ok(out)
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

    // ---- attachment text ----

    pub fn attachment_text_get(&self, hash: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT text FROM attachment_text WHERE hash = ?1", [hash], |r| r.get(0))
            .optional()?)
    }

    pub fn attachment_text_set(&self, hash: &str, text: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO attachment_text(hash, text) VALUES (?1, ?2)
             ON CONFLICT(hash) DO UPDATE SET text = excluded.text",
            params![hash, text],
        )?;
        Ok(())
    }

    pub fn attachment_text_delete(&self, hash: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM attachment_text WHERE hash = ?1", [hash])?;
        Ok(())
    }

    pub fn notes_with_attachment(&self, hash: &str) -> Result<Vec<AttachmentRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT note_id, hash, key, name, mime, size FROM note_attachments WHERE hash = ?1",
        )?;
        let rows = stmt.query_map([hash], |r| {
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

    pub fn rebuild_note_fts(&self, note_id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::rebuild_note_fts_tx(&tx, note_id)?;
        tx.commit()?;
        Ok(())
    }

    fn rebuild_note_fts_tx(conn: &Connection, note_id: &str) -> Result<()> {
        let row: Option<(String, String)> = conn
            .query_row("SELECT title, body FROM notes WHERE id = ?1", [note_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        conn.execute("DELETE FROM notes_fts WHERE id = ?1", [note_id])?;
        if let Some((title, body)) = row {
            let pdf_text: String = conn.query_row(
                "SELECT COALESCE(group_concat(at.text, ' '), '')
                 FROM note_attachments na
                 JOIN attachment_text at ON at.hash = na.hash
                 WHERE na.note_id = ?1",
                [note_id],
                |r| r.get(0),
            )?;
            conn.execute(
                "INSERT INTO notes_fts(id, title, body, pdf_text) VALUES (?1, ?2, ?3, ?4)",
                params![note_id, title, body, pdf_text],
            )?;
        }
        Ok(())
    }

    fn sync_note_tags_tx(conn: &Connection, note_id: &str) -> Result<()> {
        conn.execute("DELETE FROM note_tags WHERE note_id = ?1", [note_id])?;
        conn.execute(
            "INSERT OR IGNORE INTO note_tags(note_id, tag)
             SELECT note_id, tag FROM (
                 SELECT note_id, tag FROM note_explicit_tags WHERE note_id = ?1
                 UNION
                 SELECT note_id, tag FROM note_inline_tags WHERE note_id = ?1
             )
             WHERE tag NOT IN (SELECT tag FROM note_suppressed_tags WHERE note_id = ?1)",
            [note_id],
        )?;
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
        source: &str,
        attachments: &[AttachmentRow],
        inline_tags: &[String],
        checklist: &[ExtractedCheckItem],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO notes(id, title, snippet, body, source) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, snippet = excluded.snippet, body = excluded.body, source = excluded.source",
            params![id, title, snippet, body, source],
        )?;
        tx.execute("DELETE FROM note_attachments WHERE note_id = ?1", [id])?;
        for a in attachments {
            tx.execute(
                "INSERT OR REPLACE INTO note_attachments(note_id, hash, key, name, mime, size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, a.hash, a.key, a.name, a.mime, a.size as i64],
            )?;
        }
        tx.execute("DELETE FROM note_inline_tags WHERE note_id = ?1", [id])?;
        for t in inline_tags {
            let norm = normalize_tag(t);
            if !norm.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO note_inline_tags(note_id, tag) VALUES (?1, ?2)",
                    params![id, norm],
                )?;
            }
        }
        Self::sync_note_tags_tx(&tx, id)?;

        tx.execute("DELETE FROM note_tasks WHERE note_id = ?1", [id])?;
        for item in checklist {
            tx.execute(
                "INSERT INTO note_tasks(note_id, item_idx, text, checked, due)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    item.item_idx as i64,
                    item.text,
                    if item.checked { 1i64 } else { 0i64 },
                    item.due
                ],
            )?;
        }

        Self::rebuild_note_fts_tx(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn index_note_meta(
        &self,
        id: &str,
        folder_id: &str,
        created_at: i64,
        updated_at: i64,
        pinned: bool,
        deleted_at: Option<i64>,
        is_checklist: bool,
        explicit_tags: &[String],
        suppressed_tags: &[String],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO notes(id, folder_id, created_at, updated_at, pinned, deleted_at, is_checklist)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET folder_id = excluded.folder_id,
                created_at = excluded.created_at, updated_at = excluded.updated_at,
                pinned = excluded.pinned, deleted_at = excluded.deleted_at,
                is_checklist = excluded.is_checklist",
            params![
                id,
                folder_id,
                created_at,
                updated_at,
                pinned,
                deleted_at,
                if is_checklist { 1i64 } else { 0i64 }
            ],
        )?;
        tx.execute("DELETE FROM note_explicit_tags WHERE note_id = ?1", [id])?;
        for t in explicit_tags {
            let norm = normalize_tag(t);
            if !norm.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO note_explicit_tags(note_id, tag) VALUES (?1, ?2)",
                    params![id, norm],
                )?;
            }
        }
        tx.execute("DELETE FROM note_suppressed_tags WHERE note_id = ?1", [id])?;
        for t in suppressed_tags {
            let norm = normalize_tag(t);
            if !norm.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO note_suppressed_tags(note_id, tag) VALUES (?1, ?2)",
                    params![id, norm],
                )?;
            }
        }
        Self::sync_note_tags_tx(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_note_updated_at(&self, id: &str, updated_at: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE notes SET updated_at = ?1 WHERE id = ?2",
            params![updated_at, id],
        )?;
        Ok(())
    }

    pub fn index_remove_note(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM notes WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM notes_fts WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM note_attachments WHERE note_id = ?1", [id])?;
        tx.execute("DELETE FROM note_tags WHERE note_id = ?1", [id])?;
        tx.execute("DELETE FROM note_explicit_tags WHERE note_id = ?1", [id])?;
        tx.execute("DELETE FROM note_inline_tags WHERE note_id = ?1", [id])?;
        tx.execute("DELETE FROM note_suppressed_tags WHERE note_id = ?1", [id])?;
        tx.execute("DELETE FROM note_tasks WHERE note_id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_tags(&self) -> Result<Vec<TagCount>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.tag, COUNT(*) AS cnt
             FROM note_tags t
             JOIN notes n ON n.id = t.note_id
             WHERE n.deleted_at IS NULL
             GROUP BY t.tag
             ORDER BY cnt DESC, t.tag ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagCount {
                tag: r.get(0)?,
                count: r.get::<_, i64>(1)? as usize,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn list_notes(
        &self,
        folders: Option<&[String]>,
        query: Option<&str>,
        trash: bool,
        tag: Option<&str>,
    ) -> Result<Vec<NoteRow>> {
        if let Some(f) = folders {
            if f.is_empty() {
                return Ok(Vec::new());
            }
        }

        let mut sql = String::from(
            "SELECT n.id, n.folder_id, n.title, n.snippet, n.created_at, n.updated_at, n.pinned, n.deleted_at, n.source,
                    EXISTS(SELECT 1 FROM note_attachments a WHERE a.note_id = n.id)
             FROM notes n WHERE ",
        );
        sql.push_str(if trash {
            "n.deleted_at IS NOT NULL"
        } else {
            "n.deleted_at IS NULL"
        });
        let mut args: Vec<String> = Vec::new();
        if let Some(folder_ids) = folders {
            let placeholders: Vec<String> = folder_ids
                .iter()
                .map(|fid| {
                    args.push(fid.clone());
                    format!("?{}", args.len())
                })
                .collect();
            sql.push_str(&format!(" AND n.folder_id IN ({})", placeholders.join(", ")));
        }
        if let Some(t) = tag.map(normalize_tag).filter(|t| !t.is_empty()) {
            args.push(t);
            sql.push_str(&format!(
                " AND n.id IN (SELECT note_id FROM note_tags WHERE tag = ?{})",
                args.len()
            ));
        }
        let search_tokens = query
            .map(query_tokens)
            .filter(|t| !t.is_empty());
        if let Some(tokens) = &search_tokens {
            let fts = tokens
                .iter()
                .map(|w| format!("\"{w}\"*"))
                .collect::<Vec<_>>()
                .join(" ");
            args.push(fts);
            sql.push_str(&format!(
                " AND n.id IN (SELECT id FROM notes_fts WHERE notes_fts MATCH ?{})",
                args.len()
            ));
        }
        sql.push_str(" ORDER BY n.pinned DESC, n.updated_at DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let base_rows: Vec<(String, String, String, String, i64, i64, bool, Option<i64>, String, bool)> = stmt
            .query_map(rusqlite::params_from_iter(args.iter()), |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            })?
            .collect::<Result<_, _>>()?;

        let mut tag_stmt = self
            .conn
            .prepare("SELECT tag FROM note_tags WHERE note_id = ?1 ORDER BY tag ASC")?;
        let mut att_stmt = self.conn.prepare(
            "SELECT a.hash, a.key, a.name, a.mime, at.text
             FROM note_attachments a
             LEFT JOIN attachment_text at ON at.hash = a.hash
             WHERE a.note_id = ?1
             ORDER BY a.rowid ASC",
        )?;

        let mut out = Vec::with_capacity(base_rows.len());
        for (id, folder_id, title, snippet, created_at, updated_at, pinned, deleted_at, source, has_attachments) in base_rows {
            let tags: Vec<String> = tag_stmt
                .query_map([&id], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let atts: Vec<(String, String, String, String, Option<String>)> = att_stmt
                .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect::<Result<_, _>>()?;

            let mut has_pdf = false;
            let mut thumb_hash = None;
            let mut thumb_key = None;
            let mut thumb_mime = None;
            let mut pdf_match = None;

            for (hash, key, name, mime, pdf_text) in atts {
                let mime_lower = mime.to_ascii_lowercase();
                if thumb_hash.is_none() && mime_lower.starts_with("image/") {
                    thumb_hash = Some(hash.clone());
                    thumb_key = Some(key.clone());
                    thumb_mime = Some(mime.clone());
                }
                if is_pdf_attachment(&mime, &name) {
                    has_pdf = true;
                    if pdf_match.is_none() {
                        if let (Some(tokens), Some(text)) = (&search_tokens, pdf_text.as_deref()) {
                            if let Some(excerpt) = build_pdf_excerpt(text, tokens) {
                                pdf_match = Some(PdfMatch { name, excerpt });
                            }
                        }
                    }
                }
            }

            out.push(NoteRow {
                id,
                folder_id,
                title,
                snippet,
                created_at,
                updated_at,
                pinned,
                deleted_at,
                source,
                has_attachments,
                has_pdf,
                tags,
                thumb_hash,
                thumb_key,
                thumb_mime,
                pdf_match,
            });
        }
        Ok(out)
    }

    pub fn list_note_checklists(&self) -> Result<Vec<NoteChecklist>> {
        let mut stmt = self.conn.prepare(
            "SELECT n.id, n.title, n.folder_id, n.updated_at, t.item_idx, t.text, t.checked, t.due
             FROM notes n
             LEFT JOIN note_tasks t ON t.note_id = n.id
             WHERE n.deleted_at IS NULL
               AND (n.is_checklist = 1 OR t.note_id IS NOT NULL)
             ORDER BY n.id ASC, t.item_idx ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;

        let mut map: HashMap<String, NoteChecklist> = HashMap::new();
        for r in rows {
            let (note_id, note_title, folder_id, updated_at, item_idx, text, checked, due) = r?;
            let entry = map.entry(note_id.clone()).or_insert_with(|| NoteChecklist {
                note_id,
                note_title,
                folder_id,
                updated_at,
                items: Vec::new(),
            });
            if let (Some(idx), Some(text), Some(checked)) = (item_idx, text, checked) {
                entry.items.push(NoteCheckItem {
                    item_idx: idx as usize,
                    text,
                    checked: checked != 0,
                    due,
                });
            }
        }
        let mut out: Vec<NoteChecklist> = map.into_values().collect();
        out.sort_by(|a, b| {
            let a_done = !a.items.is_empty() && a.items.iter().all(|i| i.checked);
            let b_done = !b.items.is_empty() && b.items.iter().all(|i| i.checked);
            a_done
                .cmp(&b_done)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.note_id.cmp(&b.note_id))
        });
        Ok(out)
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

pub fn is_pdf_attachment(mime: &str, name: &str) -> bool {
    mime.eq_ignore_ascii_case("application/pdf") || name.to_ascii_lowercase().ends_with(".pdf")
}

fn query_tokens(q: &str) -> Vec<String> {
    q.split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(|c| c.to_lowercase())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

pub(crate) fn build_pdf_excerpt(text: &str, tokens: &[String]) -> Option<String> {
    if text.is_empty() || tokens.is_empty() {
        return None;
    }
    let mut match_byte: Option<usize> = None;
    let mut fallback_byte: Option<usize> = None;

    for (byte_start, word) in word_spans(text) {
        let lower_alnum: String = word
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect();
        if lower_alnum.is_empty() {
            continue;
        }
        if tokens.iter().any(|t| lower_alnum.starts_with(t.as_str())) {
            match_byte = Some(byte_start);
            break;
        }
        if fallback_byte.is_none() && tokens.iter().any(|t| lower_alnum.contains(t.as_str())) {
            fallback_byte = Some(byte_start);
        }
    }

    let target_byte = match_byte.or(fallback_byte)?;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let target_char_idx = chars
        .binary_search_by_key(&target_byte, |(b, _)| *b)
        .unwrap_or_else(|i| i.min(chars.len().saturating_sub(1)));

    let start_char = target_char_idx.saturating_sub(25);
    let end_char = (start_char + 80).min(chars.len());
    let start_byte = chars[start_char].0;
    let end_byte = if end_char < chars.len() {
        chars[end_char].0
    } else {
        text.len()
    };

    let slice = text[start_byte..end_byte].trim();
    let mut out = String::new();
    if start_char > 0 {
        out.push('…');
    }
    out.push_str(slice);
    if end_char < chars.len() {
        out.push('…');
    }
    Some(out)
}

fn word_spans(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut i = 0;
    let bytes = text.as_bytes();
    std::iter::from_fn(move || {
        while i < bytes.len() {
            let ch = text[i..].chars().next()?;
            if !ch.is_whitespace() {
                break;
            }
            i += ch.len_utf8();
        }
        if i >= bytes.len() {
            return None;
        }
        let start = i;
        while i < bytes.len() {
            let ch = text[i..].chars().next()?;
            if ch.is_whitespace() {
                break;
            }
            i += ch.len_utf8();
        }
        Some((start, &text[start..i]))
    })
}

fn key_pragma(key: &[u8; 32]) -> String {
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    format!("\"x'{hex}'\"")
}

fn apply_key(conn: &Connection, key: &[u8; 32]) -> Result<()> {
    conn.execute_batch(&format!("PRAGMA key = {};", key_pragma(key)))?;
    Ok(())
}

/// True when the file is a readable SQLite database without a key.
fn is_plaintext(path: &Path) -> bool {
    std::fs::read(path)
        .map(|b| b.starts_with(b"SQLite format 3\0"))
        .unwrap_or(false)
}

/// Rewrites an unencrypted database as a SQLCipher one under `key`.
fn encrypt_existing(path: &Path, key: &[u8; 32]) -> Result<()> {
    let tmp = path.with_extension("enc-tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "wal_checkpoint", "TRUNCATE")?;
        conn.execute_batch(&format!(
            "ATTACH DATABASE '{}' AS enc KEY {}; SELECT sqlcipher_export('enc'); DETACH DATABASE enc;",
            tmp.display().to_string().replace('\'', "''"),
            key_pragma(key)
        ))?;
    }
    for ext in ["db-wal", "db-shm"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plaintext_database_is_encrypted_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("notes.db");
        {
            let s = Store::open(&p, None).unwrap();
            s.meta_set("x", b"secret value").unwrap();
        }
        let key = [7u8; 32];
        {
            let s = Store::open(&p, Some(&key)).unwrap();
            assert_eq!(s.meta_get("x").unwrap().unwrap(), b"secret value");
        }
        let raw = std::fs::read(&p).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3"));
        assert!(!raw.windows(12).any(|w| w == b"secret value"));
        assert!(Store::open(&p, Some(&[8u8; 32])).is_err());
        assert!(Store::open(&p, None).is_err());
    }

    #[test]
    fn search_finds_cyrillic_prefix() {
        let s = Store::open_in_memory().unwrap();
        s.index_note_meta("a", "", 1, 1, false, None, false, &[], &[]).unwrap();
        s.index_note_content(
            "a",
            "Список покупок",
            "молоко",
            "Список покупок\nмолоко хлеб",
            "",
            &[],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(s.list_notes(None, Some("мол"), false, None).unwrap().len(), 1);
        assert_eq!(s.list_notes(None, Some("СПИСОК"), false, None).unwrap().len(), 1);
        assert_eq!(s.list_notes(None, Some("сыр"), false, None).unwrap().len(), 0);
    }

    #[test]
    fn migrates_v01_fts_and_notes_schema() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("legacy.db");
        {
            let conn = Connection::open(&p).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
                 CREATE TABLE docs (doc_id TEXT PRIMARY KEY, snapshot BLOB, version BLOB NOT NULL);
                 CREATE TABLE doc_updates (id INTEGER PRIMARY KEY AUTOINCREMENT, doc_id TEXT NOT NULL, bytes BLOB NOT NULL);
                 CREATE TABLE notes (
                     id TEXT PRIMARY KEY, folder_id TEXT NOT NULL DEFAULT '',
                     title TEXT NOT NULL DEFAULT '', snippet TEXT NOT NULL DEFAULT '',
                     body TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL DEFAULT 0,
                     updated_at INTEGER NOT NULL DEFAULT 0, pinned INTEGER NOT NULL DEFAULT 0,
                     deleted_at INTEGER
                 );
                 CREATE VIRTUAL TABLE notes_fts USING fts5(id UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2');
                 CREATE TABLE note_attachments (note_id TEXT NOT NULL, hash TEXT NOT NULL, key TEXT NOT NULL, name TEXT NOT NULL, mime TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY (note_id, hash));
                 CREATE TABLE vault_packets (id INTEGER PRIMARY KEY AUTOINCREMENT, doc_id TEXT NOT NULL, data BLOB NOT NULL);
                 INSERT INTO notes(id, title, body) VALUES ('n1', 'Legacy', 'Old body');
                 INSERT INTO notes_fts(id, title, body) VALUES ('n1', 'Legacy', 'Old body');",
            )
            .unwrap();
        }
        let s = Store::open(&p, None).unwrap();
        assert!(s.has_column("notes", "is_checklist").unwrap());
        assert!(s.has_column("notes", "source").unwrap());
        assert!(s.has_column("notes_fts", "pdf_text").unwrap());
        let rows = s.list_notes(None, Some("Legacy"), false, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Legacy");
        assert_eq!(rows[0].source, "");
    }
}
