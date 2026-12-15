# Security Architecture — Notes P2P

Notes P2P is designed as a serverless, local-first notes and Vault application where your plaintext notes, attachments, and keys remain under your sole control.

## 1. Peer-to-Peer Transport & Device Allowlist

- **QUIC + TLS 1.3 via iroh:** All device-to-device connections run over [iroh](https://iroh.computer) (QUIC with mutual endpoint-key authentication and TLS 1.3 encryption) on two dedicated ALPN protocols: `notes/sync/1` and `notes/pair/1`.
- **DNS-over-HTTPS for endpoint discovery:** Relay/address lookups use DNS-over-HTTPS (Cloudflare, Google, Quad9) to prevent ISP or router DNS tampering on iroh discovery domains.
- **Invite-only pairing (`NP1-…`):** Adding a device requires a one-time `NP1-…` invite token (valid for **15 minutes**, shareable via code or Android ML Kit QR scan). The QUIC handshake authenticates the host `EndpointId`, and the token proves the joiner was invited.
- **Strict `group` allowlist:** Only devices explicitly listed in the CRDT `group` document can open `notes/sync/1` sessions or fetch document updates and blobs.

## 2. Encrypted Local Database (SQLCipher)

- The local SQLite database (`notes.db`, storing CRDT document snapshots, FTS5 search index, and `vault_packets`) is encrypted at rest using **SQLCipher** (CommonCrypto on Apple platforms, vendored OpenSSL on Android and Windows, system OpenSSL on Linux).
- **Key storage per platform:**
  - **macOS (signed builds with Apple Team ID):** Stored in the **macOS Keychain** under service `com.mitiok2002.notesp2p`.
  - **macOS (local/ad-hoc unsigned builds):** Stored in `db-key.bin` with `0600` POSIX permissions inside the app data directory (avoiding repeated Keychain prompts across local rebuilds; automatically migrated to Keychain if a Team-ID signed build runs later). Passing `NOTES_INSECURE_KEY_FILE=1` disables database encryption strictly for automated tests.
  - **Android:** Generated inside and wrapped by the **Android Keystore** (hardware/TEE-backed on supported devices).

## 3. Encrypted Vault (`vnote:<uuid>`)

- **Vault Key (VK):** A random 256-bit key generated when creating the Vault. Decrypted Vault documents and the in-memory Vault search index live exclusively in RAM while unlocked and are wiped on lock (`Zeroizing`).
- **Key wrapping:**
  - **Master password:** Key Encryption Key (KEK) derived via **Argon2id** (`64 MiB` memory, `3` passes, `1` lane; `m_kib = 65536, t = 3, p = 1`) with a random salt stored in the `vault` document.
  - **Recovery key:** **12- or 24-word BIP-39** mnemonic (`notes-p2p 2026-12 vault recovery key` BLAKE3 key derivation).
  - **Biometric unlock (opt-in):** On macOS (Touch ID via `LAContext` + Keychain `vault-bio`, or `0600` file fallback for unsigned builds) and Android (`BiometricPrompt` + Keystore), VK can be wrapped for quick unlock after user opt-in.
- **Zero-plaintext disk & network storage:** Every change to a Vault note (`vnote:<uuid>`) is sealed with **XChaCha20-Poly1305** (`24-byte random nonce || ciphertext`) as a `vault_packet`. The AEAD associated data binds the document ID and Loro version vector range `(from, to)` so packets cannot be moved or relabelled. Locked devices store and forward `vault_packets` without ever accessing VK or plaintext.

## 4. Encrypted Attachments (`blobs/`)

- Every attached file is encrypted on disk and in transit with **XChaCha20-Poly1305** (`nonce || ciphertext`) under a fresh random 256-bit per-file key.
- File keys reside inside the parent note's attachment node (so Vault note attachment keys remain sealed inside `vnote:<uuid>`).

## 5. Screen-Capture Protection & Sensitive Clipboard

- **Vault-only screen protection:** Screen capture, screen recording, and app-switcher previews are blocked **only while viewing an unlocked Vault** (`FLAG_SECURE` on Android, `NSWindow.set_content_protected(true)` on desktop), leaving regular notes unrestricted.
- **Sensitive clipboard auto-clear:** Copying secrets from the Vault marks the pasteboard item as sensitive (hinting clipboard history managers to skip it) and automatically clears the system clipboard after **30 seconds** (`CLIPBOARD_CLEAR_MS = 30_000`) if the contents have not changed.

## 6. Encrypted Backups (`.npbackup`)

- Backups bundle all CRDT documents, `vault_packets`, and `blobs/` into a single `NPBACKUP1` archive.
- **Passwordless creation, password-gated restore:** Writing a backup generates a random archive File Key (FK) and seals it to the Vault's **X25519** backup public key (`backup_pub`, derived from VK). Automatic backups can therefore run while the Vault is locked, while restoring requires the master password (or recovery key) to unwrap VK and derive the backup private key.
- Every record inside `.npbackup` is sealed with **XChaCha20-Poly1305** with sequential record index AAD and a final `End { count }` integrity marker to detect truncation, drops, or reordering.

## 7. Signed Updates

- **Desktop (macOS & Windows):** In-app updates via `tauri-plugin-updater` verify **minisign** cryptographic signatures (`.sig`) published alongside the release bundles and referenced in `latest.json`.
- **Android:** Release APKs are aligned (`zipalign -P 16`), signed (`apksigner`), and verified against a published **SHA-256** digest (`.apk.sha256`) before in-app installation.

## Reporting a Vulnerability

If you discover a security issue in Notes P2P, please do not disclose it publicly until a fix is available. Open a private security advisory on GitHub (`mitiok2002/p2p-notes`) or contact the repository maintainer directly with steps to reproduce.
