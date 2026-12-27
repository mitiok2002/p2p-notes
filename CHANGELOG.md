# Changelog

All notable changes to **Notes P2P** are documented in this file.

## [0.5.0] - 2026-12-27

### Added

- **Android Quick Settings Tiles & App Shortcuts:** Added **New note** and **Voice note** tiles to Android Quick Settings plus matching long-press launcher shortcuts (cold and hot start supported, with automatic tap-to-stop voice recording).

### Changed

- **Redesigned Device Pairing UX:** Platform-aware Devices screen (primary Scan QR on Android, Show QR on desktop), compact bottom **This device** card with inline rename & collapsible ID, live 15-minute invite countdown, and automatic connection detection.
- **Parakeet TDT v3 Recommended by Default:** Promoted `Parakeet TDT 0.6B v3 (INT8)` to the default recommended local voice model and converted the mobile model picker into a standard swipe-to-dismiss bottom sheet without a redundant `×` button.
- **Desktop Note Restore & Vault Auto-Lock Exit:** Returning to All Notes or a folder on desktop automatically reopens the last opened note instead of showing an empty state; both manual and automatic Vault locks now return cleanly to regular notes.

### Fixed

- **Android Release QR Scanner Crash:** Added R8 keep rules for ML Kit `ComponentRegistrar` classes in release APKs.
- **CRDT Re-Pairing & Connection Flicker:** Fixed re-pairing previously removed devices (clearing CRDT revocation state) and eliminated rapid reconnect status flicker.
- **Voice Model Downloads (`HTTP 416` & Chunk Failures):** Pinned HuggingFace model URLs to immutable commits with verified sizes/SHA-256, switched parallel chunk workers to independent HTTP/1.1 connections that refresh sockets and redirects on retry, hardened resumable sequential downloads, and fixed model selection snapping back in the voice download dialog.

## [0.4.9] - 2026-12-24

### Added

- **Checklist-Only Mode:** Header toggle (`Pencil` / `PencilOff` with subtle translucent accent tint when locked) on notes with checklists disables text editing and the mobile keyboard so tapping anywhere on a row checks/unchecks items one-handed.
- **Native Desktop Image Drag-Out:** Drag attached images directly from a note into other apps (Telegram, Finder, Mail, browser) on macOS and Windows via native OS drag (`drag_attachment`).
- **Completed List Settings & Trash Prompt:** Added **Hide completed items by default** (default off) and **Suggest trashing completed lists** (default on) in Settings → Editor. Checking the last unchecked item opens a blocking bottom sheet with a light translucent backdrop offering to keep the note or move it to Trash.
- **Image Action Pill:** Compact frosted icon pill (`ExternalLink` / `Download` + `Trash2`) on attached images — hover on desktop, tap on mobile.

### Fixed

- **Voice Append Race Condition:** `NoteSession` now awaits `LoroSyncPlugin` hydration (`whenReady`) before applying pending voice append rules (`append_last` / `append_matching`), preventing overwrites of existing notes; `leaveNote()` auto-purge is now restricted strictly to freshly created empty notes.
- **Android Image Deletion:** Added direct ProseMirror `deleteRange` via the image pill button and fixed `beforeinput` `Backspace` handling for selected or preceding `attachment` nodes on Android soft keyboards.

## [0.4.0] - 2026-12-22

### Added

- **Spoken Russian Numbers → Digits (Voice ITN):** Offline inverse text normalization in `crates/notes-ai` converts spoken Russian numbers (compound numbers up to millions, ordinals, decimals) to digits during dictation, with a **Numbers as digits** toggle in Settings → Voice (enabled by default).
- **Windows x64 Release Builds:** Fixed Windows CI packaging (`ort-sys` `copy_dylibs` target directories) so signed NSIS (`.exe`) and MSI (`.msi`) installers are built and published alongside macOS and Android.

### Changed

- **macOS Dock Close & Reopen Behavior:** Clicking the red close button hides the main window to the Dock instead of quitting the app (keeping P2P sync and global voice hotkey active); clicking the Dock icon reopens it, while `Cmd+Q` quits cleanly.
- **Mobile Swipe & Bottom-Sheet Physics:** Velocity-aware flick dismissal with haptic feedback, asymptotic rubber-banding, mid-snap-back catch, linked backdrop opacity, off-screen row slide + smooth height collapse, and unified swipe visuals across Notes, Tasks, and Vault.
- **Full Motion & Animation Polish:** Shared easing tokens, targeted `prefers-reduced-motion`, GPU-only keyboard pill / voice waveform / progress bars, interruptible `@starting-style` sheets/dialogs/popovers/toasts, sliding tab-bar pill with bottom scrim, smooth checklist FLIP reorder, and two-phase non-overlapping scroll-linked collapsing headers.
- **Cleaner Mobile Tasks & Editor Toolbar:** Removed redundant Edit/Delete buttons and heavy due-date pills on mobile quick tasks (replaced with swipe actions and a quiet inline calendar icon), removed redundant `×` close buttons on swipe-to-dismiss mobile bottom sheets, and moved the editor voice recording button to the rightmost side of the toolbar pill.
- **macOS Target Cleanup:** Dropped legacy Intel (`x86_64-apple-darwin`) CI builds; macOS releases target Apple Silicon (`aarch64`).

### Fixed

- **Android Status & Navigation Bar Contrast:** Synced `WindowInsetsControllerCompat` light/dark system bar icon appearance with the active app theme (Light / Dark / System).
- **ProseMirror Plain-Text Copy:** Added `clipboardTextSerializer` so copying multi-line notes no longer inserts extra blank lines between lines.
- **Adjacent Checklist Reorder:** Automatically joins contiguous `taskList` nodes so completed items glide smoothly to the bottom of the list without getting stuck.

## [0.3.0] - 2026-12-21

### Added

- **Offline Voice Input & Rules (Stage 5A):** Local on-device speech recognition via ONNX Runtime (**GigaAM v3** and **Parakeet v3**), VAD silence auto-stop, configurable voice rules (auto-checklists, quick tasks, append-to-existing-list), and encrypted audio attachments.
- **Global Desktop Voice Hotkey & Floating HUD:** Optional system-wide dictation shortcut on desktop (`In app` / `Global`) with a transparent, non-activating bottom-center HUD pill that records and saves notes without bringing the main window forward.
- **Optional Android Background Sync:** Opt-in ForegroundService (`specialUse`) with `ConnectivityManager.NetworkCallback` and `MulticastLock` to keep P2P sync active in the background and automatically reconnect on network changes.
- **mDNS Local Discovery & Sync Self-Healing:** Automatic LAN peer discovery via `iroh-mdns-address-lookup` plus `network_change()` refresh on reconnect.
- **Mobile Swipe Gestures & Empty Trash:** Left/right swipe actions on Android for notes (Pin / Trash, Restore / Delete) and quick tasks (Done / Delete), plus an **Empty Trash** button (regular & Vault Trash) with Cancel-focused confirmation.
- **Auto-Move Completed Checklist Items:** Optional setting (enabled by default) to automatically move checked items to the bottom of their own checklist after a short pause, and restore unchecked items above completed ones.
- **Folder Colors & Icons:** Customizable folder colors and icons synced across desktop and mobile.

### Changed

- **Android OnePlus-Style Redesign & Unified App Icon:** Collapsing sticky headers with frosted blur (including a 1–2 line collapsing note title and right-aligned Undo/Redo pill in the editor), floating bottom tab bar with hold-to-dictate `+ / 🎙` FAB, swipe-to-dismiss bottom sheets, aligned Tasks & Vault screens, and a unified teal app icon across desktop and Android.
- **macOS First-Click Activation:** Enabled `acceptFirstMouse` so clicking a note from another app selects it on the first click.

### Fixed

- **Android Editor IME & Checklists:** Fixed keyboard covering the floating toolbar pill, checkbox toggles popping up the keyboard or scrolling under the status bar, typing scrolling behind the pill, and `Backspace` in an empty last checklist item exiting the list cleanly.
- **Purged Note Sync Resurrection:** Prevented late CRDT updates from resurrecting permanently purged notes.

## [0.2.1] - 2026-12-16

### Added

- **Mobile-First Android Navigation & Back Stack:** Added bottom tab bar (`Notes`, `Tasks`, `Vault`, `Devices`), slide-over Folders & Tags drawer, bottom formatting toolbar in the editor, and full Android Back stack handling across popovers, dialogs, drawer, editor, filters, and tabs.
- **Design System & Native Web Primitives (`DESIGN.md`):** WCAG AA light/dark surface & contrast tokens, native `<dialog>` modals, `[popover]` menus, `<meter>`/`<progress>` indicators, and medium-desktop slide-over drawer.

### Changed

- **Refreshed Settings & Sidebar UX:** Redesigned Settings with grouped cards and a 3-position theme capsule (`System / Dark / Light`); moved inline tags from the note list into the mobile drawer; replaced inline folder action icons with a long-press / right-click context menu; updated Vault lock behavior to return cleanly to All Notes with a toast and unified `+ New note` Vault FAB.
- **Faster Editor & Async IPC:** Converted hot-path Rust Tauri commands to async (`spawn_blocking`), debounced CRDT flushes with guaranteed flush on blur/hide/unload, and optimized code-block syntax highlighting and mobile selection reactivity.

### Fixed

- **Android Text Selection Across Paragraphs & Checklists:** Upgraded `prosemirror-view` to `1.44.4` to eliminate superfluous DOM selection rewrites at block boundaries that terminated native Android selection handle drags after two paragraphs or checklist items.
- **Folder Moving in Sidebar:** Fixed a Svelte 5 reactive `{@const}` null-dereference that prevented moving nested folders to root or other folders via the Move Folder dialog.
- **Android 16 KB APK CI Packaging:** Removed the incompatible `-p` flag alongside `zipalign -P 16` in the release workflow.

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

[0.5.0]: https://github.com/mitiok2002/p2p-notes/compare/v0.4.9...v0.5.0
[0.4.9]: https://github.com/mitiok2002/p2p-notes/compare/v0.4.0...v0.4.9
[0.4.0]: https://github.com/mitiok2002/p2p-notes/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/mitiok2002/p2p-notes/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/mitiok2002/p2p-notes/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/mitiok2002/p2p-notes/releases/tag/v0.2.0
