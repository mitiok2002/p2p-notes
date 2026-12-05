//! Encrypted backups: every document, every vault packet and every attachment in one file.
//!
//! Writing a backup needs no password: the archive key is a random file key (FK) sealed to the
//! vault's backup public key (X25519, derived from VK). Restoring needs the master password,
//! which opens VK from the key copy stored in the header, and VK gives the backup private key.
//! So automatic backups can run while the vault is locked, yet only the master password (or the
//! recovery key) opens them.
//!
//! Layout: `NPBACKUP1\n`, a length-prefixed header (postcard), then length-prefixed records.
//! Each record is sealed with FK; the associated data carries its index, and the last record
//! states how many came before it, so reordering, dropping or truncating is detected.

use std::{
    fs,
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, Context, Result};
use loro::{ExportMode, LoroDoc};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    crypto,
    vault::{backup_secret, VaultKeys},
    Core, Origin,
};

const MAGIC: &[u8] = b"NPBACKUP1\n";
const BLOB_PART: usize = 4 * 1024 * 1024;
const MAX_RECORD: usize = 64 * 1024 * 1024;
const CTX_WRAP: &str = "notes-p2p 2026-12 backup file key";
pub const EXTENSION: &str = "npbackup";
const AUTO_PREFIX: &str = "Notes P2P ";
const AUTO_KEEP: usize = 6;

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    created_at: i64,
    keys: VaultKeys,
    eph_pub: Vec<u8>,
    wrapped_fk: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
enum Rec {
    Doc { id: String, snapshot: Vec<u8> },
    Packet { doc_id: String, data: Vec<u8> },
    BlobPart { hash: String, offset: u64, data: Vec<u8>, last: bool },
    End { count: u64 },
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BackupStats {
    pub docs: usize,
    pub vault_packets: usize,
    pub blobs: usize,
    pub bytes: u64,
}

fn wrap_key(shared: &[u8; 32], eph_pub: &[u8], backup_pub: &[u8]) -> crypto::Key {
    let mut m = Zeroizing::new(shared.to_vec());
    m.extend_from_slice(eph_pub);
    m.extend_from_slice(backup_pub);
    crypto::derive(CTX_WRAP, &m)
}

fn rec_aad(index: u64) -> Vec<u8> {
    let mut a = b"notes-p2p backup record\0".to_vec();
    a.extend_from_slice(&index.to_be_bytes());
    a
}

struct Writer<W: Write> {
    out: W,
    fk: crypto::Key,
    index: u64,
}

impl<W: Write> Writer<W> {
    fn put(&mut self, rec: &Rec) -> Result<()> {
        let plain = Zeroizing::new(postcard::to_allocvec(rec)?);
        let sealed = crypto::seal(&self.fk, &plain, &rec_aad(self.index));
        self.out.write_all(&(sealed.len() as u32).to_be_bytes())?;
        self.out.write_all(&sealed)?;
        self.index += 1;
        Ok(())
    }
}

fn read_chunk(r: &mut impl Read) -> Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_RECORD {
        bail!("Файл повреждён");
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|_| anyhow!("Резервная копия обрезана"))?;
    Ok(Some(buf))
}

impl Core {
    /// Writes a backup to `path`. Needs a vault (its backup key), but not an open one.
    pub fn write_backup(&self, path: &Path) -> Result<BackupStats> {
        let keys = self
            .vault_keys()?
            .ok_or_else(|| anyhow!("Сначала создайте сейф: резервная копия шифруется его мастер-паролем"))?;
        let backup_pub: [u8; 32] =
            keys.backup_pub.as_slice().try_into().map_err(|_| anyhow!("bad backup key"))?;
        let eph = x25519_dalek::StaticSecret::random_from_rng(rand::rngs::OsRng);
        let eph_pub = x25519_dalek::PublicKey::from(&eph).as_bytes().to_vec();
        let shared = Zeroizing::new(*eph.diffie_hellman(&backup_pub.into()).as_bytes());
        let fk = crypto::random_key();
        let wrapped_fk = crypto::seal(&wrap_key(&shared, &eph_pub, &backup_pub), fk.as_ref(), b"fk");
        let header = Header { version: 1, created_at: crate::now_ms(), keys, eph_pub, wrapped_fk };

        let tmp = path.with_extension("tmp");
        let file = fs::File::create(&tmp).with_context(|| format!("create {}", tmp.display()))?;
        let mut w = Writer { out: BufWriter::new(file), fk, index: 0 };
        w.out.write_all(MAGIC)?;
        let h = postcard::to_allocvec(&header)?;
        w.out.write_all(&(h.len() as u32).to_be_bytes())?;
        w.out.write_all(&h)?;

        let mut stats = BackupStats::default();
        let docs = self.inner.store.lock().unwrap().docs_all()?;
        for (id, snapshot, updates) in docs {
            let doc = LoroDoc::new();
            if let Some(s) = snapshot {
                doc.import(&s)?;
            }
            if !updates.is_empty() {
                doc.import_batch(&updates)?;
            }
            w.put(&Rec::Doc { id, snapshot: doc.export(ExportMode::Snapshot)? })?;
            stats.docs += 1;
        }
        let packets = self.inner.store.lock().unwrap().vpackets_all()?;
        for (doc_id, data) in packets {
            w.put(&Rec::Packet { doc_id, data })?;
            stats.vault_packets += 1;
        }
        for hash in self.blobs().list()? {
            let mut offset = 0u64;
            loop {
                let (data, last) = self.blobs().read_encrypted(&hash, offset, BLOB_PART)?;
                let len = data.len() as u64;
                w.put(&Rec::BlobPart { hash: hash.clone(), offset, data, last })?;
                offset += len;
                if last {
                    break;
                }
            }
            stats.blobs += 1;
        }
        let count = w.index;
        w.put(&Rec::End { count })?;
        let file = w.out.into_inner().map_err(|e| anyhow!("write backup: {e}"))?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        stats.bytes = fs::metadata(path)?.len();
        Ok(stats)
    }

    /// Merges a backup into this device. The vault inside must be the same as this device's
    /// vault, or this device must have none yet.
    pub fn restore_backup(&self, path: &Path, password: &str) -> Result<BackupStats> {
        let mut r = BufReader::new(fs::File::open(path).with_context(|| format!("open {}", path.display()))?);
        let mut magic = vec![0u8; MAGIC.len()];
        r.read_exact(&mut magic).map_err(|_| anyhow!("Это не резервная копия Notes P2P"))?;
        if magic != MAGIC {
            bail!("Это не резервная копия Notes P2P");
        }
        let h = read_chunk(&mut r)?.ok_or_else(|| anyhow!("Файл повреждён"))?;
        let header: Header = postcard::from_bytes(&h).map_err(|_| anyhow!("Файл повреждён"))?;
        if header.version != 1 {
            bail!("Резервная копия сделана более новой версией приложения");
        }
        if let Some(local) = self.vault_keys()? {
            if local.check != header.keys.check {
                bail!("На этом устройстве другой сейф — восстановить в него эту копию нельзя");
            }
        }
        let vk = header.keys.unwrap_password(password)?;
        let secret = backup_secret(&vk);
        let eph_pub: [u8; 32] = header.eph_pub.as_slice().try_into().map_err(|_| anyhow!("Файл повреждён"))?;
        let shared = Zeroizing::new(*secret.diffie_hellman(&eph_pub.into()).as_bytes());
        let wk = wrap_key(&shared, &header.eph_pub, &header.keys.backup_pub);
        let fk = crypto::open_key(&wk, &header.wrapped_fk, b"fk").map_err(|_| anyhow!("Файл повреждён"))?;

        let mut stats = BackupStats::default();
        let mut index = 0u64;
        let mut ended = false;
        while let Some(chunk) = read_chunk(&mut r)? {
            if ended {
                bail!("Файл повреждён");
            }
            let plain = crypto::open(&fk, &chunk, &rec_aad(index)).map_err(|_| anyhow!("Файл повреждён"))?;
            let rec: Rec = postcard::from_bytes(&plain).map_err(|_| anyhow!("Файл повреждён"))?;
            match rec {
                Rec::Doc { id, snapshot } => {
                    self.apply_update(&id, &snapshot, Origin::Import)?;
                    stats.docs += 1;
                }
                Rec::Packet { doc_id, data } => {
                    self.apply_update(&doc_id, &data, Origin::Import)?;
                    stats.vault_packets += 1;
                }
                Rec::BlobPart { hash, offset, data, last } => {
                    if !self.blobs().has(&hash) {
                        if offset == 0 {
                            let _ = fs::remove_file(self.blobs().part_path(&hash));
                        }
                        if self.blobs().write_part(&hash, offset, &data, last)? {
                            stats.blobs += 1;
                            self.blob_arrived(&hash);
                        }
                    }
                }
                Rec::End { count } => {
                    if count != index {
                        bail!("Файл повреждён");
                    }
                    ended = true;
                }
            }
            index += 1;
        }
        if !ended {
            bail!("Резервная копия обрезана — часть данных могла не восстановиться");
        }
        stats.bytes = fs::metadata(path)?.len();
        Ok(stats)
    }

    /// Writes `Notes P2P <date>.npbackup` into `dir` and keeps only the newest few.
    pub fn auto_backup(&self, dir: &Path) -> Result<PathBuf> {
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("{AUTO_PREFIX}{}.{EXTENSION}", date_string(crate::now_ms())));
        self.write_backup(&path)?;
        let mut old: Vec<PathBuf> = fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension().is_some_and(|e| e == EXTENSION)
                    && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(AUTO_PREFIX))
            })
            .collect();
        old.sort();
        while old.len() > AUTO_KEEP {
            let _ = fs::remove_file(old.remove(0));
        }
        self.set_setting("last_backup", &crate::now_ms().to_string())?;
        Ok(path)
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        let v = self.inner.store.lock().unwrap().meta_get(&format!("setting:{key}")).ok().flatten()?;
        String::from_utf8(v).ok()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.inner.store.lock().unwrap().meta_set(&format!("setting:{key}"), value.as_bytes())
    }
}

/// `YYYY-MM-DD` (UTC) without a date library.
pub fn date_string(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::date_string(0), "1970-01-01");
        assert_eq!(super::date_string(1_796_428_800_000), "2026-12-05");
    }
}
