//! Encrypted, content-addressed attachment storage.
//!
//! File format: `NPB1` + 16-byte nonce prefix + chunks. Each chunk is up to 64 KiB of plaintext
//! sealed with XChaCha20-Poly1305 under a per-file random key; the nonce is the prefix followed by
//! the chunk index, and the associated data marks the last chunk, so chunks cannot be reordered,
//! dropped or truncated unnoticed. The blob address is the BLAKE3 hash of the encrypted file.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use rand::RngCore;

const MAGIC: &[u8; 4] = b"NPB1";
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
const HEADER: usize = 4 + 16;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct BlobRef {
    pub hash: String,
    /// base64url file key
    pub key: String,
    pub size: u64,
}

#[derive(Clone)]
pub struct BlobStore {
    dir: PathBuf,
}

impl BlobStore {
    pub fn new(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn path(&self, hash: &str) -> PathBuf {
        let (a, _) = hash.split_at(2.min(hash.len()));
        self.dir.join(a).join(hash)
    }

    pub fn part_path(&self, hash: &str) -> PathBuf {
        let mut p = self.path(hash);
        p.set_extension("part");
        p
    }

    pub fn has(&self, hash: &str) -> bool {
        self.path(hash).exists()
    }

    pub fn len(&self, hash: &str) -> Option<u64> {
        fs::metadata(self.path(hash)).ok().map(|m| m.len())
    }

    /// Encrypts `plain` and stores it. Returns the reference to put into the note.
    pub fn put(&self, plain: &[u8]) -> Result<BlobRef> {
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        let enc = encrypt(&key, plain)?;
        let hash = blake3::hash(&enc).to_hex().to_string();
        let path = self.path(&hash);
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, &enc)?;
        fs::rename(&tmp, &path)?;
        Ok(BlobRef { hash, key: B64.encode(key), size: plain.len() as u64 })
    }

    pub fn get(&self, hash: &str, key_b64: &str) -> Result<Vec<u8>> {
        let enc = fs::read(self.path(hash)).with_context(|| format!("blob {hash} not present"))?;
        let key = decode_key(key_b64)?;
        decrypt(&key, &enc)
    }

    /// Reads a range of the encrypted file, for serving to peers.
    pub fn read_encrypted(&self, hash: &str, offset: u64, max: usize) -> Result<(Vec<u8>, bool)> {
        let mut f = fs::File::open(self.path(hash))?;
        let total = f.metadata()?.len();
        use std::io::Seek;
        f.seek(std::io::SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; max.min(total.saturating_sub(offset) as usize)];
        f.read_exact(&mut buf)?;
        let last = offset + buf.len() as u64 >= total;
        Ok((buf, last))
    }

    /// Size of a partial download, to resume from.
    pub fn part_len(&self, hash: &str) -> u64 {
        fs::metadata(self.part_path(hash)).map(|m| m.len()).unwrap_or(0)
    }

    /// Appends a received chunk. On the last chunk the file is verified against its hash.
    pub fn write_part(&self, hash: &str, offset: u64, data: &[u8], last: bool) -> Result<bool> {
        let part = self.part_path(hash);
        fs::create_dir_all(part.parent().unwrap())?;
        let current = self.part_len(hash);
        if offset != current {
            bail!("unexpected offset {offset}, have {current}");
        }
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&part)?;
        f.write_all(data)?;
        drop(f);
        if !last {
            return Ok(false);
        }
        let bytes = fs::read(&part)?;
        if blake3::hash(&bytes).to_hex().as_str() != hash {
            let _ = fs::remove_file(&part);
            bail!("hash mismatch for blob {hash}");
        }
        fs::rename(&part, self.path(hash))?;
        Ok(true)
    }

    /// Hashes of every complete blob on disk.
    pub fn list(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for sub in fs::read_dir(&self.dir)? {
            let sub = sub?;
            if !sub.file_type()?.is_dir() {
                continue;
            }
            for f in fs::read_dir(sub.path())? {
                let name = f?.file_name().to_string_lossy().to_string();
                if name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit()) {
                    out.push(name);
                }
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn remove(&self, hash: &str) -> Result<()> {
        let _ = fs::remove_file(self.path(hash));
        let _ = fs::remove_file(self.part_path(hash));
        Ok(())
    }

    /// Decrypts a blob into `dir/name` and returns the path (used to open files with other apps).
    pub fn export_to(&self, hash: &str, key_b64: &str, dir: &Path, name: &str) -> Result<PathBuf> {
        let plain = self.get(hash, key_b64)?;
        let safe: String = name
            .chars()
            .map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '_' } else { c })
            .collect();
        let sub = dir.join(&hash[..8.min(hash.len())]);
        fs::create_dir_all(&sub)?;
        let out = sub.join(if safe.is_empty() { "file".into() } else { safe });
        fs::write(&out, plain)?;
        Ok(out)
    }
}

fn decode_key(key_b64: &str) -> Result<[u8; 32]> {
    let k = B64.decode(key_b64)?;
    k.try_into().map_err(|_| anyhow!("bad key length"))
}

fn nonce(prefix: &[u8; 16], i: u64) -> XNonce {
    let mut n = [0u8; 24];
    n[..16].copy_from_slice(prefix);
    n[16..].copy_from_slice(&i.to_be_bytes());
    XNonce::from(n)
}

pub fn encrypt(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let mut prefix = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut prefix);
    let mut out = Vec::with_capacity(HEADER + plain.len() + (plain.len() / CHUNK + 1) * TAG);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&prefix);
    let chunks: Vec<&[u8]> = if plain.is_empty() { vec![&[][..]] } else { plain.chunks(CHUNK).collect() };
    let n = chunks.len();
    for (i, c) in chunks.into_iter().enumerate() {
        let aad = [(i + 1 == n) as u8];
        let ct = cipher
            .encrypt(&nonce(&prefix, i as u64), Payload { msg: c, aad: &aad })
            .map_err(|_| anyhow!("encrypt failed"))?;
        out.extend_from_slice(&ct);
    }
    Ok(out)
}

pub fn decrypt(key: &[u8; 32], enc: &[u8]) -> Result<Vec<u8>> {
    if enc.len() < HEADER + TAG || &enc[..4] != MAGIC {
        bail!("not an encrypted blob");
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    let prefix: [u8; 16] = enc[4..20].try_into().unwrap();
    let body = &enc[HEADER..];
    let chunks: Vec<&[u8]> = body.chunks(CHUNK + TAG).collect();
    let n = chunks.len();
    let mut out = Vec::with_capacity(body.len());
    for (i, c) in chunks.into_iter().enumerate() {
        let aad = [(i + 1 == n) as u8];
        let pt = cipher
            .decrypt(&nonce(&prefix, i as u64), Payload { msg: c, aad: &aad })
            .map_err(|_| anyhow!("blob is corrupted or the key is wrong"))?;
        out.extend_from_slice(&pt);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_sizes() {
        let key = [7u8; 32];
        for size in [0usize, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK + 5] {
            let plain: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let enc = encrypt(&key, &plain).unwrap();
            assert_eq!(decrypt(&key, &enc).unwrap(), plain, "size {size}");
        }
    }

    #[test]
    fn truncation_detected() {
        let key = [1u8; 32];
        let plain = vec![5u8; 2 * CHUNK + 10];
        let enc = encrypt(&key, &plain).unwrap();
        let cut = &enc[..HEADER + CHUNK + TAG];
        assert!(decrypt(&key, cut).is_err());
    }

    #[test]
    fn store_and_transfer() {
        let dir = tempfile::tempdir().unwrap();
        let a = BlobStore::new(dir.path().join("a")).unwrap();
        let b = BlobStore::new(dir.path().join("b")).unwrap();
        let plain = vec![9u8; 300_000];
        let r = a.put(&plain).unwrap();
        let mut off = 0;
        loop {
            let (chunk, last) = a.read_encrypted(&r.hash, off, 100_000).unwrap();
            b.write_part(&r.hash, off, &chunk, last).unwrap();
            off += chunk.len() as u64;
            if last {
                break;
            }
        }
        assert_eq!(b.get(&r.hash, &r.key).unwrap(), plain);
    }
}
