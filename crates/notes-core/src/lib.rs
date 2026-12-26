//! Notes P2P core: notes as Loro documents, a SQLite index, encrypted attachments and
//! direct device-to-device sync over iroh. No platform code lives here.

pub mod backup;
pub mod bitwarden;
pub mod blobs;
pub mod crypto;
pub mod index;
pub mod pdf;
pub mod store;
pub mod sync;
pub mod tasks;
pub mod vault;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{anyhow, bail, Context, Result};
use loro::{ExportMode, LoroDoc, LoroMap, LoroValue, ValueOrContainer, VersionVector};
use serde::Serialize;
use tokio::sync::broadcast;

pub use blobs::{BlobRef, BlobStore};
pub use store::{AttachmentRow, NoteRow, PdfMatch, TagCount};
pub use tasks::{NoteCheckItem, NoteChecklist, QuickTask, TASKS_DOC};
pub use vault::{VaultStatus, VAULT_DOC};

pub const CATALOG: &str = "catalog";
pub const GROUP: &str = "group";
const NOTE_PREFIX: &str = "note:";
const COMPACT_AFTER: usize = 200;
/// Attachments up to this size are fetched from peers automatically.
pub const AUTO_FETCH_MAX: u64 = 5 * 1024 * 1024;
/// Notes stay in the trash this long before their content is erased locally.
pub const TRASH_TTL_MS: i64 = 30 * 24 * 3600 * 1000;

pub fn note_doc_id(note_id: &str) -> String {
    format!("{NOTE_PREFIX}{note_id}")
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Events for the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A note document changed because of a peer. `data` is a Loro update for the open editor.
    NoteUpdated { id: String, data: Vec<u8> },
    /// The list of notes or folders changed.
    NotesChanged,
    /// Paired devices or their online state changed.
    DevicesChanged,
    /// An attachment finished downloading.
    BlobReady { hash: String },
    /// A vault note changed because of a peer; `data` is a decrypted Loro update for the editor.
    VaultNoteUpdated { id: String, data: Vec<u8> },
    /// The list of vault notes changed (or the vault was opened).
    VaultChanged,
    /// The vault was locked (by the user, a timeout or another trigger).
    VaultLocked,
    /// Quick tasks or note checklists changed.
    TasksChanged,
}

/// Who produced an update: the UI / this core, or a connected peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Local,
    Peer(iroh::EndpointId),
    /// Restored from a backup: not a fresh edit, but sent to every peer.
    Import,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub parent_id: String,
    pub created_at: i64,
    pub color: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub added_at: i64,
    pub is_self: bool,
    pub online: bool,
}

pub struct Config {
    pub data_dir: PathBuf,
    pub device_name: String,
    /// Use iroh's public discovery and relays. Tests turn this off.
    pub public_network: bool,
    /// SQLCipher key for the local database (from the Keychain / Keystore). `None` keeps the
    /// database unencrypted (tests, CLI).
    pub db_key: Option<[u8; 32]>,
}

#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

pub(crate) struct Inner {
    store: Mutex<store::Store>,
    docs: Mutex<HashMap<String, LoroDoc>>,
    blobs: BlobStore,
    events: broadcast::Sender<Event>,
    secret: iroh::SecretKey,
    device_name: String,
    data_dir: PathBuf,
    last_touch: Mutex<HashMap<String, i64>>,
    wanted_blobs: Mutex<HashSet<String>>,
    sync: OnceLock<sync::SyncHandle>,
    vault: Mutex<Option<vault::OpenVault>>,
    vault_timeout: Mutex<std::time::Duration>,
}

impl Core {
    /// Opens (or creates) the local store. Call [`Core::start_sync`] afterwards to go online.
    pub fn open(cfg: &Config) -> Result<Self> {
        std::fs::create_dir_all(&cfg.data_dir)?;
        let store = store::Store::open(&cfg.data_dir.join("notes.db"), cfg.db_key.as_ref())?;
        let secret = match store.meta_get("device_secret")? {
            Some(b) if b.len() == 32 => iroh::SecretKey::from_bytes(&b.try_into().unwrap()),
            _ => {
                let s = iroh::SecretKey::generate();
                store.meta_set("device_secret", &s.to_bytes())?;
                s
            }
        };
        let blobs = BlobStore::new(cfg.data_dir.join("blobs"))?;
        let (events, _) = broadcast::channel(1024);
        let core = Core {
            inner: Arc::new(Inner {
                store: Mutex::new(store),
                docs: Mutex::new(HashMap::new()),
                blobs,
                events,
                secret,
                device_name: cfg.device_name.clone(),
                data_dir: cfg.data_dir.clone(),
                last_touch: Mutex::new(HashMap::new()),
                wanted_blobs: Mutex::new(HashSet::new()),
                sync: OnceLock::new(),
                vault: Mutex::new(None),
                vault_timeout: Mutex::new(vault::DEFAULT_AUTOLOCK),
            }),
        };
        core.load_autolock();
        core.ensure_self_device()?;
        core.reindex_v02_if_needed()?;
        core.purge_old_trash()?;
        Ok(core)
    }

    fn reindex_v02_if_needed(&self) -> Result<()> {
        if self.inner.store.lock().unwrap().meta_get("v02_reindexed_2")?.is_some() {
            return Ok(());
        }
        let doc_ids = self.inner.store.lock().unwrap().doc_ids()?;
        for doc_id in doc_ids {
            if let Some(note_id) = doc_id.strip_prefix(NOTE_PREFIX) {
                if let Ok(doc) = self.doc(&doc_id) {
                    let c = index::extract(note_id, &doc);
                    for a in &c.attachments {
                        if store::is_pdf_attachment(&a.mime, &a.name) {
                            let _ = self.ensure_pdf_text_cached(a);
                        }
                    }
                    self.inner.store.lock().unwrap().index_note_content(
                        note_id,
                        &c.title,
                        &c.snippet,
                        &c.body,
                        &c.source,
                        &c.attachments,
                        &c.inline_tags,
                        &c.checklist,
                    )?;
                }
            }
        }
        self.reindex_catalog()?;
        self.inner.store.lock().unwrap().meta_set("v02_reindexed_2", b"1")?;
        Ok(())
    }

    pub async fn start_sync(&self, public_network: bool) -> Result<()> {
        let handle = sync::start(self.clone(), public_network).await?;
        let _ = self.inner.sync.set(handle);
        let weak = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                let Some(inner) = weak.upgrade() else { break };
                Core { inner }.vault_autolock_check();
            }
        });
        Ok(())
    }

    pub async fn shutdown(&self) {
        if let Some(s) = self.inner.sync.get() {
            s.shutdown().await;
        }
    }

    /// This device's network address (diagnostics and tests).
    pub fn sync_addr(&self) -> Option<iroh::EndpointAddr> {
        self.inner.sync.get().map(|s| s.addr())
    }

    /// Tells the endpoint where a device can be reached, bypassing public discovery.
    pub fn add_peer_addr(&self, addr: iroh::EndpointAddr) {
        if let Some(s) = self.inner.sync.get() {
            s.add_peer_addr(addr);
        }
    }

    pub async fn network_changed(&self) {
        if let Some(s) = self.inner.sync.get() {
            s.network_changed().await;
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.inner.events.subscribe()
    }

    pub fn device_id(&self) -> iroh::EndpointId {
        self.inner.secret.public()
    }

    pub(crate) fn secret(&self) -> iroh::SecretKey {
        self.inner.secret.clone()
    }

    pub fn device_name(&self) -> String {
        self.devices()
            .ok()
            .and_then(|d| d.into_iter().find(|d| d.is_self).map(|d| d.name))
            .unwrap_or_else(|| self.inner.device_name.clone())
    }

    pub fn blobs(&self) -> &BlobStore {
        &self.inner.blobs
    }

    pub fn data_dir(&self) -> &PathBuf {
        &self.inner.data_dir
    }

    pub(crate) fn emit(&self, e: Event) {
        let _ = self.inner.events.send(e);
    }

    // ------------------------------------------------------------------ documents

    /// Returns the live document, loading it from disk when needed.
    pub(crate) fn doc(&self, doc_id: &str) -> Result<LoroDoc> {
        if let Some(d) = self.inner.docs.lock().unwrap().get(doc_id) {
            return Ok(d.clone());
        }
        let loaded = self.inner.store.lock().unwrap().doc_load(doc_id)?;
        let doc = LoroDoc::new();
        if let Some((snapshot, updates)) = loaded {
            if let Some(s) = snapshot {
                doc.import(&s).with_context(|| format!("import snapshot of {doc_id}"))?;
            }
            if !updates.is_empty() {
                doc.import_batch(&updates).with_context(|| format!("import updates of {doc_id}"))?;
            }
        }
        let mut docs = self.inner.docs.lock().unwrap();
        Ok(docs.entry(doc_id.to_string()).or_insert(doc).clone())
    }

    pub(crate) fn local_versions(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut v = self.inner.store.lock().unwrap().doc_versions()?;
        v.extend(self.vault_versions()?);
        Ok(v)
    }

    /// Imports an update from the UI or from a peer. Returns true when it brought anything new.
    pub fn apply_update(&self, doc_id: &str, bytes: &[u8], origin: Origin) -> Result<bool> {
        validate_doc_id(doc_id)?;
        if vault::is_vault_doc(doc_id) {
            return self.vault_receive(doc_id, bytes, origin);
        }
        let doc = self.doc(doc_id)?;
        let before = doc.oplog_vv();
        let status = doc.import(bytes).with_context(|| format!("import into {doc_id}"))?;
        let after = doc.oplog_vv();
        let changed = after != before;
        if !changed && status.pending.is_none() {
            return Ok(false);
        }
        self.persist(doc_id, &doc, bytes)?;
        if changed {
            self.after_change(doc_id, &doc, bytes, origin)?;
        }
        Ok(changed)
    }

    /// Runs a local edit on a document and records it.
    pub(crate) fn edit<T>(&self, doc_id: &str, f: impl FnOnce(&LoroDoc) -> Result<T>) -> Result<T> {
        let (out, _) = self.edit_with_bytes(doc_id, f)?;
        Ok(out)
    }

    pub(crate) fn edit_with_bytes<T>(
        &self,
        doc_id: &str,
        f: impl FnOnce(&LoroDoc) -> Result<T>,
    ) -> Result<(T, Option<Vec<u8>>)> {
        let doc = self.doc(doc_id)?;
        let before = doc.oplog_vv();
        let out = f(&doc)?;
        doc.commit();
        let exported = if doc.oplog_vv() != before {
            let bytes = doc.export(ExportMode::updates(&before))?;
            self.persist(doc_id, &doc, &bytes)?;
            self.after_change(doc_id, &doc, &bytes, Origin::Local)?;
            Some(bytes)
        } else {
            None
        };
        Ok((out, exported))
    }

    fn persist(&self, doc_id: &str, doc: &LoroDoc, bytes: &[u8]) -> Result<()> {
        let vv = doc.oplog_vv().encode();
        let store = self.inner.store.lock().unwrap();
        let count = store.doc_append_update(doc_id, bytes, &vv)?;
        if count > COMPACT_AFTER {
            let snap = doc.export(ExportMode::Snapshot)?;
            store.doc_compact(doc_id, &snap, &vv)?;
        }
        Ok(())
    }

    fn ensure_pdf_text_cached(&self, att: &AttachmentRow) -> Option<String> {
        if let Ok(Some(cached)) = self.inner.store.lock().unwrap().attachment_text_get(&att.hash) {
            return Some(cached);
        }
        if !self.inner.blobs.has(&att.hash) {
            return None;
        }
        let plain = self.inner.blobs.get(&att.hash, &att.key).ok()?;
        let text = pdf::extract_text(&plain);
        let _ = self.inner.store.lock().unwrap().attachment_text_set(&att.hash, &text);
        Some(text)
    }

    fn after_change(&self, doc_id: &str, doc: &LoroDoc, bytes: &[u8], origin: Origin) -> Result<()> {
        if doc_id == CATALOG {
            self.reindex_catalog()?;
            self.emit(Event::NotesChanged);
        } else if doc_id == TASKS_DOC {
            self.emit(Event::TasksChanged);
        } else if doc_id == VAULT_DOC {
            self.vault_meta_changed()?;
        } else if doc_id == GROUP {
            self.emit(Event::DevicesChanged);
            if let Some(s) = self.inner.sync.get() {
                s.trust_changed();
            }
        } else if let Some(note_id) = doc_id.strip_prefix(NOTE_PREFIX) {
            if self.is_note_purged(note_id) {
                let _ = self.erase_note_locally(note_id, Vec::new());
                return Ok(());
            }
            let c = index::extract(note_id, doc);
            for a in &c.attachments {
                if store::is_pdf_attachment(&a.mime, &a.name) {
                    let _ = self.ensure_pdf_text_cached(a);
                }
            }
            let had_tasks = self
                .inner
                .store
                .lock()
                .unwrap()
                .list_note_checklists()
                .map(|lists| lists.iter().any(|l| l.note_id == note_id))
                .unwrap_or(false);
            self.inner.store.lock().unwrap().index_note_content(
                note_id,
                &c.title,
                &c.snippet,
                &c.body,
                &c.source,
                &c.attachments,
                &c.inline_tags,
                &c.checklist,
            )?;
            match origin {
                Origin::Local => self.touch_note(note_id)?,
                Origin::Peer(_) => self.emit(Event::NoteUpdated {
                    id: note_id.to_string(),
                    data: bytes.to_vec(),
                }),
                Origin::Import => {}
            }
            self.emit(Event::NotesChanged);
            if !c.checklist.is_empty() || had_tasks {
                self.emit(Event::TasksChanged);
            }
            if !c.attachments.is_empty() {
                self.request_missing_blobs();
            }
        }
        if let Some(s) = self.inner.sync.get() {
            let except = match origin {
                Origin::Peer(p) => Some(p),
                Origin::Local | Origin::Import => None,
            };
            s.broadcast(doc_id, bytes, except);
        }
        Ok(())
    }

    // ------------------------------------------------------------------ catalog / notes

    fn catalog_notes(doc: &LoroDoc) -> LoroMap {
        doc.get_map("notes")
    }

    fn is_note_purged(&self, note_id: &str) -> bool {
        let Ok(doc) = self.doc(CATALOG) else {
            return false;
        };
        let Ok(entry) = Self::note_entry(&doc, note_id) else {
            return false;
        };
        matches!(
            entry.get("purged"),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        )
    }

    fn reindex_catalog(&self) -> Result<()> {
        let doc = self.doc(CATALOG)?;
        let value = Self::catalog_notes(&doc).get_deep_value();
        let LoroValue::Map(notes) = value else { return Ok(()) };
        let mut purged_ids = Vec::new();
        let store = self.inner.store.lock().unwrap();
        for (id, v) in notes.iter() {
            let LoroValue::Map(m) = v else { continue };
            let i = |k: &str| match m.get(k) {
                Some(LoroValue::I64(n)) => Some(*n),
                Some(LoroValue::Double(n)) => Some(*n as i64),
                _ => None,
            };
            let folder = match m.get("folder") {
                Some(LoroValue::String(s)) => s.to_string(),
                _ => String::new(),
            };
            let pinned = matches!(m.get("pinned"), Some(LoroValue::Bool(true)));
            let is_checklist = matches!(m.get("is_checklist"), Some(LoroValue::Bool(true)));
            if matches!(m.get("purged"), Some(LoroValue::Bool(true))) {
                store.index_remove_note(id)?;
                purged_ids.push(id.to_string());
                continue;
            }
            let mut explicit_tags = Vec::new();
            let mut suppressed_tags = Vec::new();
            if let Some(LoroValue::Map(tm)) = m.get("tags") {
                for (k, tv) in tm.iter() {
                    let norm = index::normalize_tag(k);
                    if norm.is_empty() {
                        continue;
                    }
                    match tv {
                        LoroValue::Bool(true) => explicit_tags.push(norm),
                        LoroValue::Bool(false) => suppressed_tags.push(norm),
                        _ => {}
                    }
                }
            }
            store.index_note_meta(
                id,
                &folder,
                i("created_at").unwrap_or(0),
                i("updated_at").unwrap_or(0),
                pinned,
                i("deleted_at"),
                is_checklist,
                &explicit_tags,
                &suppressed_tags,
            )?;
        }
        drop(store);
        for id in purged_ids {
            let _ = self.erase_note_locally(&id, Vec::new());
        }
        Ok(())
    }

    pub(crate) fn note_entry(doc: &LoroDoc, note_id: &str) -> Result<LoroMap> {
        match Self::catalog_notes(doc).get(note_id) {
            Some(ValueOrContainer::Container(c)) => {
                c.into_map().map_err(|_| anyhow!("catalog entry is not a map"))
            }
            _ => Err(anyhow!("note {note_id} not found")),
        }
    }

    pub fn create_note(&self, folder_id: &str) -> Result<String> {
        self.create_note_with_checklist(folder_id, false)
    }

    pub(crate) fn create_note_with_checklist(&self, folder_id: &str, is_checklist: bool) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        self.edit(CATALOG, |doc| {
            let m = Self::catalog_notes(doc).insert_container(&id, LoroMap::new())?;
            m.insert("created_at", now)?;
            m.insert("updated_at", now)?;
            m.insert("folder", folder_id)?;
            m.insert("pinned", false)?;
            if is_checklist {
                m.insert("is_checklist", true)?;
            }
            Ok(())
        })?;
        Ok(id)
    }

    fn set_note_field(&self, note_id: &str, key: &str, value: LoroValue) -> Result<()> {
        self.edit(CATALOG, |doc| {
            Self::note_entry(doc, note_id)?.insert(key, value)?;
            Ok(())
        })
    }

    pub fn move_note(&self, note_id: &str, folder_id: &str) -> Result<()> {
        self.set_note_field(note_id, "folder", folder_id.into())
    }

    pub fn pin_note(&self, note_id: &str, pinned: bool) -> Result<()> {
        self.set_note_field(note_id, "pinned", pinned.into())
    }

    /// Sets the origin source (e.g. `"voice"` or `""`) in the note's Loro `meta` map.
    pub fn set_note_source(&self, id: &str, source: &str) -> Result<()> {
        Self::note_entry(&self.doc(CATALOG)?, id)?;
        self.edit(&note_doc_id(id), |doc| {
            doc.get_map("meta").insert("source", source)?;
            Ok(())
        })
    }

    pub fn delete_note(&self, note_id: &str) -> Result<()> {
        self.set_note_field(note_id, "deleted_at", now_ms().into())?;
        self.emit(Event::TasksChanged);
        Ok(())
    }

    pub fn restore_note(&self, note_id: &str) -> Result<()> {
        self.set_note_field(note_id, "deleted_at", LoroValue::Null)?;
        self.emit(Event::TasksChanged);
        Ok(())
    }

    /// Permanently removes a note from the trash on every device.
    pub fn purge_note(&self, note_id: &str) -> Result<()> {
        let hashes: Vec<String> = self
            .inner
            .store
            .lock()
            .unwrap()
            .attachments_all()?
            .into_iter()
            .filter(|a| a.note_id == note_id)
            .map(|a| a.hash)
            .collect();
        self.set_note_field(note_id, "purged", true.into())?;
        self.erase_note_locally(note_id, hashes)?;
        self.emit(Event::TasksChanged);
        Ok(())
    }

    fn erase_note_locally(&self, note_id: &str, pre_hashes: Vec<String>) -> Result<()> {
        let doc_id = note_doc_id(note_id);
        self.inner.docs.lock().unwrap().remove(&doc_id);
        let store = self.inner.store.lock().unwrap();
        let mut hashes = pre_hashes;
        for a in store.attachments_all()? {
            if a.note_id == note_id && !hashes.contains(&a.hash) {
                hashes.push(a.hash);
            }
        }
        store.doc_delete(&doc_id)?;
        store.index_remove_note(note_id)?;
        for h in hashes {
            if !store.attachment_referenced(&h)? {
                let _ = store.attachment_text_delete(&h);
                if !self.vault_references_blob(&h) {
                    self.inner.blobs.remove(&h)?;
                }
            }
        }
        Ok(())
    }

    fn purge_old_trash(&self) -> Result<()> {
        let old: Vec<String> = self
            .list_notes(None, None, true, None, None)?
            .into_iter()
            .filter(|n| n.deleted_at.is_some_and(|d| now_ms() - d > TRASH_TTL_MS))
            .map(|n| n.id)
            .collect();
        for id in old {
            self.purge_note(&id)?;
        }
        Ok(())
    }

    /// Bumps `updated_at` after a local edit, at most once a minute per note.
    fn touch_note(&self, note_id: &str) -> Result<()> {
        let now = now_ms();
        {
            let mut t = self.inner.last_touch.lock().unwrap();
            if t.get(note_id).is_some_and(|&last| now - last < 60_000) {
                // still bump the local index so sorting feels right
                drop(t);
                self.inner.store.lock().unwrap().update_note_updated_at(note_id, now)?;
                return Ok(());
            }
            t.insert(note_id.to_string(), now);
        }
        if Self::note_entry(&self.doc(CATALOG)?, note_id).is_ok() {
            self.set_note_field(note_id, "updated_at", now.into())?;
        }
        Ok(())
    }

    pub fn list_notes(
        &self,
        folder: Option<&str>,
        query: Option<&str>,
        trash: bool,
        include_subfolders: Option<bool>,
        tag: Option<&str>,
    ) -> Result<Vec<NoteRow>> {
        let folder_ids = match folder {
            None => None,
            Some(f) if include_subfolders == Some(true) && !f.is_empty() => {
                Some(self.descendant_folder_ids(f))
            }
            Some(f) => Some(vec![f.to_string()]),
        };
        self.inner
            .store
            .lock()
            .unwrap()
            .list_notes(folder_ids.as_deref(), query, trash, tag)
    }

    /// Full snapshot of a note for the editor. Creates nothing.
    pub fn note_snapshot(&self, note_id: &str) -> Result<Vec<u8>> {
        Ok(self.doc(&note_doc_id(note_id))?.export(ExportMode::Snapshot)?)
    }

    /// An edit from the editor (a Loro update produced in the UI).
    pub fn push_note_update(&self, note_id: &str, bytes: &[u8]) -> Result<()> {
        self.apply_update(&note_doc_id(note_id), bytes, Origin::Local)?;
        Ok(())
    }

    // ------------------------------------------------------------------ tags

    pub fn list_tags(&self) -> Result<Vec<TagCount>> {
        self.inner.store.lock().unwrap().list_tags()
    }

    pub fn add_note_tag(&self, id: &str, tag: &str, vault: Option<bool>) -> Result<()> {
        if vault == Some(true) {
            return self.vault_add_note_tag(id, tag);
        }
        let tag = index::normalize_tag(tag);
        if tag.is_empty() {
            bail!("Тег не может быть пустым");
        }
        self.edit(CATALOG, |doc| {
            let entry = Self::note_entry(doc, id)?;
            if matches!(
                entry.get("purged"),
                Some(ValueOrContainer::Value(LoroValue::Bool(true)))
            ) {
                bail!("note {id} not found");
            }
            let tags = entry.ensure_mergeable_map("tags")?;
            tags.insert(&tag, true)?;
            Ok(())
        })
    }

    pub fn remove_note_tag(&self, id: &str, tag: &str, vault: Option<bool>) -> Result<()> {
        if vault == Some(true) {
            return self.vault_remove_note_tag(id, tag);
        }
        let tag = index::normalize_tag(tag);
        if tag.is_empty() {
            return Ok(());
        }
        self.edit(CATALOG, |doc| {
            let entry = Self::note_entry(doc, id)?;
            let tags = entry.ensure_mergeable_map("tags")?;
            tags.insert(&tag, false)?;
            Ok(())
        })
    }

    // ------------------------------------------------------------------ folders

    pub fn folders(&self) -> Result<Vec<Folder>> {
        let doc = self.doc(CATALOG)?;
        let LoroValue::Map(m) = doc.get_map("folders").get_deep_value() else { return Ok(vec![]) };
        let mut by_id: HashMap<String, Folder> = m
            .iter()
            .filter_map(|(id, v)| {
                let LoroValue::Map(f) = v else { return None };
                if matches!(f.get("deleted"), Some(LoroValue::Bool(true))) {
                    return None;
                }
                let name = match f.get("name") {
                    Some(LoroValue::String(s)) => s.to_string(),
                    _ => String::new(),
                };
                let parent_id = match f.get("parent_id") {
                    Some(LoroValue::String(s)) => s.to_string(),
                    _ => String::new(),
                };
                let created_at = match f.get("created_at") {
                    Some(LoroValue::I64(n)) => *n,
                    _ => 0,
                };
                let color = opt_trimmed_str(f.get("color"));
                let icon = opt_trimmed_str(f.get("icon"));
                Some((
                    id.to_string(),
                    Folder {
                        id: id.to_string(),
                        name,
                        parent_id,
                        created_at,
                        color,
                        icon,
                    },
                ))
            })
            .collect();

        // Normalize missing/deleted parents to root `""`.
        let valid_ids: HashSet<String> = by_id.keys().cloned().collect();
        for f in by_id.values_mut() {
            if !f.parent_id.is_empty() && (!valid_ids.contains(&f.parent_id) || f.parent_id == f.id) {
                f.parent_id.clear();
            }
        }

        // Deterministically break any CRDT-merged parent cycles in sorted ID order.
        let mut sorted_ids: Vec<String> = by_id.keys().cloned().collect();
        sorted_ids.sort();
        for start in &sorted_ids {
            let mut visited = HashSet::new();
            let mut cur = start.clone();
            loop {
                visited.insert(cur.clone());
                let next = by_id.get(&cur).map(|f| f.parent_id.clone()).unwrap_or_default();
                if next.is_empty() {
                    break;
                }
                if visited.contains(&next) {
                    if let Some(f) = by_id.get_mut(&cur) {
                        f.parent_id.clear();
                    }
                    break;
                }
                cur = next;
            }
        }

        let mut out: Vec<Folder> = by_id.into_values().collect();
        out.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    pub fn descendant_folder_ids(&self, folder_id: &str) -> Vec<String> {
        if folder_id.is_empty() {
            return vec![String::new()];
        }
        let all = self.folders().unwrap_or_default();
        let mut out = vec![folder_id.to_string()];
        let mut seen: HashSet<String> = out.iter().cloned().collect();
        let mut idx = 0;
        while idx < out.len() {
            let cur = out[idx].clone();
            idx += 1;
            for f in &all {
                if f.parent_id == cur && seen.insert(f.id.clone()) {
                    out.push(f.id.clone());
                }
            }
        }
        out
    }

    pub fn create_folder(
        &self,
        name: &str,
        parent_id: Option<&str>,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> Result<String> {
        let parent = parent_id.unwrap_or("").trim();
        let color = color.map(str::trim).filter(|s| !s.is_empty());
        let icon = icon.map(str::trim).filter(|s| !s.is_empty());
        let id = uuid::Uuid::new_v4().to_string();
        self.edit(CATALOG, |doc| {
            if !parent.is_empty() {
                let p = Self::folder_entry(doc, parent)?;
                if matches!(
                    p.get("deleted"),
                    Some(ValueOrContainer::Value(LoroValue::Bool(true)))
                ) {
                    bail!("parent folder not found");
                }
            }
            let f = doc.get_map("folders").insert_container(&id, LoroMap::new())?;
            f.insert("name", name)?;
            f.insert("parent_id", parent)?;
            f.insert("created_at", now_ms())?;
            if let Some(c) = color {
                f.insert("color", c)?;
            }
            if let Some(i) = icon {
                f.insert("icon", i)?;
            }
            Ok(())
        })?;
        Ok(id)
    }

    pub fn update_folder(
        &self,
        id: &str,
        name: Option<&str>,
        color: Option<Option<&str>>,
        icon: Option<Option<&str>>,
    ) -> Result<()> {
        self.edit(CATALOG, |doc| {
            let entry = Self::folder_entry(doc, id)?;
            if matches!(
                entry.get("deleted"),
                Some(ValueOrContainer::Value(LoroValue::Bool(true)))
            ) {
                bail!("folder not found");
            }
            if let Some(n) = name {
                let trimmed = n.trim();
                if trimmed.is_empty() {
                    bail!("folder name cannot be empty");
                }
                entry.insert("name", trimmed)?;
            }
            if let Some(c) = color {
                match c.map(str::trim).filter(|s| !s.is_empty()) {
                    Some(val) => entry.insert("color", val)?,
                    None => entry.insert("color", LoroValue::Null)?,
                }
            }
            if let Some(i) = icon {
                match i.map(str::trim).filter(|s| !s.is_empty()) {
                    Some(val) => entry.insert("icon", val)?,
                    None => entry.insert("icon", LoroValue::Null)?,
                }
            }
            Ok(())
        })
    }

    pub fn move_folder(&self, id: &str, parent_id: &str) -> Result<()> {
        let parent = parent_id.trim();
        if parent == id {
            bail!("cannot move folder into itself");
        }
        self.edit(CATALOG, |doc| {
            let entry = Self::folder_entry(doc, id)?;
            if matches!(
                entry.get("deleted"),
                Some(ValueOrContainer::Value(LoroValue::Bool(true)))
            ) {
                bail!("folder not found");
            }
            if !parent.is_empty() {
                let target = Self::folder_entry(doc, parent)?;
                if matches!(
                    target.get("deleted"),
                    Some(ValueOrContainer::Value(LoroValue::Bool(true)))
                ) {
                    bail!("target parent folder not found");
                }
                // Cycle check: walk ancestors of `parent` to ensure `id` is not an ancestor.
                let mut cur = parent.to_string();
                let mut seen = HashSet::new();
                while !cur.is_empty() {
                    if cur == id {
                        bail!("cannot move folder into its own descendant");
                    }
                    if !seen.insert(cur.clone()) {
                        break;
                    }
                    let Ok(node) = Self::folder_entry(doc, &cur) else { break };
                    if matches!(
                        node.get("deleted"),
                        Some(ValueOrContainer::Value(LoroValue::Bool(true)))
                    ) {
                        break;
                    }
                    cur = match node.get("parent_id") {
                        Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(),
                        _ => String::new(),
                    };
                }
            }
            entry.insert("parent_id", parent)?;
            Ok(())
        })
    }

    fn folder_entry(doc: &LoroDoc, id: &str) -> Result<LoroMap> {
        match doc.get_map("folders").get(id) {
            Some(ValueOrContainer::Container(c)) => c.into_map().map_err(|_| anyhow!("bad folder")),
            _ => Err(anyhow!("folder not found")),
        }
    }

    pub fn rename_folder(&self, id: &str, name: &str) -> Result<()> {
        self.edit(CATALOG, |doc| {
            Self::folder_entry(doc, id)?.insert("name", name)?;
            Ok(())
        })
    }

    /// Deletes a folder; its direct notes and child folders move to its parent folder (or root).
    pub fn delete_folder(&self, id: &str) -> Result<()> {
        let notes: Vec<String> = {
            let store = self.inner.store.lock().unwrap();
            let f = vec![id.to_string()];
            store
                .list_notes(Some(&f), None, false, None)?
                .into_iter()
                .chain(store.list_notes(Some(&f), None, true, None)?)
                .map(|n| n.id)
                .collect()
        };
        let all_folders = self.folders()?;
        let target_parent = all_folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.parent_id.clone())
            .unwrap_or_default();
        let child_folders: Vec<String> = all_folders
            .into_iter()
            .filter(|f| f.parent_id == id && f.id != id)
            .map(|f| f.id)
            .collect();

        self.edit(CATALOG, |doc| {
            Self::folder_entry(doc, id)?.insert("deleted", true)?;
            for cf in &child_folders {
                Self::folder_entry(doc, cf)?.insert("parent_id", target_parent.as_str())?;
            }
            for n in &notes {
                Self::note_entry(doc, n)?.insert("folder", target_parent.as_str())?;
            }
            Ok(())
        })
    }

    // ------------------------------------------------------------------ devices

    fn ensure_self_device(&self) -> Result<()> {
        let me = self.device_id().to_string();
        let doc = self.doc(GROUP)?;
        if doc.get_map("devices").get(&me).is_none() {
            let name = self.inner.device_name.clone();
            self.edit(GROUP, |doc| {
                let d = doc.get_map("devices").insert_container(&me, LoroMap::new())?;
                d.insert("name", name.as_str())?;
                d.insert("added_at", now_ms())?;
                d.insert("revoked", false)?;
                Ok(())
            })?;
        }
        Ok(())
    }

    pub(crate) fn add_device(&self, id: &iroh::EndpointId, name: &str) -> Result<()> {
        let key = id.to_string();
        self.edit(GROUP, |doc| {
            let d = doc.get_map("devices").insert_container(&key, LoroMap::new())?;
            d.insert("name", name)?;
            d.insert("added_at", now_ms())?;
            d.insert("revoked", false)?;
            Ok(())
        })
    }

    pub(crate) fn ensure_self_active(&self) -> Result<()> {
        let me = self.device_id();
        if !self.devices()?.iter().any(|d| d.is_self) {
            let name = self.device_name();
            self.add_device(&me, &name)?;
        }
        Ok(())
    }

    pub fn rename_device(&self, name: &str) -> Result<()> {
        let me = self.device_id().to_string();
        self.edit(GROUP, |doc| {
            match doc.get_map("devices").get(&me) {
                Some(ValueOrContainer::Container(c)) => {
                    c.into_map().map_err(|_| anyhow!("bad device"))?.insert("name", name)?;
                }
                _ => return Err(anyhow!("self device missing")),
            }
            Ok(())
        })
    }

    /// Stops syncing with a device on every paired device.
    pub fn remove_device(&self, id: &str) -> Result<()> {
        if id == self.device_id().to_string() {
            return Err(anyhow!("cannot remove this device"));
        }
        self.edit(GROUP, |doc| {
            match doc.get_map("devices").get(id) {
                Some(ValueOrContainer::Container(c)) => {
                    c.into_map().map_err(|_| anyhow!("bad device"))?.insert("revoked", true)?;
                }
                _ => return Err(anyhow!("unknown device")),
            }
            Ok(())
        })
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        let me = self.device_id().to_string();
        let online = self.inner.sync.get().map(|s| s.online_peers()).unwrap_or_default();
        let doc = self.doc(GROUP)?;
        let LoroValue::Map(m) = doc.get_map("devices").get_deep_value() else { return Ok(vec![]) };
        let mut out: Vec<Device> = m
            .iter()
            .filter_map(|(id, v)| {
                let LoroValue::Map(d) = v else { return None };
                if matches!(d.get("revoked"), Some(LoroValue::Bool(true))) {
                    return None;
                }
                Some(Device {
                    id: id.to_string(),
                    name: match d.get("name") {
                        Some(LoroValue::String(s)) => s.to_string(),
                        _ => String::new(),
                    },
                    added_at: match d.get("added_at") {
                        Some(LoroValue::I64(n)) => *n,
                        _ => 0,
                    },
                    is_self: id.as_str() == me,
                    online: online.iter().any(|p| p.to_string() == *id),
                })
            })
            .collect();
        out.sort_by_key(|d| (!d.is_self, d.added_at));
        Ok(out)
    }

    /// Devices we accept connections from and sync with (excluding ourselves).
    pub(crate) fn trusted_peers(&self) -> Vec<iroh::EndpointId> {
        let me = self.device_id();
        self.devices()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|d| d.id.parse::<iroh::EndpointId>().ok())
            .filter(|id| *id != me)
            .collect()
    }

    pub fn invite_code(&self) -> Result<String> {
        self.inner
            .sync
            .get()
            .ok_or_else(|| anyhow!("sync is not running"))?
            .create_invite()
    }

    pub async fn join(&self, code: &str) -> Result<String> {
        let sync = self.inner.sync.get().ok_or_else(|| anyhow!("sync is not running"))?.clone();
        sync.join(code).await
    }

    // ------------------------------------------------------------------ attachments & PDF

    pub fn add_attachment(&self, plain: &[u8]) -> Result<BlobRef> {
        self.inner.blobs.put(plain)
    }

    /// Decrypted bytes, or an error if the blob has not arrived yet (it is then requested).
    pub fn read_attachment(&self, hash: &str, key: &str) -> Result<Vec<u8>> {
        if !self.inner.blobs.has(hash) {
            self.want_blob(hash);
            return Err(anyhow!("not downloaded yet"));
        }
        self.inner.blobs.get(hash, key)
    }

    pub fn has_attachment(&self, hash: &str) -> bool {
        self.inner.blobs.has(hash)
    }

    pub fn export_attachment(&self, hash: &str, key: &str, name: &str) -> Result<PathBuf> {
        let dir = std::env::temp_dir().join("notes-p2p-open");
        self.inner.blobs.export_to(hash, key, &dir, name)
    }

    pub fn pdf_text_preview(&self, hash: &str) -> Result<Option<String>> {
        if let Some(cached) = self.inner.store.lock().unwrap().attachment_text_get(hash)? {
            return Ok(Some(cached));
        }
        let refs = self.inner.store.lock().unwrap().notes_with_attachment(hash)?;
        let Some(first) = refs.first() else {
            return Ok(None);
        };
        if !self.inner.blobs.has(hash) {
            return Ok(None);
        }
        let plain = self.inner.blobs.get(hash, &first.key)?;
        let text = pdf::extract_text(&plain);
        {
            let store = self.inner.store.lock().unwrap();
            store.attachment_text_set(hash, &text)?;
            for r in &refs {
                store.rebuild_note_fts(&r.note_id)?;
            }
        }
        Ok(Some(text))
    }

    /// Asks peers for a blob regardless of its size.
    pub fn want_blob(&self, hash: &str) {
        self.inner.wanted_blobs.lock().unwrap().insert(hash.to_string());
        self.request_missing_blobs();
    }

    pub(crate) fn missing_blobs(&self) -> Vec<String> {
        let wanted = self.inner.wanted_blobs.lock().unwrap().clone();
        let mut out: Vec<String> = self
            .inner
            .store
            .lock()
            .unwrap()
            .attachments_all()
            .unwrap_or_default()
            .into_iter()
            .chain(self.vault_attachments())
            .filter(|a| !self.inner.blobs.has(&a.hash))
            .filter(|a| a.size <= AUTO_FETCH_MAX || wanted.contains(&a.hash))
            .map(|a| a.hash)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub(crate) fn blob_arrived(&self, hash: &str) {
        self.inner.wanted_blobs.lock().unwrap().remove(hash);
        self.emit(Event::BlobReady { hash: hash.to_string() });

        let refs = self
            .inner
            .store
            .lock()
            .unwrap()
            .notes_with_attachment(hash)
            .unwrap_or_default();
        if let Some(pdf_att) = refs.iter().find(|a| store::is_pdf_attachment(&a.mime, &a.name)) {
            let cached = self
                .inner
                .store
                .lock()
                .unwrap()
                .attachment_text_get(hash)
                .ok()
                .flatten();
            if cached.is_none() {
                if let Ok(plain) = self.inner.blobs.get(hash, &pdf_att.key) {
                    let text = pdf::extract_text(&plain);
                    let store = self.inner.store.lock().unwrap();
                    if store.attachment_text_set(hash, &text).is_ok() {
                        for r in &refs {
                            let _ = store.rebuild_note_fts(&r.note_id);
                        }
                        drop(store);
                        self.emit(Event::NotesChanged);
                    }
                }
            }
        }
    }

    pub(crate) fn request_missing_blobs(&self) {
        if let Some(s) = self.inner.sync.get() {
            s.fetch_blobs();
        }
    }

    pub(crate) fn devices_changed(&self) {
        self.emit(Event::DevicesChanged);
    }
}

fn opt_trimmed_str(v: Option<&LoroValue>) -> Option<String> {
    match v {
        Some(LoroValue::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => None,
    }
}

fn validate_doc_id(id: &str) -> Result<()> {
    let ok = id == CATALOG
        || id == GROUP
        || id == VAULT_DOC
        || id == TASKS_DOC
        || id
            .strip_prefix(NOTE_PREFIX)
            .or_else(|| id.strip_prefix(vault::VNOTE_PREFIX))
            .is_some_and(|n| uuid::Uuid::parse_str(n).is_ok());
    if ok {
        Ok(())
    } else {
        Err(anyhow!("invalid document id {id}"))
    }
}

/// Decodes a stored version vector.
pub(crate) fn decode_vv(bytes: &[u8]) -> Option<VersionVector> {
    VersionVector::decode(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use loro::{LoroList, LoroText};

    fn test_core(dir: &std::path::Path) -> Core {
        Core::open(&Config {
            data_dir: dir.to_path_buf(),
            device_name: "Test".into(),
            public_network: false,
            db_key: None,
        })
        .unwrap()
    }

    fn write_note(core: &Core, id: &str, build: impl FnOnce(&LoroDoc, &LoroList)) {
        let doc = LoroDoc::new();
        let root = doc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        root.insert_container("attributes", LoroMap::new()).unwrap();
        let children = root.insert_container("children", LoroList::new()).unwrap();
        build(&doc, &children);
        doc.commit();
        core.push_note_update(id, &doc.export(ExportMode::Snapshot).unwrap()).unwrap();
    }

    fn push_paragraph(children: &LoroList, text: &str) {
        let p = children.push_container(LoroMap::new()).unwrap();
        p.insert("nodeName", "paragraph").unwrap();
        p.insert_container("attributes", LoroMap::new()).unwrap();
        let c = p.insert_container("children", LoroList::new()).unwrap();
        c.push_container(LoroText::new()).unwrap().insert(0, text).unwrap();
    }

    fn push_attachment(children: &LoroList, r: &BlobRef, name: &str, mime: &str) {
        let att = children.push_container(LoroMap::new()).unwrap();
        att.insert("nodeName", "attachment").unwrap();
        let attrs = att.insert_container("attributes", LoroMap::new()).unwrap();
        attrs.insert("hash", r.hash.as_str()).unwrap();
        attrs.insert("key", r.key.as_str()).unwrap();
        attrs.insert("name", name).unwrap();
        attrs.insert("mime", mime).unwrap();
        attrs.insert("size", r.size as i64).unwrap();
        att.insert_container("children", LoroList::new()).unwrap();
    }

    #[test]
    fn nested_folders_cycles_and_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());

        assert!(core.create_folder("Bad", Some("nonexistent"), None, None).is_err());

        let root_f = core.create_folder("Work", None, None, None).unwrap();
        let child_f = core.create_folder("Projects", Some(&root_f), None, None).unwrap();
        let grand_f = core.create_folder("Rust", Some(&child_f), None, None).unwrap();

        // Cycle prevention
        assert!(core.move_folder(&root_f, &root_f).is_err());
        assert!(core.move_folder(&root_f, &grand_f).is_err());

        let n1 = core.create_note(&root_f).unwrap();
        let n2 = core.create_note(&grand_f).unwrap();
        write_note(&core, &n1, |_, ch| push_paragraph(ch, "Top"));
        write_note(&core, &n2, |_, ch| push_paragraph(ch, "Deep"));

        assert_eq!(core.list_notes(Some(&root_f), None, false, None, None).unwrap().len(), 1);
        assert_eq!(core.list_notes(Some(&root_f), None, false, Some(true), None).unwrap().len(), 2);
        assert_eq!(core.descendant_folder_ids(&root_f).len(), 3);

        // Deleting Projects moves child folder Rust & its direct notes up to Work
        let n_mid = core.create_note(&child_f).unwrap();
        write_note(&core, &n_mid, |_, ch| push_paragraph(ch, "Mid"));
        core.delete_folder(&child_f).unwrap();
        let folders = core.folders().unwrap();
        let rust = folders.iter().find(|f| f.id == grand_f).unwrap();
        assert_eq!(rust.parent_id, root_f);
        assert_eq!(core.list_notes(Some(&root_f), None, false, Some(false), None).unwrap().len(), 2);

        // Simulate CRDT cycle A -> B -> A directly in catalog
        let a = core.create_folder("A", None, None, None).unwrap();
        let b = core.create_folder("B", Some(&a), None, None).unwrap();
        core.edit(CATALOG, |doc| {
            Core::folder_entry(doc, &a)?.insert("parent_id", b.as_str())?;
            Ok(())
        })
        .unwrap();
        let resolved = core.folders().unwrap();
        let fa = resolved.iter().find(|f| f.id == a).unwrap();
        let fb = resolved.iter().find(|f| f.id == b).unwrap();
        // Cycle must be broken: exactly one root (`parent_id == ""`), the other its child
        assert_ne!(fa.parent_id.is_empty(), fb.parent_id.is_empty());
        let root_cycle = if fa.parent_id.is_empty() { &a } else { &b };
        assert_eq!(core.descendant_folder_ids(root_cycle).len(), 2);
    }

    #[test]
    fn tags_regular_inline_and_vault_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());

        let n1 = core.create_note("").unwrap();
        write_note(&core, &n1, |_, ch| {
            push_paragraph(ch, "Plan #Roadmap and #123 and https://a.b/#skip");
        });
        core.add_note_tag(&n1, "  #Urgent ", None).unwrap();

        let n2 = core.create_note("").unwrap();
        write_note(&core, &n2, |_, ch| push_paragraph(ch, "Deleted #roadmap"));
        core.delete_note(&n2).unwrap();

        let tags = core.list_tags().unwrap();
        assert_eq!(
            tags,
            vec![
                TagCount { tag: "roadmap".into(), count: 1 },
                TagCount { tag: "urgent".into(), count: 1 },
            ]
        );
        let filtered = core.list_notes(None, None, false, None, Some("#ROADMAP")).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].tags, vec!["roadmap", "urgent"]);

        core.remove_note_tag(&n1, "urgent", None).unwrap();
        assert_eq!(core.list_notes(None, None, false, None, None).unwrap()[0].tags, vec!["roadmap"]);

        // Vault tags never touch SQLite note_tags
        core.vault_create_with("correct horse battery", KdfParams::TEST).unwrap();
        let vn = core.vault_create_note().unwrap();
        core.add_note_tag(&vn, "#SecretTag", Some(true)).unwrap();
        let vrows = core.vault_list(None, false).unwrap();
        assert_eq!(vrows[0].tags, vec!["secrettag"]);
        assert!(core.list_tags().unwrap().iter().all(|t| t.tag != "secrettag"));
        core.remove_note_tag(&vn, "secrettag", Some(true)).unwrap();
        assert!(core.vault_list(None, false).unwrap()[0].tags.is_empty());
    }

    #[test]
    fn pdf_indexing_thumbnails_search_and_vault_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());

        let pdf_bytes = b"%PDF-1.4\n1 0 obj << /Length 99 >> stream\nBT (Contract for QuantumWidget renewal in December) Tj ET\nendstream endobj\n";
        let pdf_blob = core.add_attachment(pdf_bytes).unwrap();
        let img_blob = core.add_attachment(b"\x89PNG\r\n\x1a\n").unwrap();

        let n = core.create_note("").unwrap();
        write_note(&core, &n, |_, ch| {
            push_paragraph(ch, "Vendor docs");
            push_attachment(ch, &img_blob, "photo.png", "image/png");
            push_attachment(ch, &pdf_blob, "contract.pdf", "application/pdf");
        });

        let rows = core.list_notes(None, Some("QuantumWidget"), false, None, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].has_pdf);
        assert_eq!(rows[0].thumb_hash.as_deref(), Some(img_blob.hash.as_str()));
        assert_eq!(rows[0].thumb_mime.as_deref(), Some("image/png"));
        let pm = rows[0].pdf_match.as_ref().expect("expected pdf_match");
        assert_eq!(pm.name, "contract.pdf");
        assert!(pm.excerpt.contains("QuantumWidget"), "excerpt: {}", pm.excerpt);
        assert!(core.pdf_text_preview(&pdf_blob.hash).unwrap().unwrap().contains("QuantumWidget"));

        // Vault PDFs are never indexed in SQLite
        core.vault_create_with("correct horse battery", KdfParams::TEST).unwrap();
        let vpdf = core.add_attachment(b"%PDF-1.4\n1 0 obj << /Length 50 >> stream\nBT (TopSecretVaultPhrase) Tj ET\nendstream endobj\n").unwrap();
        let vn = core.vault_create_note().unwrap();
        let vdoc = LoroDoc::new();
        vdoc.import(&core.vault_note_snapshot(&vn).unwrap()).unwrap();
        let before = vdoc.oplog_vv();
        let root = vdoc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        let ch = root.insert_container("children", LoroList::new()).unwrap();
        push_paragraph(&ch, "Vault PDF");
        push_attachment(&ch, &vpdf, "secret.pdf", "application/pdf");
        vdoc.commit();
        core.vault_push_update(&vn, &vdoc.export(ExportMode::updates(&before)).unwrap()).unwrap();

        let vrows = core.vault_list(None, false).unwrap();
        assert!(vrows[0].has_pdf);
        assert!(core.pdf_text_preview(&vpdf.hash).unwrap().is_none());
        assert!(core.list_notes(None, Some("TopSecretVaultPhrase"), false, None, None).unwrap().is_empty());
    }

    #[test]
    fn move_note_to_vault_preserves_blobs_and_purges_regular_note() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());

        let blob = core.add_attachment(b"image payload bytes").unwrap();
        let n = core.create_note("").unwrap();
        write_note(&core, &n, |_, ch| {
            push_paragraph(ch, "Private note #secret");
            push_attachment(ch, &blob, "pic.png", "image/png");
        });
        core.pin_note(&n, true).unwrap();
        core.add_note_tag(&n, "finance", None).unwrap();

        // Fails while vault doesn't exist / is locked
        assert!(core.move_note_to_vault(&n).is_err());
        core.vault_create_with("correct horse battery", KdfParams::TEST).unwrap();
        core.vault_lock();
        assert!(core.move_note_to_vault(&n).is_err());

        core.vault_unlock("correct horse battery").unwrap();
        let vid = core.move_note_to_vault(&n).unwrap();

        // Original regular note is purged
        assert!(core.list_notes(None, None, false, None, None).unwrap().is_empty());
        assert!(core.list_notes(None, None, true, None, None).unwrap().is_empty());
        assert!(core.list_tags().unwrap().is_empty());

        // Vault note has content, pinned, tags, and blob is still readable!
        let vrows = core.vault_list(None, false).unwrap();
        assert_eq!(vrows.len(), 1);
        assert_eq!(vrows[0].id, vid);
        assert!(vrows[0].pinned);
        assert_eq!(vrows[0].tags, vec!["finance", "secret"]);
        assert_eq!(vrows[0].thumb_hash.as_deref(), Some(blob.hash.as_str()));
        assert_eq!(core.read_attachment(&blob.hash, &blob.key).unwrap(), b"image payload bytes");
    }

    #[test]
    fn quick_tasks_crud_sorting_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());
        let mut rx = core.subscribe();

        let t_undated = core.create_quick_task("Undated task", None).unwrap();
        let t_later = core.create_quick_task("Later task", Some("2026-12-20")).unwrap();
        let t_today = core.create_quick_task("Today task", Some("2026-12-15")).unwrap();
        let t_done = core.create_quick_task("Done task", Some("2026-12-10")).unwrap();
        core.update_quick_task(&t_done, None, None, None, Some(true)).unwrap();

        assert!(matches!(rx.try_recv(), Ok(Event::TasksChanged)));

        let list = core.list_quick_tasks().unwrap();
        let texts: Vec<&str> = list.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, vec!["Today task", "Later task", "Undated task", "Done task"]);

        // Clear today completed (2026-12-10 <= 2026-12-15)
        assert_eq!(core.clear_completed_quick_tasks("today", "2026-12-15").unwrap(), 1);
        assert_eq!(core.list_quick_tasks().unwrap().len(), 3);

        // Update + clear_due + clear upcoming
        core.update_quick_task(&t_later, Some("Moved"), None, Some(true), Some(true)).unwrap();
        assert_eq!(core.list_quick_tasks().unwrap().iter().find(|t| t.id == t_later).unwrap().due, None);
        assert_eq!(core.clear_completed_quick_tasks("upcoming", "2026-12-15").unwrap(), 0);
        assert_eq!(core.clear_completed_quick_tasks("quick", "2026-12-15").unwrap(), 1);

        core.delete_quick_task(&t_undated).unwrap();
        assert_eq!(core.list_quick_tasks().unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>(), vec![t_today]);
    }

    #[test]
    fn note_checklists_loro_mutations_and_ordering() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());
        let mut rx = core.subscribe();

        let list_id = core.create_note_list("Groceries", None).unwrap();
        assert_eq!(core.list_note_checklists().unwrap().len(), 1);

        core.add_note_check_item(&list_id, "Milk", Some("2026-12-15")).unwrap();
        core.add_note_check_item(&list_id, "Bread", None).unwrap();

        // Drain events and check NoteUpdated + NotesChanged + TasksChanged fired on toggle
        while rx.try_recv().is_ok() {}
        core.toggle_note_check_item(&list_id, 0).unwrap();
        let mut saw_note_upd = false;
        let mut saw_notes_chg = false;
        let mut saw_tasks_chg = false;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                Event::NoteUpdated { id, .. } if id == list_id => saw_note_upd = true,
                Event::NotesChanged => saw_notes_chg = true,
                Event::TasksChanged => saw_tasks_chg = true,
                _ => {}
            }
        }
        assert!(saw_note_upd && saw_notes_chg && saw_tasks_chg);

        core.set_note_check_due(&list_id, 1, Some("2026-12-18")).unwrap();
        let lists = core.list_note_checklists().unwrap();
        assert_eq!(lists[0].note_title, "Groceries");
        assert!(lists[0].items[0].checked);
        assert_eq!(lists[0].items[1].due.as_deref(), Some("2026-12-18"));

        assert_eq!(core.clear_note_completed_items(&list_id).unwrap(), 1);
        let lists = core.list_note_checklists().unwrap();
        assert_eq!(lists[0].items.len(), 1);
        assert_eq!(lists[0].items[0].text, "Bread");

        // Complete all items in list_id; create second list with open item -> second list must appear first
        core.toggle_note_check_item(&list_id, 0).unwrap();
        let list2 = core.create_note_list("Errands", None).unwrap();
        core.add_note_check_item(&list2, "Call bank", None).unwrap();
        let ordered = core.list_note_checklists().unwrap();
        assert_eq!(ordered.iter().map(|l| l.note_title.as_str()).collect::<Vec<_>>(), vec!["Errands", "Groceries"]);
    }

    #[test]
    fn removing_inline_tag_suppresses_it_until_readded() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());
        let n = core.create_note("").unwrap();
        write_note(&core, &n, |_, ch| {
            push_paragraph(ch, "Note with #inline tag");
        });

        assert_eq!(core.list_tags().unwrap().len(), 1);
        assert_eq!(core.list_notes(None, None, false, None, Some("inline")).unwrap().len(), 1);

        // Removing an inline-only tag suppresses it in index & list_tags
        core.remove_note_tag(&n, "inline", None).unwrap();
        assert!(core.list_tags().unwrap().is_empty());
        assert!(core.list_notes(None, None, false, None, Some("inline")).unwrap().is_empty());
        assert!(core.list_notes(None, None, false, None, None).unwrap()[0].tags.is_empty());

        // Re-adding restores it
        core.add_note_tag(&n, "inline", None).unwrap();
        assert_eq!(core.list_tags().unwrap().len(), 1);
        assert_eq!(core.list_notes(None, None, false, None, Some("inline")).unwrap().len(), 1);
    }

    #[test]
    fn set_note_source_persists_across_reopen_and_reindex() {
        let dir = tempfile::tempdir().unwrap();
        let (note_id, vault_note_id) = {
            let core = test_core(dir.path());
            let n = core.create_note("").unwrap();
            write_note(&core, &n, |_, ch| push_paragraph(ch, "Voice memo"));
            core.set_note_source(&n, "voice").unwrap();
            assert_eq!(core.list_notes(None, None, false, None, None).unwrap()[0].source, "voice");

            core.vault_create_with("correct horse battery", KdfParams::TEST).unwrap();
            let vn = core.vault_create_note().unwrap();
            core.vault_set_note_source(&vn, "voice").unwrap();
            assert_eq!(core.vault_list(None, false).unwrap()[0].source, "voice");
            (n, vn)
        };

        // Reopen core, verify SQLite & vault packet persistence, and force a Loro reindex.
        let core = test_core(dir.path());
        assert_eq!(core.list_notes(None, None, false, None, None).unwrap()[0].source, "voice");

        // Clear SQLite index row source and re-run extraction/indexing from Loro doc.
        {
            let doc = core.doc(&note_doc_id(&note_id)).unwrap();
            let c = index::extract(&note_id, &doc);
            assert_eq!(c.source, "voice");
            let store = core.inner.store.lock().unwrap();
            store.index_note_content(&note_id, "", "", "", "", &[], &[], &[]).unwrap();
            assert_eq!(store.list_notes(None, None, false, None).unwrap()[0].source, "");
            store
                .index_note_content(
                    &note_id,
                    &c.title,
                    &c.snippet,
                    &c.body,
                    &c.source,
                    &c.attachments,
                    &c.inline_tags,
                    &c.checklist,
                )
                .unwrap();
        }
        assert_eq!(core.list_notes(None, None, false, None, None).unwrap()[0].source, "voice");

        core.vault_unlock("correct horse battery").unwrap();
        let vrows = core.vault_list(None, false).unwrap();
        assert_eq!(vrows.len(), 1);
        assert_eq!(vrows[0].id, vault_note_id);
        assert_eq!(vrows[0].source, "voice");
    }

    #[test]
    fn folder_color_icon_create_update_clear_and_compat() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());

        // Create with color/icon (whitespace trimmed) and without (backward compat).
        let styled_id = core
            .create_folder("Work", None, Some("  #3b82f6  "), Some(" briefcase "))
            .unwrap();
        let plain_id = core.create_folder("Plain", None, Some("   "), None).unwrap();

        let folders = core.folders().unwrap();
        let styled = folders.iter().find(|f| f.id == styled_id).unwrap();
        assert_eq!(styled.color.as_deref(), Some("#3b82f6"));
        assert_eq!(styled.icon.as_deref(), Some("briefcase"));

        let plain = folders.iter().find(|f| f.id == plain_id).unwrap();
        assert_eq!(plain.color, None);
        assert_eq!(plain.icon, None);

        // Update name, color, and icon.
        core.update_folder(&styled_id, Some("  Workspaces  "), Some(Some("#0f766e")), Some(Some("star")))
            .unwrap();
        let folders = core.folders().unwrap();
        let styled = folders.iter().find(|f| f.id == styled_id).unwrap();
        assert_eq!(styled.name, "Workspaces");
        assert_eq!(styled.color.as_deref(), Some("#0f766e"));
        assert_eq!(styled.icon.as_deref(), Some("star"));

        // Clear color via explicit None and icon via whitespace-only string -> stored as LoroValue::Null.
        core.update_folder(&styled_id, None, Some(None), Some(Some("   "))).unwrap();
        let folders = core.folders().unwrap();
        let styled = folders.iter().find(|f| f.id == styled_id).unwrap();
        assert_eq!(styled.name, "Workspaces");
        assert_eq!(styled.color, None);
        assert_eq!(styled.icon, None);

        let doc = core.doc(CATALOG).unwrap();
        let raw = Core::folder_entry(&doc, &styled_id).unwrap().get_deep_value();
        let LoroValue::Map(m) = raw else { panic!("expected map") };
        assert_eq!(m.get("color"), Some(&LoroValue::Null));
        assert_eq!(m.get("icon"), Some(&LoroValue::Null));

        // Empty trimmed name is rejected.
        assert!(core.update_folder(&styled_id, Some("   "), None, None).is_err());

        // Tombstoned folder rejects updates.
        core.delete_folder(&styled_id).unwrap();
        assert!(core.update_folder(&styled_id, Some("Nope"), None, None).is_err());

        // Legacy folder entry missing color/icon keys decodes cleanly as None.
        core.edit(CATALOG, |doc| {
            let f = doc.get_map("folders").insert_container("legacy-id", LoroMap::new())?;
            f.insert("name", "Legacy")?;
            f.insert("parent_id", "")?;
            f.insert("created_at", 1_i64)?;
            Ok(())
        })
        .unwrap();
        let folders = core.folders().unwrap();
        let legacy = folders.iter().find(|f| f.id == "legacy-id").unwrap();
        assert_eq!(legacy.name, "Legacy");
        assert_eq!(legacy.color, None);
        assert_eq!(legacy.icon, None);
    }

    #[test]
    fn late_update_does_not_resurrect_purged_note() {
        let dir = tempfile::tempdir().unwrap();
        let core = test_core(dir.path());
        let note_id = core.create_note("").unwrap();
        write_note(&core, &note_id, |_, ch| push_paragraph(ch, "Initial content"));
        assert_eq!(core.list_notes(None, None, false, None, None).unwrap().len(), 1);

        core.purge_note(&note_id).unwrap();
        assert!(core.list_notes(None, None, false, None, None).unwrap().is_empty());
        assert!(core.list_notes(None, None, true, None, None).unwrap().is_empty());

        // Simulate a late note:<id> update arriving from a peer after catalog marked it purged.
        let late_doc = LoroDoc::new();
        let root = late_doc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        root.insert_container("attributes", LoroMap::new()).unwrap();
        let children = root.insert_container("children", LoroList::new()).unwrap();
        push_paragraph(&children, "Zombie content");
        late_doc.commit();
        let late_bytes = late_doc.export(ExportMode::Snapshot).unwrap();
        let peer = iroh::SecretKey::generate().public();

        core.apply_update(&note_doc_id(&note_id), &late_bytes, Origin::Peer(peer))
            .unwrap();

        assert!(core.list_notes(None, None, false, None, None).unwrap().is_empty());
        assert!(core.list_notes(None, None, true, None, None).unwrap().is_empty());
        assert!(!core.inner.docs.lock().unwrap().contains_key(&note_doc_id(&note_id)));

        // Also ensure catalog reindex marking a previously present note purged erases it locally.
        let note2 = core.create_note("").unwrap();
        write_note(&core, &note2, |_, ch| push_paragraph(ch, "Second note"));
        assert!(core.inner.docs.lock().unwrap().contains_key(&note_doc_id(&note2)));
        let remote_cat = LoroDoc::new();
        remote_cat.import(&core.doc(CATALOG).unwrap().export(ExportMode::Snapshot).unwrap()).unwrap();
        let before = remote_cat.oplog_vv();
        Core::note_entry(&remote_cat, &note2).unwrap().insert("purged", true).unwrap();
        remote_cat.commit();
        let cat_update = remote_cat.export(ExportMode::updates(&before)).unwrap();
        core.apply_update(CATALOG, &cat_update, Origin::Peer(peer)).unwrap();
        assert!(core.list_notes(None, None, false, None, None).unwrap().is_empty());
        assert!(core.list_notes(None, None, true, None, None).unwrap().is_empty());
        assert!(!core.inner.docs.lock().unwrap().contains_key(&note_doc_id(&note2)));
    }
}
