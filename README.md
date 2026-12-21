<h1 align="center">Notes P2P</h1>

<p align="center">
  Serverless peer-to-peer notes, tasks, attachments, and encrypted Vault for <strong>macOS</strong>, <strong>Windows</strong>, and <strong>Android</strong>.<br>
  CRDT-based sync directly between your own devices over <a href="https://iroh.computer">iroh</a> — no cloud servers, no accounts.
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#privacy--security">Security</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="#русский">Русский</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platforms-macOS%20%C2%B7%20Windows%20%C2%B7%20Android-0d9488" alt="Platforms: macOS, Windows, Android">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
</p>

---

## English

### Download

Prebuilt installers and packages are published on [GitHub Releases](https://github.com/mitiok2002/p2p-notes/releases/latest):

| Platform | Artifact | Link |
| :--- | :--- | :--- |
| **macOS (Apple Silicon)** | `NotesP2P_x.x.x_aarch64.dmg` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **macOS (Intel)** | `NotesP2P_x.x.x_x64.dmg` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Windows (x64)** | `NotesP2P_x.x.x_x64-setup.exe` / `NotesP2P_x.x.x_x64_en-US.msi` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Android (ARM64)** | `NotesP2P_x.x.x_android-arm64.apk` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |

### Features

- **CRDT Notes & Organization (`crates/notes-core`):** Conflict-free note documents backed by **Loro** (`loro-prosemirror`), Apple Notes-style date and folder grouping, **nested folders** (`parent_id`) with synced **colors & icons**, inline **`#tags`**, pinned notes, auto-move completed checklist items, and 30-day trash recovery with **Empty Trash**.
- **Rich Editor & Typography (`src/`):** Svelte 5 + TipTap v3 editor supporting headings, checklists, links, blockquotes, syntax-highlighted code blocks, **Sans / Serif / Mono** font choices, **Light / Dark / System** themes, **English / Russian** (`EN` / `RU`) localization, OnePlus-style mobile UI with collapsing sticky headers, floating bottom tab bar, swipe actions, swipe-to-dismiss sheets, and native dialogs.
- **Offline Voice Notes, Rules & Global Desktop HUD (`crates/notes-ai`):** 100% on-device speech recognition via ONNX Runtime (**GigaAM v3** and **Parakeet v3**), VAD silence auto-stop, configurable voice rules (checklists, quick tasks, append to existing list), encrypted audio attachments, and an optional global desktop hotkey with a transparent non-activating floating HUD pill.
- **Unified Tasks View:** Combines standalone Quick Tasks (`tasks` document) and dated note checklist items into one view with a localized mini-calendar.
- **Full-Text & PDF Search:** Local SQLite **FTS5** full-text index covering note text and extracted **PDF text layers** for attached PDFs in regular notes.
- **Encrypted Attachments:** Attached files are stored in `blobs/` sealed with **XChaCha20-Poly1305** using per-file random keys embedded in the note's attachment node.
- **Direct Peer-to-Peer Sync:** Synchronizes directly between trusted devices in `group` over [iroh](https://iroh.computer) (QUIC + TLS 1.3) with **mDNS LAN discovery**, pairing via one-time `NP1-…` invite codes (15-minute TTL) or the built-in Android ML Kit QR scanner, plus **optional Android Background Sync** (`ForegroundService` + `NetworkCallback`).
- **Encrypted Vault:** Separate encrypted space protected by a master password (**Argon2id**), **12- or 24-word BIP-39** recovery key (with printable HTML + QR recovery sheet), and optional **Touch ID / Android Biometrics**. Vault notes (`vnote:<uuid>`) sync as encrypted `vault_packets` even while locked, screen-capture protection is active only while viewing an unlocked Vault, and sensitive copies auto-clear from the clipboard after 30 seconds. Includes **Bitwarden** unencrypted JSON import and passwordless-write / master-password-restore `.npbackup` archives.
- **In-App Auto-Updater:** Signed desktop updates (`tauri-plugin-updater`) on macOS & Windows and SHA-256 verified APK updates on Android.

### Quick Install & Pairing

#### 1. macOS

1. Download `NotesP2P_x.x.x_aarch64.dmg` (Apple Silicon) or `NotesP2P_x.x.x_x64.dmg` (Intel) and drag **Notes P2P.app** into **Applications**.
2. If launching an unsigned/ad-hoc build triggers macOS Gatekeeper:
   - Open **System Settings → Privacy & Security → Open Anyway**, or run:
     ```bash
     xattr -cr "/Applications/Notes P2P.app"
     ```
3. Launch **Notes P2P**.

#### 2. Windows

1. Download `NotesP2P_x.x.x_x64-setup.exe` (or `NotesP2P_x.x.x_x64_en-US.msi`) and run the installer.
2. If **Windows SmartScreen** displays a prompt, click **More info → Run anyway**.

#### 3. Android

1. Download `NotesP2P_x.x.x_android-arm64.apk` and open it on your phone (Android 7.0+ / ARM64, with 16 KB page-size support and edge-to-edge insets).
2. Confirm installation from unknown sources / Play Protect (**More details → Install anyway** if prompted).

#### 4. Pairing Devices

1. On the first device, open **Devices → Invite** to generate a one-time `NP1-…` code (and QR code), valid for **15 minutes**.
2. On the second device, enter the `NP1-…` code — or scan the QR code with the native scanner on Android.
3. Only devices listed in the `group` document can exchange updates and blobs.

### Privacy & Security

- **Local-first encrypted storage:** SQLite database is encrypted with **SQLCipher**. Keys are stored in **macOS Keychain** (`com.mitiok2002.notesp2p` for Team-ID signed builds; `0600` `db-key.bin` fallback for local ad-hoc builds) and **Android Keystore**.
- **End-to-end encrypted P2P & Vault:** Transport uses **iroh** QUIC + TLS 1.3 with `group` allowlisting; Vault notes (`vnote:<uuid>`), blobs, and `.npbackup` archives use **XChaCha20-Poly1305** and **Argon2id**.
- **No cloud, no accounts, no telemetry:** Your notes and Vault keys never touch a central server.
- See [SECURITY.md](SECURITY.md) for the full cryptographic and platform security architecture.

### Data Model

| Document | Contents |
| :--- | :--- |
| `catalog` | Nested folders (`parent_id`) and note metadata (folder, tags, pinned, trashed) |
| `tasks` | Quick tasks (`QuickTask`) with due dates and completion status |
| `group` | Trusted paired devices (`iroh` EndpointIds) |
| `note:<uuid>` | Note content (`loro-prosemirror` CRDT schema) |
| `vault` | Wrapped Vault keys, Argon2id salt & KDF parameters, purged vault note IDs |
| `vnote:<uuid>` | Vault note: stored and synced exclusively as encrypted `vault_packets` |

Attachments live in `blobs/` encrypted with per-file keys; each key is stored inside its note's attachment node.

### Build, Test & Release

Prerequisites: Node.js 20+ & npm, Rust toolchain, Xcode Command Line Tools (macOS), Visual Studio Build Tools + Perl/NASM (Windows), and Android SDK / NDK (`JAVA_HOME` JBR 21, `ANDROID_HOME`, `NDK_HOME`) for Android.

```bash
npm install
npx tauri dev                    # Run desktop app in dev mode (macOS / Windows)
./scripts/android-build.sh       # Build debug Android APK (arm64)
```

Running a second instance on the same Mac to test sync:

```bash
NOTES_DATA_DIR=/tmp/notes-b NOTES_DEVICE_NAME="Mac B" ./target/debug/notes-p2p
```

> Note: On macOS, signed builds store the database key in Keychain (`com.mitiok2002.notesp2p`), while unsigned/ad-hoc local builds use `db-key.bin` (`0600`) inside the app data directory to avoid repeated Keychain prompts across rebuilds. Passing `NOTES_INSECURE_KEY_FILE=1` disables SQLCipher encryption for automated tests only.

Checks, headless CLI, browser mock & release automation:

```bash
cargo test --workspace           # Core CRDT, sync, Vault, backups, PDF & FTS5 tests
npm run check                    # svelte-check type checking
npm run build                    # Production frontend bundle (Vite)

# Headless TCP CLI device (commands listed at top of crates/notes-core/examples/cli.rs)
cargo run -p notes-core --example cli -- <dir> <name> <port>
echo invite | nc 127.0.0.1 <port>

# Browser UI preview with mocked backend (src/dev/mock.ts, dev-only)
npx vite

# Bump version across package.json, Tauri & Cargo manifests, test, tag, and push release
./scripts/release.sh <version>
```

Android native integration (Keystore, biometrics, `FLAG_SECURE`, sensitive clipboard, ML Kit QR scanner, system file pickers) lives in `crates/tauri-plugin-native` (Kotlin + Rust).

### License

Licensed under the **Apache License 2.0** — see [LICENSE](LICENSE).

---

## Русский

### Скачать

Готовые установщики и пакеты публикуются в [GitHub Releases](https://github.com/mitiok2002/p2p-notes/releases/latest):

| Платформа | Файл | Ссылка |
| :--- | :--- | :--- |
| **macOS (Apple Silicon)** | `NotesP2P_x.x.x_aarch64.dmg` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **macOS (Intel)** | `NotesP2P_x.x.x_x64.dmg` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Windows (x64)** | `NotesP2P_x.x.x_x64-setup.exe` / `NotesP2P_x.x.x_x64_en-US.msi` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Android (ARM64)** | `NotesP2P_x.x.x_android-arm64.apk` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |

### Основные возможности

- **CRDT-заметки и структура (`crates/notes-core`):** заметки как **Loro** CRDT-документы (`loro-prosemirror`), группировка списка по датам и папкам в стиле Apple Notes, **вложенные папки** (`parent_id`) с синхронизируемыми **цветами и иконками**, встроенные **`#теги`**, закреплённые заметки, автоперенос выполненных пунктов вниз и корзина с 30-дневным хранением и кнопкой **«Очистить корзину»**.
- **Редактор и оформление (`src/`):** Svelte 5 + TipTap v3 — заголовки, чек-листы, ссылки, цитаты, блоки кода с подсветкой, выбор шрифта (**Sans / Serif / Mono**), **Светлая / Тёмная / Системная** темы, полная **RU / EN** локализация, мобильный интерфейс в стиле OnePlus со сворачиваемыми заголовками, плавающей нижней навигацией, свайпами, шторками со свайпом вниз и нативными диалогами.
- **Офлайн-диктовка, правила и глобальный HUD (`crates/notes-ai`):** локальное распознавание речи на устройстве через ONNX Runtime (**GigaAM v3** и **Parakeet v3**), автостоп по тишине (VAD), настраиваемые правила (чек-листы, быстрые задачи, дозапись в существующий список), шифрованные аудиовложения и опциональный глобальный хоткей на десктопе с прозрачной пилюлей без перехвата фокуса.
- **Единые задачи:** объединяет «Быстрые задачи» (документ `tasks`) и чек-листы из заметок с датами на одном экране с локализованным мини-календарём.
- **Полнотекстовый поиск и PDF:** SQLite **FTS5** по всем обычным заметкам, включая извлечение и индексацию **текстового слоя PDF**-вложений.
- **Зашифрованные вложения:** файлы хранятся в `blobs/` и шифруются **XChaCha20-Poly1305** со случайным ключом на файл (ключ хранится в узле вложения внутри заметки).
- **Прямая P2P-синхронизация:** синхронизация только между доверенными устройствами из `group` поверх [iroh](https://iroh.computer) (QUIC + TLS 1.3) с **локальным поиском по mDNS**, сопряжение по одноразовому коду `NP1-…` (действует 15 минут) или встроенному QR-сканеру ML Kit на Android, плюс **опциональная фоновая синхронизация Android** (`ForegroundService` + `NetworkCallback`).
- **Зашифрованный Сейф:** защищён мастер-паролем (**Argon2id**), ключом восстановления из **12 или 24 слов BIP-39** (с печатным/HTML-листом восстановления с QR-кодом) и опциональной биометрией (**Touch ID / Android Biometrics**). Заметки сейфа (`vnote:<uuid>`) хранятся и синхронизируются только как зашифрованные пакеты (`vault_packets`), защита от скриншотов активна только при просмотре открытого Сейфа, а секреты в буфере обмена очищаются через 30 секунд. Поддерживаются импорт из **Bitwarden** (JSON без шифрования) и резервные копии `.npbackup` (запись без пароля, восстановление — только мастер-паролем или ключом восстановления).
- **Автообновление внутри приложения:** подписанные обновления на macOS и Windows (`tauri-plugin-updater`) и установка APK с проверкой SHA-256 на Android.

### Быстрая установка и сопряжение

#### 1. macOS

1. Скачайте `NotesP2P_x.x.x_aarch64.dmg` (Apple Silicon) или `NotesP2P_x.x.x_x64.dmg` (Intel) и перетащите **Notes P2P.app** в **Программы (Applications)**.
2. Если неподписанная сборка блокируется Gatekeeper при первом запуске:
   - Откройте **Системные настройки → Конфиденциальность и безопасность → Всё равно открыть**, или выполните:
     ```bash
     xattr -cr "/Applications/Notes P2P.app"
     ```
3. Запустите **Notes P2P**.

#### 2. Windows

1. Скачайте `NotesP2P_x.x.x_x64-setup.exe` (или `NotesP2P_x.x.x_x64_en-US.msi`) и запустите установщик.
2. При появлении окна **Windows SmartScreen** нажмите **Подробнее → Выполнить в любом случае**.

#### 3. Android

1. Скачайте `NotesP2P_x.x.x_android-arm64.apk` и откройте файл на телефоне (Android 7.0+ / ARM64, с поддержкой 16 КБ страниц памяти и системных отступов edge-to-edge).
2. Подтвердите установку при запросе Google Play Защиты (**Подробнее → Всё равно установить**).

#### 4. Сопряжение устройств

1. На первом устройстве откройте **Устройства → Пригласить**, чтобы получить одноразовый код `NP1-…` (и QR-код), действующий **15 минут**.
2. На втором устройстве введите код `NP1-…` или отсканируйте QR-код встроенным сканером на Android.
3. Синхронизация выполняется только с устройствами, добавленными в документ `group`.

### Приватность и безопасность

- **Шифрованное локальное хранение:** база SQLite зашифрована **SQLCipher**; ключ хранится в **Keychain** на macOS (служба `com.mitiok2002.notesp2p` для сборок с Team ID, либо файл `db-key.bin` с правами `0600` для локальных неподписанных сборок) и в **Android Keystore** на телефоне.
- **Сквозное шифрование сети и Сейфа:** транспорт **iroh** (QUIC + TLS 1.3) с белым списком устройств `group`; заметки Сейфа (`vnote:<uuid>`), вложения и архивы `.npbackup` шифруются **XChaCha20-Poly1305** с KDF **Argon2id**.
- **Без облака, аккаунтов и телеметрии:** ваши заметки и ключи Сейфа никогда не покидают ваши устройства и не отправляются на сервер.
- Подробное описание архитектуры безопасности см. в [SECURITY.md](SECURITY.md).

### Устройство данных

| Документ | Что внутри |
| :--- | :--- |
| `catalog` | Вложенные папки (`parent_id`) и метаданные заметок (папка, теги, закреплена, удалена) |
| `tasks` | Быстрые задачи (`QuickTask`) со сроками и статусом выполнения |
| `group` | Доверенные устройства (`iroh` EndpointId) |
| `note:<uuid>` | Текст заметки (схема `loro-prosemirror`) |
| `vault` | Обёрнутые ключи сейфа, соль и параметры Argon2id, список окончательно удалённых заметок сейфа |
| `vnote:<uuid>` | Заметка сейфа: хранится и передаётся только как зашифрованные пакеты (`vault_packets`) |

Вложения хранятся в `blobs/` зашифрованными; ключ файла лежит в узле вложения внутри заметки.

### Сборка, тесты и релиз

Требования: Node.js 20+ и npm, Rust toolchain, Xcode Command Line Tools (macOS), Visual Studio Build Tools + Perl/NASM (Windows), а также `JAVA_HOME` (JBR 21 из Android Studio), `ANDROID_HOME` и `NDK_HOME` для Android.

```bash
npm install
npx tauri dev                    # macOS / Windows (режим разработки)
./scripts/android-build.sh       # Android (debug APK, arm64)
```

Второй экземпляр на том же Mac (для проверки синхронизации):

```bash
NOTES_DATA_DIR=/tmp/notes-b NOTES_DEVICE_NAME="Mac B" ./target/debug/notes-p2p
```

> Ключ базы для подписанных сборок на macOS хранится в Keychain (служба `com.mitiok2002.notesp2p`), а для локальных ad-hoc/неподписанных сборок — в `db-key.bin` с правами `0600` в каталоге данных приложения (как в Clipper), чтобы не вызывать повторные системные запросы при пересборках. Для автоматических проверок можно запустить с `NOTES_INSECURE_KEY_FILE=1`: тогда база не шифруется.

Проверки, безголовый CLI, мок-режим и скрипты релиза:

```bash
cargo test --workspace           # тесты ядра, синхронизации, сейфа, вложений, PDF и FTS5
npm run check                    # проверка типов svelte-check
npm run build                    # продакшн-сборка фронтенда (Vite)

# «Безголовое» устройство по TCP (список команд — в начале crates/notes-core/examples/cli.rs)
cargo run -p notes-core --example cli -- <dir> <имя> <порт>
echo invite | nc 127.0.0.1 <port>

# Интерфейс в браузере с имитацией бэкенда (src/dev/mock.ts, только в dev-режиме)
npx vite

# Обновление версий, проверки, коммит, тег и публикация релиза
./scripts/release.sh <version>
```

Нативная часть для Android (Keystore, биометрия, `FLAG_SECURE`, чувствительный буфер обмена, ML Kit QR-сканер, системный выбор файлов) — плагин `crates/tauri-plugin-native` (Kotlin + Rust).

### Лицензия

Проект распространяется под лицензией **Apache License 2.0** — подробности см. в [LICENSE](LICENSE).
