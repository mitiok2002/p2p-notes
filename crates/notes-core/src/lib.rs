//! Notes P2P core: notes as Loro documents, a SQLite index, encrypted attachments and
//! direct device-to-device sync over iroh. No platform code lives here.

pub mod backup;
pub mod bitwarden;
pub mod blobs;
pub mod crypto;
pub mod index;
pub mod store;
pub mod sync;
pub mod vault;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{anyhow, Context, Result};
use loro::{ExportMode, LoroDoc, LoroMap, LoroValue, ValueOrContainer, VersionVector};
use serde::Serialize;
use tokio::sync::broadcast;

pub use blobs::{BlobRef, BlobStore};
pub use store::{AttachmentRow, NoteRow};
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
}

/// Who produced an update: the UI / this core, or a connected peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Local,
    Peer(iroh::EndpointId),
    /// Restored from a backup: not a fresh edit, but sent to every peer.
    Import,
}

#[derive(Debug, Clone, Serialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub created_at: i64,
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
        core.purge_old_trash()?;
        Ok(core)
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
        let doc = self.doc(doc_id)?;
        let before = doc.oplog_vv();
        let out = f(&doc)?;
        doc.commit();
        if doc.oplog_vv() != before {
            let bytes = doc.export(ExportMode::updates(&before))?;
            self.persist(doc_id, &doc, &bytes)?;
            self.after_change(doc_id, &doc, &bytes, Origin::Local)?;
        }
        Ok(out)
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

    fn after_change(&self, doc_id: &str, doc: &LoroDoc, bytes: &[u8], origin: Origin) -> Result<()> {
        if doc_id == CATALOG {
            self.reindex_catalog()?;
            self.emit(Event::NotesChanged);
        } else if doc_id == VAULT_DOC {
            self.vault_meta_changed()?;
        } else if doc_id == GROUP {
            self.emit(Event::DevicesChanged);
            if let Some(s) = self.inner.sync.get() {
                s.trust_changed();
            }
        } else if let Some(note_id) = doc_id.strip_prefix(NOTE_PREFIX) {
            let c = index::extract(note_id, doc);
            self.inner.store.lock().unwrap().index_note_content(
                note_id,
                &c.title,
                &c.snippet,
                &c.body,
                &c.attachments,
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

    fn reindex_catalog(&self) -> Result<()> {
        let doc = self.doc(CATALOG)?;
        let value = Self::catalog_notes(&doc).get_deep_value();
        let LoroValue::Map(notes) = value else { return Ok(()) };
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
            if matches!(m.get("purged"), Some(LoroValue::Bool(true))) {
                store.index_remove_note(id)?;
                continue;
            }
            store.index_note_meta(
                id,
                &folder,
                i("created_at").unwrap_or(0),
                i("updated_at").unwrap_or(0),
                pinned,
                i("deleted_at"),
            )?;
        }
        Ok(())
    }

    fn note_entry(doc: &LoroDoc, note_id: &str) -> Result<LoroMap> {
        match Self::catalog_notes(doc).get(note_id) {
            Some(ValueOrContainer::Container(c)) => {
                c.into_map().map_err(|_| anyhow!("catalog entry is not a map"))
            }
            _ => Err(anyhow!("note {note_id} not found")),
        }
    }

    pub fn create_note(&self, folder_id: &str) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        self.edit(CATALOG, |doc| {
            let m = Self::catalog_notes(doc).insert_container(&id, LoroMap::new())?;
            m.insert("created_at", now)?;
            m.insert("updated_at", now)?;
            m.insert("folder", folder_id)?;
            m.insert("pinned", false)?;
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

    pub fn delete_note(&self, note_id: &str) -> Result<()> {
        self.set_note_field(note_id, "deleted_at", now_ms().into())
    }

    pub fn restore_note(&self, note_id: &str) -> Result<()> {
        self.set_note_field(note_id, "deleted_at", LoroValue::Null)
    }

    /// Permanently removes a note from the trash on every device.
    pub fn purge_note(&self, note_id: &str) -> Result<()> {
        self.set_note_field(note_id, "purged", true.into())?;
        self.erase_note_locally(note_id)
    }

    fn erase_note_locally(&self, note_id: &str) -> Result<()> {
        let doc_id = note_doc_id(note_id);
        self.inner.docs.lock().unwrap().remove(&doc_id);
        let store = self.inner.store.lock().unwrap();
        let hashes: Vec<String> = store
            .attachments_all()?
            .into_iter()
            .filter(|a| a.note_id == note_id)
            .map(|a| a.hash)
            .collect();
        store.doc_delete(&doc_id)?;
        store.index_remove_note(note_id)?;
        for h in hashes {
            if !store.attachment_referenced(&h)? {
                self.inner.blobs.remove(&h)?;
            }
        }
        Ok(())
    }

    fn purge_old_trash(&self) -> Result<()> {
        let old: Vec<String> = self
            .list_notes(None, None, true)?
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
                let store = self.inner.store.lock().unwrap();
                if let Some(row) = store.list_notes(None, None, false)?.into_iter().find(|n| n.id == note_id) {
                    store.index_note_meta(note_id, &row.folder_id, row.created_at, now, row.pinned, None)?;
                }
                return Ok(());
            }
            t.insert(note_id.to_string(), now);
        }
        if Self::note_entry(&self.doc(CATALOG)?, note_id).is_ok() {
            self.set_note_field(note_id, "updated_at", now.into())?;
        }
        Ok(())
    }

    pub fn list_notes(&self, folder: Option<&str>, query: Option<&str>, trash: bool) -> Result<Vec<NoteRow>> {
        self.inner.store.lock().unwrap().list_notes(folder, query, trash)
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

    // ------------------------------------------------------------------ folders

    pub fn folders(&self) -> Result<Vec<Folder>> {
        let doc = self.doc(CATALOG)?;
        let LoroValue::Map(m) = doc.get_map("folders").get_deep_value() else { return Ok(vec![]) };
        let mut out: Vec<Folder> = m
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
                let created_at = match f.get("created_at") {
                    Some(LoroValue::I64(n)) => *n,
                    _ => 0,
                };
                Some(Folder { id: id.to_string(), name, created_at })
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    pub fn create_folder(&self, name: &str) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.edit(CATALOG, |doc| {
            let f = doc.get_map("folders").insert_container(&id, LoroMap::new())?;
            f.insert("name", name)?;
            f.insert("created_at", now_ms())?;
            Ok(())
        })?;
        Ok(id)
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

    /// Deletes a folder; its notes move to "All notes".
    pub fn delete_folder(&self, id: &str) -> Result<()> {
        let notes: Vec<String> = self
            .inner
            .store
            .lock()
            .unwrap()
            .list_notes(Some(id), None, false)?
            .into_iter()
            .chain(self.inner.store.lock().unwrap().list_notes(Some(id), None, true)?)
            .map(|n| n.id)
            .collect();
        self.edit(CATALOG, |doc| {
            Self::folder_entry(doc, id)?.insert("deleted", true)?;
            for n in &notes {
                Self::note_entry(doc, n)?.insert("folder", "")?;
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

    // ------------------------------------------------------------------ attachments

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

fn validate_doc_id(id: &str) -> Result<()> {
    let ok = id == CATALOG
        || id == GROUP
        || id == VAULT_DOC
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
