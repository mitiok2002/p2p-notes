//! Small crypto helpers shared by the vault and backups.

use anyhow::{anyhow, Result};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use rand::RngCore;
use zeroize::Zeroizing;

pub type Key = Zeroizing<[u8; 32]>;

/// Argon2id parameters. They travel with the data (vault doc, backup header) so every device
/// derives the same key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    /// 64 MiB, 3 passes: about half a second on a phone.
    pub const DEFAULT: KdfParams = KdfParams { m_kib: 64 * 1024, t: 3, p: 1 };
    /// For tests only.
    pub const TEST: KdfParams = KdfParams { m_kib: 64, t: 1, p: 1 };
}

pub fn random_key() -> Key {
    let mut k = Zeroizing::new([0u8; 32]);
    rand::thread_rng().fill_bytes(k.as_mut());
    k
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::thread_rng().fill_bytes(&mut b);
    b
}

pub fn kdf(password: &str, salt: &[u8], p: KdfParams) -> Result<Key> {
    let params = argon2::Params::new(p.m_kib, p.t, p.p, Some(32)).map_err(|e| anyhow!("kdf params: {e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(password.as_bytes(), salt, out.as_mut())
        .map_err(|e| anyhow!("kdf: {e}"))?;
    Ok(out)
}

pub fn derive(context: &str, material: &[u8]) -> Key {
    Zeroizing::new(blake3::derive_key(context, material))
}

/// XChaCha20-Poly1305 with a random nonce: returns `nonce || ciphertext`.
pub fn seal(key: &[u8; 32], plain: &[u8], aad: &[u8]) -> Vec<u8> {
    let nonce: [u8; 24] = random_bytes();
    let cipher = XChaCha20Poly1305::new(key.into());
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad })
        .expect("encryption cannot fail");
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ct);
    out
}

pub fn open(key: &[u8; 32], data: &[u8], aad: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if data.len() < 24 + 16 {
        return Err(anyhow!("ciphertext too short"));
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(XNonce::from_slice(&data[..24]), Payload { msg: &data[24..], aad })
        .map(Zeroizing::new)
        .map_err(|_| anyhow!("decryption failed"))
}

pub fn open_key(key: &[u8; 32], data: &[u8], aad: &[u8]) -> Result<Key> {
    let plain = open(key, data, aad)?;
    let arr: [u8; 32] = plain.as_slice().try_into().map_err(|_| anyhow!("bad key length"))?;
    Ok(Zeroizing::new(arr))
}
