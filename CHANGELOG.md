# Changelog

All notable changes to **Notes P2P** are documented in this file.

## [0.2.0] - 2026-12-15

### Added

- **Apple Notes-Style UI Overhaul:** Date and folder grouping in the note list, nested folders (`parent_id`), inline `#tags` filtering, and refreshed workspace layout.
- **Unified Tasks View:** Combines standalone Quick Tasks (`tasks` CRDT document) with dated note checklist items into a single view with a localized mini-calendar.
- **PDF Text-Layer Search:** Extracts text from attached PDF files for regular notes and indexes it into SQLite FTS5 for full-text search.
- **Rich Editor Enhancements:** Added TipTap links, blockquotes, and syntax-highlighted code blocks, plus selectable note typography (**Sans**, **Serif**, **Mono**), **Light / Dark / System** themes, and **English / Russian** (`EN` / `RU`) localization.
- **Vault Recovery & Protection Upgrades:** Choice of **12- or 24-word** BIP-39 recovery phrases on Vault creation and regeneration, printable HTML recovery sheet with QR code, biometric unlock opt-in prompt (only shown when the Vault is visible), and Vault-only screen-capture protection (`FLAG_SECURE` on Android, `set_content_protected` on desktop).
- **Android 16 KB Page Size & Native QR Pairing:** 16 KB ELF/zipalign support for Android 15+ devices, built-in native ML Kit QR scanner for pairing devices, and edge-to-edge safe window insets.
- **Cross-Platform In-App Auto-Updater:** Built-in update checker and installer using signed `tauri-plugin-updater` bundles on desktop (macOS & Windows) and SHA-256 verified APK installation on Android.
- **Automated CI & Release Pipeline:** GitHub Actions workflows for Linux/Windows checks, cross-platform builds (macOS Apple Silicon & Intel, Windows x64, Android ARM64), and automated `latest.json` updater manifest generation.

## 0.1.0 - 2026-12-05 (Initial MVP)

Initial MVP release of **Notes P2P**, serverless peer-to-peer notes and encrypted Vault synced directly across devices over [iroh](https://iroh.computer).

### Highlights

- **CRDT Notes & Attachments (`crates/notes-core`):** Notes stored as Loro CRDT documents (`loro-prosemirror`), SQLite FTS5 full-text search index, and attachments encrypted with XChaCha20-Poly1305 (`blobs/`).
- **Direct P2P Sync & Pairing:** End-to-end encrypted QUIC transport over iroh with one-time `NP1-…` invite codes (15-minute TTL) and trusted device allowlist (`group`).
- **Encrypted Vault:** Master-password unlock (Argon2id), BIP-39 recovery key, biometric unlock (Touch ID on macOS, Biometrics on Android), encrypted sync packets (`vault_packets`) so locked devices still sync, auto-clear sensitive clipboard (30 s), encrypted `.npbackup` backups, and unencrypted Bitwarden JSON import.
- **Encrypted Local Database:** SQLCipher database encryption backed by macOS Keychain (`com.mitiok2002.notesp2p` for Team-ID signed builds, `0600` `db-key.bin` fallback for ad-hoc local builds) and Android Keystore.
- **Desktop, Android & Headless CLI:** Tauri v2 + Svelte 5 + TipTap app for macOS and Android, native Android plugin (`crates/tauri-plugin-native`), browser mock mode (`npx vite`), and headless TCP CLI (`crates/notes-core/examples/cli.rs`).

[0.2.0]: https://github.com/mitiok2002/p2p-notes/releases/tag/v0.2.0
