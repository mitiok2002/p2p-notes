//! The vault: notes encrypted with a vault key (VK).
//!
//! * VK is 256 random bits, stored only wrapped: by a key derived from the master password
//!   (Argon2id) and by the recovery key (12 or 24 BIP39 words). Both wraps, the salt and the KDF
//!   parameters live in the plaintext `vault` document, which syncs like any other.
//! * Every vault note is a Loro document `vnote:<uuid>`. It never touches disk or the network in
//!   plaintext: each change is a *packet* — the Loro bytes sealed with VK (XChaCha20-Poly1305),
//!   plus the version range it covers (`from`, `to`) in clear. The range is bound into the AEAD
//!   associated data together with the document id, so packets cannot be moved or relabelled.
//! * The clear ranges let a locked device take part in sync: it stores packets as they come,
//!   tells peers which operations it already holds, and forwards packets they miss.
//! * While unlocked, decrypted documents and their index live in memory only; locking drops them
//!   and wipes VK.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use loro::{Container, ExportMode, LoroDoc, LoroList, LoroMap, LoroText, LoroValue, ValueOrContainer, VersionVector};
use serde::{Deserialize, Serialize};
use tracing::warn;
use zeroize::Zeroizing;

use crate::{
    crypto::{self, KdfParams, Key},
    decode_vv, index, now_ms,
    store::{AttachmentRow, NoteRow},
    Core, Event, Origin,
};

/// Plaintext document with the wrapped keys and the list of purged vault notes.
pub const VAULT_DOC: &str = "vault";
pub const VNOTE_PREFIX: &str = "vnote:";
/// Packets of one document are merged into a snapshot when there are more than this.
const COMPACT_AFTER: usize = 30;
pub const DEFAULT_AUTOLOCK: Duration = Duration::from_secs(5 * 60);

const AAD_PW: &[u8] = b"notes-p2p vault key / password";
const AAD_REC: &[u8] = b"notes-p2p vault key / recovery";
const CTX_REC: &str = "notes-p2p 2026-12 vault recovery key";
const CTX_CHECK: &str = "notes-p2p 2026-12 vault key check";
const CTX_BACKUP: &str = "notes-p2p 2026-12 backup x25519";

pub fn vnote_doc_id(id: &str) -> String {
    format!("{VNOTE_PREFIX}{id}")
}

pub fn is_vault_doc(doc_id: &str) -> bool {
    doc_id.starts_with(VNOTE_PREFIX)
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultStatus {
    pub exists: bool,
    pub unlocked: bool,
    pub autolock_secs: u64,
}

/// The key material from the `vault` document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VaultKeys {
    pub salt: Vec<u8>,
    pub kdf: KdfParams,
    pub wrapped_pw: Vec<u8>,
    pub wrapped_rec: Vec<u8>,
    pub check: Vec<u8>,
    pub backup_pub: Vec<u8>,
}

impl VaultKeys {
    pub(crate) fn unwrap_password(&self, password: &str) -> Result<Key> {
        let kek = crypto::kdf(password, &self.salt, self.kdf)?;
        crypto::open_key(&kek, &self.wrapped_pw, AAD_PW).map_err(|_| anyhow!("Неверный мастер-пароль"))
    }

    fn unwrap_recovery(&self, words: &str) -> Result<Key> {
        let rk = recovery_key(words)?;
        crypto::open_key(&rk, &self.wrapped_rec, AAD_REC).map_err(|_| anyhow!("Ключ восстановления не подходит к этому сейфу"))
    }

    fn matches(&self, vk: &[u8; 32]) -> bool {
        self.check == key_check(vk)
    }
}

fn key_check(vk: &[u8; 32]) -> Vec<u8> {
    crypto::derive(CTX_CHECK, vk)[..16].to_vec()
}

fn recovery_key(words: &str) -> Result<Key> {
    let normalized = words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let m = bip39::Mnemonic::parse_normalized(&normalized)
        .map_err(|_| anyhow!("Ключ восстановления введён неверно: нужно 12 или 24 слова из списка"))?;
    let entropy = Zeroizing::new(m.to_entropy());
    if !matches!(entropy.len(), 16 | 32) {
        bail!("Ключ восстановления должен состоять из 12 или 24 слов");
    }
    Ok(crypto::derive(CTX_REC, &entropy))
}

fn gen_recovery_bytes<const N: usize>() -> Result<(String, Key)> {
    let entropy = Zeroizing::new(crypto::random_bytes::<N>());
    let words = bip39::Mnemonic::from_entropy(entropy.as_ref())?.to_string();
    let rk = crypto::derive(CTX_REC, entropy.as_ref());
    Ok((words, rk))
}

fn generate_recovery(word_count: u8) -> Result<(String, Key)> {
    match word_count {
        12 => gen_recovery_bytes::<16>(),
        24 => gen_recovery_bytes::<32>(),
        _ => bail!("Ключ восстановления должен состоять из 12 или 24 слов"),
    }
}

pub(crate) fn backup_secret(vk: &[u8; 32]) -> x25519_dalek::StaticSecret {
    x25519_dalek::StaticSecret::from(*crypto::derive(CTX_BACKUP, vk))
}

fn wrap_password(vk: &[u8; 32], password: &str, kdf: KdfParams) -> Result<(Vec<u8>, Vec<u8>)> {
    let salt = crypto::random_bytes::<16>().to_vec();
    let kek = crypto::kdf(password, &salt, kdf)?;
    Ok((salt, crypto::seal(&kek, vk, AAD_PW)))
}

// ---------------------------------------------------------------------------------- packets

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Packet {
    pub from: Vec<u8>,
    pub to: Vec<u8>,
    pub ct: Vec<u8>,
}

impl Packet {
    fn aad(doc_id: &str, from: &[u8], to: &[u8]) -> Vec<u8> {
        let mut aad = b"notes-p2p vault packet\0".to_vec();
        for part in [doc_id.as_bytes(), from, to] {
            aad.extend_from_slice(&(part.len() as u32).to_be_bytes());
            aad.extend_from_slice(part);
        }
        aad
    }

    pub fn seal(vk: &[u8; 32], doc_id: &str, from: &VersionVector, to: &VersionVector, plain: &[u8]) -> Vec<u8> {
        let (from, to) = (from.encode(), to.encode());
        let ct = crypto::seal(vk, plain, &Self::aad(doc_id, &from, &to));
        postcard::to_allocvec(&Packet { from, to, ct }).expect("encode packet")
    }

    pub fn decode(bytes: &[u8]) -> Result<Packet> {
        postcard::from_bytes(bytes).context("bad vault packet")
    }

    pub fn open(&self, vk: &[u8; 32], doc_id: &str) -> Result<Zeroizing<Vec<u8>>> {
        crypto::open(vk, &self.ct, &Self::aad(doc_id, &self.from, &self.to))
    }

    fn range(&self) -> (VersionVector, VersionVector) {
        (decode_vv(&self.from).unwrap_or_default(), decode_vv(&self.to).unwrap_or_default())
    }
}

/// The operations a set of packets holds without gaps: per peer, the longest run from 0.
fn coverage<'a>(ranges: impl Iterator<Item = (VersionVector, VersionVector)> + 'a) -> VersionVector {
    let mut spans: HashMap<u64, Vec<(i32, i32)>> = HashMap::new();
    for (from, to) in ranges {
        for (peer, end) in to.iter() {
            let start = from.get(peer).copied().unwrap_or(0);
            if *end > start {
                spans.entry(*peer).or_default().push((start, *end));
            }
        }
    }
    let mut out = VersionVector::new();
    for (peer, mut s) in spans {
        s.sort();
        let mut cur = 0;
        for (a, b) in s {
            if a > cur {
                break;
            }
            cur = cur.max(b);
        }
        if cur > 0 {
            out.insert(peer, cur);
        }
    }
    out
}

// ---------------------------------------------------------------------------------- open state

struct Entry {
    row: NoteRow,
    body: String,
    atts: Vec<AttachmentRow>,
}

pub(crate) struct OpenVault {
    vk: Key,
    docs: HashMap<String, LoroDoc>,
    entries: HashMap<String, Entry>,
    last_touch: HashMap<String, i64>,
    activity: Instant,
}

impl OpenVault {
    fn refresh(&mut self, note_id: &str) {
        let Some(doc) = self.docs.get(&vnote_doc_id(note_id)) else { return };
        let c = index::extract(note_id, doc);
        let meta = doc.get_map("meta").get_deep_value();
        let LoroValue::Map(m) = meta else { return };
        let i = |k: &str| match m.get(k) {
            Some(LoroValue::I64(n)) => Some(*n),
            Some(LoroValue::Double(n)) => Some(*n as i64),
            _ => None,
        };
        let local_updated = self.entries.get(note_id).map(|e| e.row.updated_at).unwrap_or(0);
        let mut tag_set: BTreeSet<String> = c.inline_tags.into_iter().collect();
        if let Some(LoroValue::Map(tm)) = m.get("tags") {
            for (k, v) in tm.iter() {
                let norm = index::normalize_tag(k);
                if norm.is_empty() {
                    continue;
                }
                match v {
                    LoroValue::Bool(true) => {
                        tag_set.insert(norm);
                    }
                    LoroValue::Bool(false) => {
                        tag_set.remove(&norm);
                    }
                    _ => {}
                }
            }
        }
        let has_pdf = c
            .attachments
            .iter()
            .any(|a| crate::store::is_pdf_attachment(&a.mime, &a.name));
        let first_img = c
            .attachments
            .iter()
            .find(|a| a.mime.to_ascii_lowercase().starts_with("image/"));
        let row = NoteRow {
            id: note_id.to_string(),
            folder_id: String::new(),
            title: c.title,
            snippet: c.snippet,
            created_at: i("created_at").unwrap_or(0),
            updated_at: i("updated_at").unwrap_or(0).max(local_updated),
            pinned: matches!(m.get("pinned"), Some(LoroValue::Bool(true))),
            deleted_at: i("deleted_at"),
            source: c.source,
            has_attachments: !c.attachments.is_empty(),
            has_pdf,
            tags: tag_set.into_iter().collect(),
            thumb_hash: first_img.map(|a| a.hash.clone()),
            thumb_key: first_img.map(|a| a.key.clone()),
            thumb_mime: first_img.map(|a| a.mime.clone()),
            pdf_match: None,
        };
        self.entries.insert(note_id.to_string(), Entry { row, body: c.body.to_lowercase(), atts: c.attachments });
    }
}

impl Core {
    // ------------------------------------------------------------------ keys

    pub fn vault_keys(&self) -> Result<Option<VaultKeys>> {
        let doc = self.doc(VAULT_DOC)?;
        let LoroValue::Map(root) = doc.get_map("vault").get_deep_value() else { return Ok(None) };
        let Some(LoroValue::Map(k)) = root.get("keys") else { return Ok(None) };
        let bin = |key: &str| match k.get(key) {
            Some(LoroValue::Binary(b)) => Ok(b.to_vec()),
            _ => Err(anyhow!("vault keys: {key} missing")),
        };
        let int = |key: &str| match k.get(key) {
            Some(LoroValue::I64(n)) => Ok(*n as u32),
            _ => Err(anyhow!("vault keys: {key} missing")),
        };
        Ok(Some(VaultKeys {
            salt: bin("salt")?,
            kdf: KdfParams { m_kib: int("m_kib")?, t: int("t")?, p: int("p")? },
            wrapped_pw: bin("wrapped_pw")?,
            wrapped_rec: bin("wrapped_rec")?,
            check: bin("check")?,
            backup_pub: bin("backup_pub")?,
        }))
    }

    fn write_keys(&self, k: &VaultKeys) -> Result<()> {
        // one container replaced as a whole: concurrent changes never mix halves of two key sets
        self.edit(VAULT_DOC, |doc| {
            let m = doc.get_map("vault").insert_container("keys", LoroMap::new())?;
            m.insert("salt", k.salt.clone())?;
            m.insert("m_kib", k.kdf.m_kib as i64)?;
            m.insert("t", k.kdf.t as i64)?;
            m.insert("p", k.kdf.p as i64)?;
            m.insert("wrapped_pw", k.wrapped_pw.clone())?;
            m.insert("wrapped_rec", k.wrapped_rec.clone())?;
            m.insert("check", k.check.clone())?;
            m.insert("backup_pub", k.backup_pub.clone())?;
            m.insert("updated_at", now_ms())?;
            Ok(())
        })
    }

    pub fn vault_status(&self) -> VaultStatus {
        VaultStatus {
            exists: self.vault_keys().ok().flatten().is_some(),
            unlocked: self.inner.vault.lock().unwrap().is_some(),
            autolock_secs: self.inner.vault_timeout.lock().unwrap().as_secs(),
        }
    }

    /// Creates the vault and opens it. Returns the 12-word recovery key, shown to the user once.
    pub fn vault_create(&self, password: &str) -> Result<String> {
        self.vault_create_with_words(password, KdfParams::DEFAULT, 12)
    }

    pub fn vault_create_with(&self, password: &str, kdf: KdfParams) -> Result<String> {
        self.vault_create_with_words(password, kdf, 12)
    }

    /// Creates the vault with a 12- or 24-word recovery key and opens it.
    pub fn vault_create_with_words(&self, password: &str, kdf: KdfParams, word_count: u8) -> Result<String> {
        if self.vault_keys()?.is_some() {
            bail!("Сейф уже создан");
        }
        if password.chars().count() < 8 {
            bail!("Мастер-пароль должен быть не короче 8 символов");
        }
        let (words, rk) = generate_recovery(word_count)?;
        let vk = crypto::random_key();
        let (salt, wrapped_pw) = wrap_password(&vk, password, kdf)?;
        let keys = VaultKeys {
            salt,
            kdf,
            wrapped_pw,
            wrapped_rec: crypto::seal(&rk, vk.as_ref(), AAD_REC),
            check: key_check(&vk),
            backup_pub: x25519_dalek::PublicKey::from(&backup_secret(&vk)).as_bytes().to_vec(),
        };
        self.write_keys(&keys)?;
        self.vault_open_with(vk)?;
        Ok(words)
    }

    /// Generates a new recovery key (12 or 24 words) for the vault, invalidating the old one.
    pub fn vault_regenerate_recovery(&self, password: &str, word_count: u8) -> Result<String> {
        let mut keys = self.require_keys()?;
        let vk = keys.unwrap_password(password)?;
        let (words, rk) = generate_recovery(word_count)?;
        keys.wrapped_rec = crypto::seal(&rk, vk.as_ref(), AAD_REC);
        self.write_keys(&keys)?;
        Ok(words)
    }

    fn require_keys(&self) -> Result<VaultKeys> {
        self.vault_keys()?.ok_or_else(|| anyhow!("Сейф ещё не создан"))
    }

    pub fn vault_unlock(&self, password: &str) -> Result<()> {
        let vk = self.require_keys()?.unwrap_password(password)?;
        self.vault_open_with(vk)
    }

    /// Opens the vault with the recovery key and sets a new master password.
    pub fn vault_unlock_recovery(&self, words: &str, new_password: &str) -> Result<()> {
        let mut keys = self.require_keys()?;
        let vk = keys.unwrap_recovery(words)?;
        if new_password.chars().count() < 8 {
            bail!("Мастер-пароль должен быть не короче 8 символов");
        }
        (keys.salt, keys.wrapped_pw) = wrap_password(&vk, new_password, keys.kdf)?;
        self.write_keys(&keys)?;
        self.vault_open_with(vk)
    }

    /// Re-wraps VK under a new password; the notes themselves are untouched.
    pub fn vault_change_password(&self, old: &str, new: &str) -> Result<()> {
        let mut keys = self.require_keys()?;
        let vk = keys.unwrap_password(old)?;
        if new.chars().count() < 8 {
            bail!("Мастер-пароль должен быть не короче 8 символов");
        }
        (keys.salt, keys.wrapped_pw) = wrap_password(&vk, new, keys.kdf)?;
        self.write_keys(&keys)
    }

    /// Opens the vault with VK itself (kept by the platform behind biometrics).
    pub fn vault_unlock_with_key(&self, key: &[u8]) -> Result<()> {
        let arr: [u8; 32] = key.try_into().map_err(|_| anyhow!("bad key"))?;
        let vk = Zeroizing::new(arr);
        if !self.require_keys()?.matches(&vk) {
            bail!("Сохранённый ключ больше не подходит — откройте сейф мастер-паролем");
        }
        self.vault_open_with(vk)
    }

    /// VK of the open vault, for the platform's biometric keystore.
    pub fn vault_key(&self) -> Result<Zeroizing<Vec<u8>>> {
        let v = self.inner.vault.lock().unwrap();
        let open = v.as_ref().ok_or_else(|| anyhow!("Сейф закрыт"))?;
        Ok(Zeroizing::new(open.vk.to_vec()))
    }

    fn vault_open_with(&self, vk: Key) -> Result<()> {
        let purged = self.vault_purged();
        let mut open = OpenVault {
            vk,
            docs: HashMap::new(),
            entries: HashMap::new(),
            last_touch: HashMap::new(),
            activity: Instant::now(),
        };
        let ids = self.inner.store.lock().unwrap().vpacket_doc_ids()?;
        for doc_id in ids {
            let Some(note_id) = doc_id.strip_prefix(VNOTE_PREFIX) else { continue };
            if purged.contains(note_id) {
                self.inner.store.lock().unwrap().vpackets_delete_doc(&doc_id)?;
                continue;
            }
            let packets = self.inner.store.lock().unwrap().vpackets(&doc_id)?;
            let mut plains = Vec::new();
            let mut parsed = Vec::new();
            for (pid, bytes) in &packets {
                match Packet::decode(bytes).and_then(|p| {
                    let plain = p.open(&open.vk, &doc_id)?;
                    Ok((p, plain))
                }) {
                    Ok((p, plain)) => {
                        plains.push(plain.to_vec());
                        parsed.push((*pid, p));
                    }
                    Err(e) => warn!(%doc_id, "skipping vault packet: {e:#}"),
                }
            }
            if plains.is_empty() {
                continue;
            }
            let doc = LoroDoc::new();
            if let Err(e) = doc.import_batch(&plains) {
                warn!(%doc_id, "vault doc import failed: {e:#}");
                continue;
            }
            if parsed.len() > COMPACT_AFTER {
                self.compact(&open.vk, &doc_id, &doc, &parsed)?;
            }
            open.docs.insert(doc_id.clone(), doc);
            open.refresh(note_id);
        }
        *self.inner.vault.lock().unwrap() = Some(open);
        self.emit(Event::VaultChanged);
        self.request_missing_blobs();
        Ok(())
    }

    /// Replaces the packets the document fully contains with one snapshot packet.
    fn compact(&self, vk: &[u8; 32], doc_id: &str, doc: &LoroDoc, packets: &[(i64, Packet)]) -> Result<()> {
        let vv = doc.oplog_vv();
        let remove: Vec<i64> = packets
            .iter()
            .filter(|(_, p)| vv.includes_vv(&p.range().1))
            .map(|(id, _)| *id)
            .collect();
        if remove.len() < 2 {
            return Ok(());
        }
        let snap = doc.export(ExportMode::Snapshot)?;
        let pkt = Packet::seal(vk, doc_id, &VersionVector::new(), &vv, &snap);
        self.inner.store.lock().unwrap().vpackets_replace(doc_id, &remove, &pkt)
    }

    pub fn vault_lock(&self) {
        let open = self.inner.vault.lock().unwrap().take();
        if let Some(open) = open {
            for (doc_id, doc) in &open.docs {
                // bind first: an `if let` keeps the store guard alive for its whole body
                let packets = self.inner.store.lock().unwrap().vpackets(doc_id);
                if let Ok(packets) = packets {
                    if packets.len() > COMPACT_AFTER {
                        let parsed: Vec<(i64, Packet)> = packets
                            .iter()
                            .filter_map(|(id, b)| Packet::decode(b).ok().map(|p| (*id, p)))
                            .collect();
                        if let Err(e) = self.compact(&open.vk, doc_id, doc, &parsed) {
                            warn!(%doc_id, "compaction failed: {e:#}");
                        }
                    }
                }
            }
            drop(open); // VK is zeroized on drop
            self.emit(Event::VaultLocked);
        }
    }

    /// Marks user activity in the vault (resets the auto-lock timer).
    pub fn vault_touch(&self) {
        if let Some(o) = self.inner.vault.lock().unwrap().as_mut() {
            o.activity = Instant::now();
        }
    }

    pub fn vault_set_autolock(&self, secs: u64) -> Result<()> {
        let secs = secs.clamp(30, 24 * 3600);
        *self.inner.vault_timeout.lock().unwrap() = Duration::from_secs(secs);
        self.inner.store.lock().unwrap().meta_set("vault_autolock_secs", &secs.to_be_bytes())
    }

    pub(crate) fn load_autolock(&self) {
        let secs = self
            .inner
            .store
            .lock()
            .unwrap()
            .meta_get("vault_autolock_secs")
            .ok()
            .flatten()
            .and_then(|b| b.try_into().ok().map(u64::from_be_bytes));
        if let Some(s) = secs {
            *self.inner.vault_timeout.lock().unwrap() = Duration::from_secs(s);
        }
    }

    /// Locks the vault after the configured idle time. Called periodically.
    pub fn vault_autolock_check(&self) {
        let timeout = *self.inner.vault_timeout.lock().unwrap();
        let idle = self.inner.vault.lock().unwrap().as_ref().map(|o| o.activity.elapsed());
        if idle.is_some_and(|i| i > timeout) {
            self.vault_lock();
        }
    }

    // ------------------------------------------------------------------ notes

    fn with_open<T>(&self, f: impl FnOnce(&mut OpenVault) -> Result<T>) -> Result<T> {
        let mut v = self.inner.vault.lock().unwrap();
        let open = v.as_mut().ok_or_else(|| anyhow!("Сейф закрыт"))?;
        open.activity = Instant::now();
        f(open)
    }

    pub fn vault_list(&self, query: Option<&str>, trash: bool) -> Result<Vec<NoteRow>> {
        let words: Vec<String> = query
            .unwrap_or("")
            .split_whitespace()
            .map(|w| w.to_lowercase())
            .collect();
        self.with_open(|o| {
            let mut rows: Vec<NoteRow> = o
                .entries
                .values()
                .filter(|e| e.row.deleted_at.is_some() == trash)
                .filter(|e| {
                    let title = e.row.title.to_lowercase();
                    words.iter().all(|w| title.contains(w) || e.body.contains(w))
                })
                .map(|e| e.row.clone())
                .collect();
            rows.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at)));
            Ok(rows)
        })
    }

    pub fn vault_create_note(&self) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.vault_change(&id, true, |doc| {
            let m = doc.get_map("meta");
            let now = now_ms();
            m.insert("created_at", now)?;
            m.insert("updated_at", now)?;
            m.insert("pinned", false)?;
            Ok(())
        })?;
        Ok(id)
    }

    /// Builds a whole vault note at once (imports).
    pub(crate) fn vault_create_note_with(&self, f: impl FnOnce(&LoroDoc) -> Result<()>) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.vault_change(&id, true, |doc| {
            let m = doc.get_map("meta");
            let now = now_ms();
            m.insert("created_at", now)?;
            m.insert("updated_at", now)?;
            m.insert("pinned", false)?;
            f(doc)
        })?;
        Ok(id)
    }

    pub fn vault_note_snapshot(&self, note_id: &str) -> Result<Vec<u8>> {
        self.with_open(|o| {
            let doc = o.docs.get(&vnote_doc_id(note_id)).ok_or_else(|| anyhow!("Заметка не найдена"))?;
            Ok(doc.export(ExportMode::Snapshot)?)
        })
    }

    /// An edit from the editor.
    pub fn vault_push_update(&self, note_id: &str, bytes: &[u8]) -> Result<()> {
        self.vault_change(note_id, false, |doc| {
            doc.import(bytes).context("import vault edit")?;
            Ok(())
        })
    }

    fn set_vault_meta(&self, note_id: &str, key: &str, value: LoroValue) -> Result<()> {
        self.vault_change(note_id, false, |doc| {
            doc.get_map("meta").insert(key, value)?;
            Ok(())
        })
    }

    pub fn vault_pin(&self, note_id: &str, pinned: bool) -> Result<()> {
        self.set_vault_meta(note_id, "pinned", pinned.into())
    }

    pub fn vault_set_note_source(&self, id: &str, source: &str) -> Result<()> {
        self.set_vault_meta(id, "source", source.into())
    }

    pub fn vault_delete(&self, note_id: &str) -> Result<()> {
        self.set_vault_meta(note_id, "deleted_at", now_ms().into())
    }

    pub fn vault_restore(&self, note_id: &str) -> Result<()> {
        self.set_vault_meta(note_id, "deleted_at", LoroValue::Null)
    }

    /// Erases a vault note on every device.
    pub fn vault_purge(&self, note_id: &str) -> Result<()> {
        self.edit(VAULT_DOC, |doc| {
            doc.get_map("purged").insert(note_id, true)?;
            Ok(())
        })
    }

    pub fn vault_add_note_tag(&self, note_id: &str, tag: &str) -> Result<()> {
        let tag = index::normalize_tag(tag);
        if tag.is_empty() {
            bail!("Тег не может быть пустым");
        }
        self.vault_change(note_id, false, |doc| {
            let tags = doc.get_map("meta").ensure_mergeable_map("tags")?;
            tags.insert(&tag, true)?;
            Ok(())
        })
    }

    pub fn vault_remove_note_tag(&self, note_id: &str, tag: &str) -> Result<()> {
        let tag = index::normalize_tag(tag);
        if tag.is_empty() {
            return Ok(());
        }
        self.vault_change(note_id, false, |doc| {
            let tags = doc.get_map("meta").ensure_mergeable_map("tags")?;
            tags.insert(&tag, false)?;
            Ok(())
        })
    }

    pub fn move_note_to_vault(&self, note_id: &str) -> Result<String> {
        let _ = self.require_keys()?;
        let _ = self.vault_key()?;

        let catalog = self.doc(crate::CATALOG)?;
        let entry = Self::note_entry(&catalog, note_id)?;
        if matches!(
            entry.get("purged"),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        ) {
            bail!("note {note_id} not found");
        }
        let meta = entry.get_deep_value();
        let (created_at, updated_at, pinned, explicit_tags) = match meta {
            LoroValue::Map(m) => {
                let i = |k: &str| match m.get(k) {
                    Some(LoroValue::I64(n)) => Some(*n),
                    Some(LoroValue::Double(n)) => Some(*n as i64),
                    _ => None,
                };
                let pinned = matches!(m.get("pinned"), Some(LoroValue::Bool(true)));
                let mut tags = Vec::new();
                if let Some(LoroValue::Map(tm)) = m.get("tags") {
                    for (k, v) in tm.iter() {
                        if matches!(v, LoroValue::Bool(true)) {
                            let norm = index::normalize_tag(k);
                            if !norm.is_empty() {
                                tags.push(norm);
                            }
                        }
                    }
                }
                (i("created_at"), i("updated_at"), pinned, tags)
            }
            _ => (None, None, false, Vec::new()),
        };

        let src_doc = self.doc(&crate::note_doc_id(note_id))?;
        let new_id = self.vault_create_note_with(|dst| {
            let meta_map = dst.get_map("meta");
            if let Some(ca) = created_at {
                meta_map.insert("created_at", ca)?;
            }
            if let Some(ua) = updated_at {
                meta_map.insert("updated_at", ua)?;
            }
            meta_map.insert("pinned", pinned)?;
            if let Some(ValueOrContainer::Value(LoroValue::String(s))) =
                src_doc.get_map("meta").get("source")
            {
                meta_map.insert("source", s.as_str())?;
            }
            if !explicit_tags.is_empty() {
                let tm = meta_map.ensure_mergeable_map("tags")?;
                for t in &explicit_tags {
                    tm.insert(t, true)?;
                }
            }
            copy_loro_map(&src_doc.get_map("doc"), &dst.get_map("doc"))?;
            Ok(())
        })?;

        self.purge_note(note_id)?;
        Ok(new_id)
    }

    /// Applies a local change to a vault note, seals it into a packet, stores and sends it.
    fn vault_change(&self, note_id: &str, create: bool, f: impl FnOnce(&LoroDoc) -> Result<()>) -> Result<()> {
        let doc_id = vnote_doc_id(note_id);
        let packet = self.with_open(|o| {
            if !create && !o.docs.contains_key(&doc_id) {
                bail!("Заметка не найдена");
            }
            let doc = o.docs.entry(doc_id.clone()).or_insert_with(LoroDoc::new).clone();
            let before = doc.oplog_vv();
            f(&doc)?;
            doc.commit();
            if doc.oplog_vv() == before {
                return Ok(None);
            }
            // bump updated_at at most once a minute; the local list sorts by the newest edit anyway
            let now = now_ms();
            if !create && o.last_touch.get(note_id).is_none_or(|&t| now - t > 60_000) {
                o.last_touch.insert(note_id.to_string(), now);
                doc.get_map("meta").insert("updated_at", now)?;
                doc.commit();
            }
            let after = doc.oplog_vv();
            let bytes = doc.export(ExportMode::updates(&before))?;
            let packet = Packet::seal(&o.vk, &doc_id, &before, &after, &bytes);
            self.inner.store.lock().unwrap().vpacket_add(&doc_id, &packet)?;
            o.refresh(note_id);
            if let Some(e) = o.entries.get_mut(note_id) {
                e.row.updated_at = e.row.updated_at.max(now);
            }
            Ok(Some(packet))
        })?;
        if let Some(p) = packet {
            self.emit(Event::VaultChanged);
            if let Some(s) = self.inner.sync.get() {
                s.broadcast(&doc_id, &p, None);
            }
            self.request_missing_blobs();
        }
        Ok(())
    }

    // ------------------------------------------------------------------ sync

    fn vault_purged(&self) -> HashSet<String> {
        let Ok(doc) = self.doc(VAULT_DOC) else { return HashSet::new() };
        match doc.get_map("purged").get_deep_value() {
            LoroValue::Map(m) => m.keys().cloned().collect(),
            _ => HashSet::new(),
        }
    }

    /// The `vault` document changed: apply purges and tell the UI.
    pub(crate) fn vault_meta_changed(&self) -> Result<()> {
        let purged = self.vault_purged();
        {
            let mut v = self.inner.vault.lock().unwrap();
            let store = self.inner.store.lock().unwrap();
            for doc_id in store.vpacket_doc_ids()? {
                if doc_id.strip_prefix(VNOTE_PREFIX).is_some_and(|id| purged.contains(id)) {
                    store.vpackets_delete_doc(&doc_id)?;
                }
            }
            if let Some(o) = v.as_mut() {
                for id in &purged {
                    o.docs.remove(&vnote_doc_id(id));
                    o.entries.remove(id);
                }
            }
        }
        self.emit(Event::VaultChanged);
        Ok(())
    }

    fn coverage_of(&self, doc_id: &str) -> Result<VersionVector> {
        let packets = self.inner.store.lock().unwrap().vpackets(doc_id)?;
        Ok(coverage(packets.iter().filter_map(|(_, b)| Packet::decode(b).ok()).map(|p| p.range())))
    }

    /// (doc_id, operations held) for every vault note, for the sync hello.
    pub(crate) fn vault_versions(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let ids = self.inner.store.lock().unwrap().vpacket_doc_ids()?;
        ids.into_iter().map(|id| Ok((id.clone(), self.coverage_of(&id)?.encode()))).collect()
    }

    /// Packets a peer that holds `theirs` is missing.
    pub(crate) fn vault_packets_for(&self, doc_id: &str, theirs: Option<&VersionVector>) -> Result<Vec<Vec<u8>>> {
        let theirs = theirs.cloned().unwrap_or_default();
        let packets = self.inner.store.lock().unwrap().vpackets(doc_id)?;
        let mut out = Vec::new();
        let fresh = {
            let v = self.inner.vault.lock().unwrap();
            v.as_ref().and_then(|o| o.docs.get(doc_id).map(|d| (d.clone(), o.vk.clone())))
        };
        let covered = match &fresh {
            // unlocked: one fresh packet with exactly what they lack
            Some((doc, vk)) => {
                let vv = doc.oplog_vv();
                if !theirs.includes_vv(&vv) {
                    let bytes = doc.export(ExportMode::updates(&theirs))?;
                    out.push(Packet::seal(vk, doc_id, &theirs, &vv, &bytes));
                }
                vv
            }
            None => VersionVector::new(),
        };
        for (_, bytes) in packets {
            let Ok(p) = Packet::decode(&bytes) else { continue };
            let to = p.range().1;
            if !theirs.includes_vv(&to) && !covered.includes_vv(&to) {
                out.push(bytes);
            }
        }
        Ok(out)
    }

    /// A packet from a peer (or a backup).
    pub(crate) fn vault_receive(&self, doc_id: &str, bytes: &[u8], origin: Origin) -> Result<bool> {
        let note_id = doc_id.strip_prefix(VNOTE_PREFIX).ok_or_else(|| anyhow!("not a vault doc"))?;
        if self.vault_purged().contains(note_id) {
            return Ok(false);
        }
        let packet = Packet::decode(bytes)?;
        let (_, to) = packet.range();
        if self.coverage_of(doc_id)?.includes_vv(&to) {
            return Ok(false);
        }
        let mut update = None;
        {
            let mut v = self.inner.vault.lock().unwrap();
            match v.as_mut() {
                Some(o) => {
                    let plain = packet.open(&o.vk, doc_id).context("vault packet does not decrypt")?;
                    self.inner.store.lock().unwrap().vpacket_add(doc_id, bytes)?;
                    let doc = o.docs.entry(doc_id.to_string()).or_insert_with(LoroDoc::new).clone();
                    let before = doc.oplog_vv();
                    doc.import(&plain)?;
                    if doc.oplog_vv() != before {
                        o.refresh(note_id);
                        update = Some(plain.to_vec());
                    }
                }
                None => self.inner.store.lock().unwrap().vpacket_add(doc_id, bytes)?,
            }
        }
        if let Some(data) = update {
            if matches!(origin, Origin::Peer(_)) {
                self.emit(Event::VaultNoteUpdated { id: note_id.to_string(), data });
            }
            self.emit(Event::VaultChanged);
            self.request_missing_blobs();
        }
        if let Some(s) = self.inner.sync.get() {
            let except = match origin {
                Origin::Peer(p) => Some(p),
                _ => None,
            };
            s.broadcast(doc_id, bytes, except);
        }
        Ok(true)
    }

    /// Attachments of open vault notes (their blobs are fetched only while unlocked).
    pub(crate) fn vault_attachments(&self) -> Vec<AttachmentRow> {
        self.inner
            .vault
            .lock()
            .unwrap()
            .as_ref()
            .map(|o| o.entries.values().flat_map(|e| e.atts.clone()).collect())
            .unwrap_or_default()
    }

    pub(crate) fn vault_references_blob(&self, hash: &str) -> bool {
        self.inner
            .vault
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|o| o.entries.values().any(|e| e.atts.iter().any(|a| a.hash == hash)))
    }
}

fn copy_loro_map(src: &LoroMap, dst: &LoroMap) -> Result<()> {
    let keys: Vec<String> = src.keys().map(|k| k.to_string()).collect();
    for k in keys {
        match src.get(&k) {
            Some(ValueOrContainer::Value(v)) => {
                dst.insert(&k, v)?;
            }
            Some(ValueOrContainer::Container(c)) => match c {
                Container::Map(m) => {
                    let dm = dst.insert_container(&k, LoroMap::new())?;
                    copy_loro_map(&m, &dm)?;
                }
                Container::List(l) => {
                    let dl = dst.insert_container(&k, LoroList::new())?;
                    copy_loro_list(&l, &dl)?;
                }
                Container::Text(t) => {
                    let dt = dst.insert_container(&k, LoroText::new())?;
                    dt.apply_delta(&t.to_delta())?;
                }
                other => {
                    dst.insert(&k, ValueOrContainer::Container(other).get_deep_value())?;
                }
            },
            None => {}
        }
    }
    Ok(())
}

fn copy_loro_list(src: &LoroList, dst: &LoroList) -> Result<()> {
    for i in 0..src.len() {
        match src.get(i) {
            Some(ValueOrContainer::Value(v)) => {
                dst.push(v)?;
            }
            Some(ValueOrContainer::Container(c)) => match c {
                Container::Map(m) => {
                    let dm = dst.push_container(LoroMap::new())?;
                    copy_loro_map(&m, &dm)?;
                }
                Container::List(l) => {
                    let dl = dst.push_container(LoroList::new())?;
                    copy_loro_list(&l, &dl)?;
                }
                Container::Text(t) => {
                    let dt = dst.push_container(LoroText::new())?;
                    dt.apply_delta(&t.to_delta())?;
                }
                other => {
                    dst.push(ValueOrContainer::Container(other).get_deep_value())?;
                }
            },
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vv(pairs: &[(u64, i32)]) -> VersionVector {
        let mut v = VersionVector::new();
        for (p, c) in pairs {
            v.insert(*p, *c);
        }
        v
    }

    #[test]
    fn coverage_stops_at_gaps() {
        let ranges = vec![
            (vv(&[]), vv(&[(1, 5)])),
            (vv(&[(1, 5)]), vv(&[(1, 9), (2, 3)])),
            (vv(&[(1, 12)]), vv(&[(1, 20)])), // gap 9..12
        ];
        let c = coverage(ranges.into_iter());
        assert_eq!(c.get(&1), Some(&9));
        assert_eq!(c.get(&2), Some(&3));
    }

    #[test]
    fn recovery_words_roundtrip() {
        for (len, count) in [(16usize, 12usize), (32, 24)] {
            let entropy = vec![9u8; len];
            let words = bip39::Mnemonic::from_entropy(&entropy).unwrap().to_string();
            assert_eq!(words.split(' ').count(), count);
            let a = recovery_key(&words).unwrap();
            let b = recovery_key(&format!("  {}  ", words.to_uppercase().replace(' ', "\n"))).unwrap();
            assert_eq!(*a, *b);
        }
        assert!(recovery_key("abandon abandon").is_err());
    }

    fn test_core(dir: &std::path::Path) -> Core {
        Core::open(&crate::Config {
            data_dir: dir.to_path_buf(),
            device_name: "test".to_string(),
            public_network: false,
            db_key: None,
        })
        .unwrap()
    }

    #[test]
    fn create_with_12_and_24_words_and_unlock_recovery() {
        let dir12 = tempfile::tempdir().unwrap();
        let c12 = test_core(dir12.path());
        let words12 = c12.vault_create_with_words("master password 12", KdfParams::TEST, 12).unwrap();
        assert_eq!(words12.split(' ').count(), 12);
        let note12 = c12.vault_create_note().unwrap();
        c12.vault_lock();
        c12.vault_unlock_recovery(&words12, "new password 12").unwrap();
        assert!(c12.vault_note_snapshot(&note12).is_ok());

        let dir24 = tempfile::tempdir().unwrap();
        let c24 = test_core(dir24.path());
        assert!(c24.vault_create_with_words("master password 24", KdfParams::TEST, 18).is_err());
        let words24 = c24.vault_create_with_words("master password 24", KdfParams::TEST, 24).unwrap();
        assert_eq!(words24.split(' ').count(), 24);
        let note24 = c24.vault_create_note().unwrap();
        c24.vault_lock();
        c24.vault_unlock_recovery(&words24, "new password 24").unwrap();
        assert!(c24.vault_note_snapshot(&note24).is_ok());
    }

    #[test]
    fn regenerate_recovery_switches_word_count_and_invalidates_old() {
        let dir = tempfile::tempdir().unwrap();
        let c = test_core(dir.path());
        let pw = "correct horse battery";
        let words24 = c.vault_create_with_words(pw, KdfParams::TEST, 24).unwrap();
        assert_eq!(words24.split(' ').count(), 24);
        let note_id = c.vault_create_note().unwrap();

        // Wrong password or invalid word count fails
        assert!(c.vault_regenerate_recovery("wrong password", 12).is_err());
        assert!(c.vault_regenerate_recovery(pw, 15).is_err());

        // 24 -> 12
        let words12 = c.vault_regenerate_recovery(pw, 12).unwrap();
        assert_eq!(words12.split(' ').count(), 12);
        c.vault_lock();
        assert!(c.vault_unlock_recovery(&words24, "another password 1").is_err());
        c.vault_unlock_recovery(&words12, "another password 1").unwrap();
        assert!(c.vault_note_snapshot(&note_id).is_ok());

        // 12 -> 24
        let words24_new = c.vault_regenerate_recovery("another password 1", 24).unwrap();
        assert_eq!(words24_new.split(' ').count(), 24);
        c.vault_lock();
        assert!(c.vault_unlock_recovery(&words12, "another password 2").is_err());
        c.vault_unlock_recovery(&words24_new, "another password 2").unwrap();
        assert!(c.vault_note_snapshot(&note_id).is_ok());
    }
}
