<p align="center"><img src="docs/assets/readme/logo.png" width="96" alt="Notes P2P logo"></p>

<h1 align="center">Notes P2P</h1>

<p align="center">
  Like Apple Notes, without iCloud — serverless CRDT notes, offline voice checklists, and an encrypted Vault for <strong>macOS</strong>, <strong>Windows</strong>, and <strong>Android</strong>.<br>
  Direct P2P over LAN &amp; Internet (<a href="https://iroh.computer">iroh</a>) — no cloud storage, no accounts.
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#privacy--security">Privacy</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="#русский">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/mitiok2002/p2p-notes/releases"><img src="https://img.shields.io/github/v/release/mitiok2002/p2p-notes?label=release&color=14b8a6" alt="Release"></a>
  <a href="https://github.com/mitiok2002/p2p-notes/releases"><img src="https://img.shields.io/github/downloads/mitiok2002/p2p-notes/total?color=14b8a6" alt="Downloads"></a>
  <a href="https://github.com/mitiok2002/p2p-notes/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/mitiok2002/p2p-notes/ci.yml?branch=main&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/platforms-macOS%20%C2%B7%20Windows%20%C2%B7%20Android-0d9488" alt="Platforms: macOS, Windows, Android">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
</p>

<p align="center"><img src="docs/assets/readme/demo.gif" width="760" alt="Notes P2P demo"></p>

<p align="center">
  <img src="docs/assets/readme/panel-sync.png" width="260" alt="Live CRDT sync across MacBook Air, Windows, and Android over iroh">
  <img src="docs/assets/readme/panel-voice.png" width="260" alt="Offline voice dictation with GigaAM v3, Parakeet, Smart Rules, and desktop HUD">
  <img src="docs/assets/readme/panel-vault.png" width="260" alt="Light and Dark themes with encrypted Vault, SQLCipher, XChaCha20-Poly1305, and BIP-39">
</p>

---

## English

> Notes P2P started as a personal project — the missing sibling to [Clipper](https://github.com/mitiok2002/clipper) — for fast, private notes across **macOS**, **Windows**, and **Android** that feel **like Apple Notes, without iCloud**.
>
> Keystrokes sync live in real time directly between your own devices over LAN and the internet via **iroh** (Loro CRDT — no merge conflicts, no central server, no accounts). Hold the mic button on your phone or hit the global hotkey on your desktop to dictate offline via ONNX (**GigaAM v3** / **Parakeet v3**): spoken items and numbers turn straight into a clean checklist that pops up on every paired device seconds later. Anything sensitive lives inside a separate encrypted **Vault** protected by Argon2id, XChaCha20-Poly1305, BIP-39 recovery words, and Touch ID / Biometrics — synced as opaque encrypted packets even while locked.

### Download

Prebuilt installers and packages are published on [GitHub Releases](https://github.com/mitiok2002/p2p-notes/releases/latest):

| Platform | Artifact | Link |
| :--- | :--- | :--- |
| **macOS (Apple Silicon)** | `NotesP2P_x.x.x_aarch64.dmg` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Windows (x64)** | `NotesP2P_x.x.x_x64-setup.exe` / `NotesP2P_x.x.x_x64_en-US.msi` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Android (ARM64)** | `NotesP2P_x.x.x_android-arm64.apk` | [Latest Release](https://github.com/mitiok2002/p2p-notes/releases/latest) |

> *Note:* macOS releases target **Apple Silicon (`aarch64`)**; Intel macOS builds are not produced.

### Features

- **Live CRDT Notes & Organization (`crates/notes-core`):** Conflict-free note documents backed by **Loro** (`loro-prosemirror`) with real-time keystroke sync, Apple Notes-style date and folder grouping, **nested folders** (`parent_id`) with synced **colors & icons**, inline **`#tags`**, pinned notes, auto-move completed checklist items, and 30-day trash recovery with **Empty Trash**.
- **Rich Editor, Checklist-Only Mode & Desktop Drag-Out (`src/`):** Svelte 5 + TipTap v3 editor supporting headings, checklists, links, blockquotes, syntax-highlighted code blocks, **Sans / Serif / Mono** typography, **Light / Dark / System** themes, **English / Russian** (`EN` / `RU`) UI, OnePlus-style mobile navigation with collapsing sticky headers, floating bottom tab bar, swipe actions, and swipe-to-dismiss sheets. Includes **Checklist-Only Mode** (`Pencil` / `PencilOff` header toggle to lock editing and prevent the mobile keyboard while checking off items one-handed), **completed list settings** (hide completed items by default + optional prompt to trash a finished list), a frosted **image action pill** (open/download/delete), and **native desktop image drag-out** straight into Telegram, Finder, Mail, or browsers.
- **Offline Voice Notes, Digits ITN & Global Desktop HUD (`crates/notes-ai`):** 100% on-device speech recognition via ONNX Runtime (**Parakeet v3** recommended by default, plus **GigaAM v3**), VAD silence auto-stop, configurable smart voice rules (checklists, quick tasks, append to existing list), **spoken Russian numbers-to-digits conversion (ITN)** (compound numbers, ordinals, decimals — toggleable in Settings → Voice), encrypted audio attachments, and an optional global desktop hotkey with a transparent non-activating floating HUD pill. Also includes **Android Quick Settings Tiles** (*New note* & *Voice note*) and matching **App Shortcuts** for instant capture from anywhere.
- **Unified Tasks View:** Combines standalone Quick Tasks (`tasks` document) and dated note checklist items into one view with a localized mini-calendar.
- **Full-Text & PDF Search:** Local SQLite **FTS5** full-text index covering note text and extracted **PDF text layers** for attached PDFs in regular notes.
- **Encrypted Attachments:** Attached files are stored in `blobs/` sealed with **XChaCha20-Poly1305** using per-file random keys embedded in the note's attachment node.
- **Direct Peer-to-Peer Sync:** Synchronizes directly between trusted devices in `group` over [iroh](https://iroh.computer) (QUIC + TLS 1.3) with **mDNS LAN discovery**, pairing via one-time `NP1-…` invite codes (15-minute TTL) or the built-in Android ML Kit QR scanner, plus **optional Android Background Sync** (`ForegroundService` + `NetworkCallback`).
- **Encrypted Vault:** Separate encrypted space protected by a master password (**Argon2id**), **12- or 24-word BIP-39** recovery key (with printable HTML + QR recovery sheet), and optional **Touch ID / Android Biometrics**. Vault notes (`vnote:<uuid>`) sync as encrypted `vault_packets` even while locked, screen-capture protection is active only while viewing an unlocked Vault, and sensitive copies auto-clear from the clipboard after 30 seconds. Includes **Bitwarden** unencrypted JSON import and passwordless-write / master-password-restore `.npbackup` archives.
- **In-App Auto-Updater:** Signed desktop updates (`tauri-plugin-updater`) on macOS & Windows and SHA-256 verified APK updates on Android.

### Quick Install & Pairing

#### 1. macOS

1. Download `NotesP2P_x.x.x_aarch64.dmg` (Apple Silicon) and drag **Notes P2P.app** into **Applications**.
2. If launching an unsigned/ad-hoc build triggers macOS Gatekeeper:
   - Open **System Settings → Privacy & Security → Open Anyway**, or run:
     ```bash
     xattr -cr "/Applications/Notes P2P.app"
     ```
3. Launch **Notes P2P**. Closing the window hides it to the Dock so P2P sync and the global voice hotkey stay active; `Cmd+Q` quits cleanly.

> App data, encrypted database, and blobs on macOS are stored at:
> `~/Library/Application Support/com.mitiok2002.notesp2p`

#### 2. Windows

1. Download `NotesP2P_x.x.x_x64-setup.exe` (or `NotesP2P_x.x.x_x64_en-US.msi`) and run the installer.
2. If **Windows SmartScreen** displays an unrecognized app prompt, click **More info → Run anyway**.

> App data, encrypted database, and blobs on Windows are stored at:
> `%APPDATA%\com.mitiok2002.notesp2p`

#### 3. Android

1. Download `NotesP2P_x.x.x_android-arm64.apk` and open it on your phone (Android 7.0+ / ARM64, with 16 KB page-size support and edge-to-edge insets).
2. Confirm installation from unknown sources / Play Protect (**More details → Install anyway** if prompted).
3. Optionally enable **Background Sync** in **Settings** for continuous P2P updates when the app is minimized.
4. Add the **New note** and **Voice note** tiles to Android Quick Settings (or long-press the app icon for matching shortcuts) for instant capture.

#### 4. Pairing Devices

1. On the first device, open **Devices → Show QR code** (desktop) to generate a one-time `NP1-…` code and QR code, valid for **15 minutes**.
2. On the second device, tap **Scan QR code** with the native scanner on Android — or enter the `NP1-…` code manually.
3. Only devices listed in the `group` document can exchange updates and blobs. On the same Wi-Fi, peers discover each other automatically via **mDNS**.

### Privacy & Security

- **Local-first encrypted storage:** SQLite database is encrypted with **SQLCipher**. Keys are stored in **macOS Keychain** (`com.mitiok2002.notesp2p` for Team-ID signed builds; `0600` `db-key.bin` fallback for local ad-hoc builds) and **Android Keystore**.
- **End-to-end encrypted P2P & Vault:** Transport uses **iroh** QUIC + TLS 1.3 with `group` allowlisting; Vault notes (`vnote:<uuid>`), blobs, and `.npbackup` archives use **XChaCha20-Poly1305** and **Argon2id**.
- **On-device voice:** Speech recognition and number normalization run locally via ONNX Runtime — no audio leaves your device.
- **No cloud, no accounts, no telemetry:** Your notes and Vault keys never touch a central server.
- See [SECURITY.md](SECURITY.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full cryptographic and platform security architecture.

### Data Model

| Document | Contents |
| :--- | :--- |
| `catalog` | Nested folders (`parent_id`), synced folder colors/icons, and note metadata (folder, tags, pinned, trashed) |
| `tasks` | Quick tasks (`QuickTask`) with due dates and completion status |
| `group` | Trusted paired devices (`iroh` EndpointIds) |
| `note:<uuid>` | Note content (`loro-prosemirror` CRDT schema) |
| `vault` | Wrapped Vault keys, Argon2id salt & KDF parameters, purged vault note IDs |
| `vnote:<uuid>` | Vault note: stored and synced exclusively as encrypted `vault_packets` |

Attachments live in `blobs/` encrypted with per-file keys; each key is stored inside its note's attachment node.

### Build, Test & Promo Scripts

Prerequisites: Node.js 20+ & npm, Rust toolchain, Xcode Command Line Tools (macOS), Visual Studio Build Tools + Perl/NASM (Windows), and Android SDK / NDK (`JAVA_HOME` JBR 21, `ANDROID_HOME`, `NDK_HOME`) for Android.

```bash
git clone https://github.com/mitiok2002/p2p-notes.git
cd p2p-notes
npm install
npx tauri dev                    # Run desktop app in dev mode (macOS / Windows)
./scripts/android-build.sh       # Build debug Android APK (arm64)
```

Running a second instance on the same Mac to test sync:

```bash
NOTES_DATA_DIR=/tmp/notes-b NOTES_DEVICE_NAME="Mac B" ./target/debug/notes-p2p
```

> Note: On macOS, signed builds store the database key in Keychain (`com.mitiok2002.notesp2p`), while unsigned/ad-hoc local builds use `db-key.bin` (`0600`) inside the app data directory to avoid repeated Keychain prompts across rebuilds. Passing `NOTES_INSECURE_KEY_FILE=1` disables SQLCipher encryption for automated tests only.

Checks, headless CLI, browser mock & automation scripts:

```bash
cargo test --workspace           # Core CRDT, sync, Vault, backups, PDF, voice ITN & FTS5 tests
npm run check                    # svelte-check type checking
npm run build                    # Production frontend bundle (Vite)

# Headless TCP CLI device (commands listed at top of crates/notes-core/examples/cli.rs)
cargo run -p notes-core --example cli -- <dir> <name> <port>
echo invite | nc 127.0.0.1 <port>

# Browser UI preview with mocked backend (src/dev/mock.ts, dev-only)
npx vite

# Bump version across package.json, Tauri & Cargo manifests, test, tag, and push release
./scripts/release.sh <version>

# Regenerate README logo, demo GIF, MP4, and feature cards
node scripts/render-promo.mjs
```

Android native integration (Keystore, biometrics, `FLAG_SECURE`, sensitive clipboard, ML Kit QR scanner, system file pickers, Background Sync service) lives in `crates/tauri-plugin-native` (Kotlin + Rust).

### License

Licensed under the **Apache License 2.0** — see [LICENSE](LICENSE).

---

## Русский

> Notes P2P изначально делался для себя — как брат-компаньон к [Clipper](https://github.com/mitiok2002/clipper) — чтобы получить быстрые и приватные заметки на **macOS**, **Windows** и **Android**, которые работают **как Apple Notes, но без iCloud**.
>
> Каждый набранный символ синхронизируется в реальном времени напрямую между вашими устройствами по локальной сети и через интернет поверх **iroh** (Loro CRDT — без конфликтов слияния, без облачных серверов и без аккаунтов). Удерживайте кнопку микрофона на телефоне или нажмите глобальную клавишу на компьютере для полностью офлайн-диктовки через ONNX (**GigaAM v3** / **Parakeet v3**): продиктованный текст и числа сразу превращаются в аккуратный чек-лист и мгновенно прилетают на все связанные устройства. Всё конфиденциальное хранится в отдельном **Сейфе** (Argon2id, XChaCha20-Poly1305, ключ восстановления BIP-39, Touch ID / биометрия) и синхронизируется в виде непрозрачных зашифрованных пакетов даже когда Сейф закрыт.

### Скачать

Готовые установщики и пакеты публикуются в [GitHub Releases](https://github.com/mitiok2002/p2p-notes/releases/latest):

| Платформа | Файл | Ссылка |
| :--- | :--- | :--- |
| **macOS (Apple Silicon)** | `NotesP2P_x.x.x_aarch64.dmg` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Windows (x64)** | `NotesP2P_x.x.x_x64-setup.exe` / `NotesP2P_x.x.x_x64_en-US.msi` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |
| **Android (ARM64)** | `NotesP2P_x.x.x_android-arm64.apk` | [Последний релиз](https://github.com/mitiok2002/p2p-notes/releases/latest) |

> *Примечание:* сборки для macOS выпускаются только для **Apple Silicon (`aarch64`)**; Intel macOS не поддерживается.

### Основные возможности

- **Живая CRDT-синхронизация и структура (`crates/notes-core`):** заметки как **Loro** CRDT-документы (`loro-prosemirror`) с синхронизацией посимвольно, группировка по датам и папкам в стиле Apple Notes, **вложенные папки** (`parent_id`) с синхронизируемыми **цветами и иконками**, встроенные **`#теги`**, закреплённые заметки, автоперенос выполненных пунктов вниз и корзина с 30-дневным хранением и кнопкой **«Очистить корзину»**.
- **Редактор, режим «Только галочки» и перетаскивание фото (`src/`):** Svelte 5 + TipTap v3 — заголовки, чек-листы, ссылки, цитаты, блоки кода с подсветкой, шрифты (**Sans / Serif / Mono**), **Светлая / Тёмная / Системная** темы, полная **RU / EN** локализация, мобильный интерфейс в стиле OnePlus со сворачиваемыми заголовками, плавающей нижней навигацией, свайпами и шторками со свайпом вниз. Включает **режим «Только галочки»** (переключатель `Pencil` / `PencilOff` в шапке отключает ввод и клавиатуру, чтобы отмечать покупки одной рукой), **настройки завершённых списков** (скрывать выполненные по умолчанию и предложение удалить законченный список), компактную **пилюлю действий на фото** (открыть/скачать/удалить) и **нативное перетаскивание изображений** из заметки в Telegram, Finder, Почту и браузеры на macOS/Windows.
- **Офлайн-диктовка, числа цифрами (ITN) и глобальный HUD (`crates/notes-ai`):** локальное распознавание речи на устройстве через ONNX Runtime (**Parakeet v3** рекомендована по умолчанию, также доступна **GigaAM v3**), автостоп по тишине (VAD), настраиваемые правила (чек-листы, быстрые задачи, дозапись в существующий список), **конвертация продиктованных русских чисел в цифры (ITN)** (составные числа, порядковые, десятичные — настройка в *Настройки → Голос*), шифрованные аудиовложения и опциональный глобальный хоткей на десктопе с прозрачной пилюлей без перехвата фокуса. На Android также доступны **плитки в шторке быстрых настроек** (*Новая заметка* и *Голосовая заметка*) и **ярлыки на иконке приложения**.
- **Единые задачи:** объединяет «Быстрые задачи» (документ `tasks`) и чек-листы из заметок с датами на одном экране с локализованным мини-календарём.
- **Полнотекстовый поиск и PDF:** SQLite **FTS5** по всем обычным заметкам, включая извлечение и индексацию **текстового слоя PDF**-вложений.
- **Зашифрованные вложения:** файлы хранятся в `blobs/` и шифруются **XChaCha20-Poly1305** со случайным ключом на файл (ключ хранится в узле вложения внутри заметки).
- **Прямая P2P-синхронизация:** синхронизация только между доверенными устройствами из `group` поверх [iroh](https://iroh.computer) (QUIC + TLS 1.3) с **локальным поиском по mDNS**, сопряжение по одноразовому коду `NP1-…` (действует 15 минут) или встроенному QR-сканеру ML Kit на Android, плюс **опциональная фоновая синхронизация Android** (`ForegroundService` + `NetworkCallback`).
- **Зашифрованный Сейф:** защищён мастер-паролем (**Argon2id**), ключом восстановления из **12 или 24 слов BIP-39** (с печатным/HTML-листом восстановления с QR-кодом) и опциональной биометрией (**Touch ID / Android Biometrics**). Заметки сейфа (`vnote:<uuid>`) хранятся и синхронизируются только как зашифрованные пакеты (`vault_packets`), защита от скриншотов активна только при просмотре открытого Сейфа, а секреты в буфере обмена очищаются через 30 секунд. Поддерживаются импорт из **Bitwarden** (JSON без шифрования) и резервные копии `.npbackup` (запись без пароля, восстановление — только мастер-паролем или ключом восстановления).
- **Автообновление внутри приложения:** подписанные обновления на macOS и Windows (`tauri-plugin-updater`) и установка APK с проверкой SHA-256 на Android.

### Быстрая установка и сопряжение

#### 1. macOS

1. Скачайте `NotesP2P_x.x.x_aarch64.dmg` (Apple Silicon) и перетащите **Notes P2P.app** в **Программы (Applications)**.
2. Если неподписанная сборка блокируется Gatekeeper при первом запуске:
   - Откройте **Системные настройки → Конфиденциальность и безопасность → Всё равно открыть**, или выполните:
     ```bash
     xattr -cr "/Applications/Notes P2P.app"
     ```
3. Запустите **Notes P2P**. Закрытие окна скрывает приложение в Dock, чтобы синхронизация и глобальный хоткей диктовки продолжали работать; `Cmd+Q` полностью завершает процесс.

> Данные, зашифрованная база и вложения на macOS хранятся в:
> `~/Library/Application Support/com.mitiok2002.notesp2p`

#### 2. Windows

1. Скачайте `NotesP2P_x.x.x_x64-setup.exe` (или `NotesP2P_x.x.x_x64_en-US.msi`) и запустите установщик.
2. При появлении окна **Windows SmartScreen** нажмите **Подробнее → Выполнить в любом случае**.

> Данные, зашифрованная база и вложения на Windows хранятся в:
> `%APPDATA%\com.mitiok2002.notesp2p`

#### 3. Android

1. Скачайте `NotesP2P_x.x.x_android-arm64.apk` и откройте файл на телефоне (Android 7.0+ / ARM64, с поддержкой 16 КБ страниц памяти и системных отступов edge-to-edge).
2. Подтвердите установку при запросе Google Play Защиты (**Подробнее → Всё равно установить**).
3. При желании включите **Фоновую синхронизацию** в **Настройках**, чтобы обновления приходили даже при свёрнутом приложении.
4. Добавьте плитки **«Новая заметка»** и **«Голосовая заметка»** в шторку быстрых настроек Android (или используйте ярлыки по долгому нажатию на иконку) для мгновенного ввода.

#### 4. Сопряжение устройств

1. На первом устройстве откройте **Устройства → Показать QR-код** (на компьютере), чтобы получить одноразовый код `NP1-…` и QR-код, действующий **15 минут**.
2. На втором устройстве нажмите **Сканировать QR-код** встроенным сканером на Android — или введите код `NP1-…` вручную.
3. Синхронизация выполняется только с устройствами, добавленными в документ `group`. В одной Wi-Fi сети устройства находят друг друга автоматически по **mDNS**.

### Приватность и безопасность

- **Шифрованное локальное хранение:** база SQLite зашифрована **SQLCipher**; ключ хранится в **Keychain** на macOS (служба `com.mitiok2002.notesp2p` для сборок с Team ID, либо файл `db-key.bin` с правами `0600` для локальных неподписанных сборок) и в **Android Keystore** на телефоне.
- **Сквозное шифрование сети и Сейфа:** транспорт **iroh** (QUIC + TLS 1.3) с белым списком устройств `group`; заметки Сейфа (`vnote:<uuid>`), вложения и архивы `.npbackup` шифруются **XChaCha20-Poly1305** с KDF **Argon2id**.
- **Офлайн-голос на устройстве:** распознавание речи и преобразование чисел выполняются локально через ONNX Runtime — аудио не покидает устройство.
- **Без облака, аккаунтов и телеметрии:** ваши заметки и ключи Сейфа никогда не покидают ваши устройства и не отправляются на сервер.
- Подробное описание архитектуры безопасности см. в [SECURITY.md](SECURITY.md) и [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

### Устройство данных

| Документ | Что внутри |
| :--- | :--- |
| `catalog` | Вложенные папки (`parent_id`), синхронизируемые цвета/иконки и метаданные заметок (папка, теги, закреплена, удалена) |
| `tasks` | Быстрые задачи (`QuickTask`) со сроками и статусом выполнения |
| `group` | Доверенные устройства (`iroh` EndpointId) |
| `note:<uuid>` | Текст заметки (схема `loro-prosemirror`) |
| `vault` | Обёрнутые ключи сейфа, соль и параметры Argon2id, список окончательно удалённых заметок сейфа |
| `vnote:<uuid>` | Заметка сейфа: хранится и передаётся только как зашифрованные пакеты (`vault_packets`) |

Вложения хранятся в `blobs/` зашифрованными; ключ файла лежит в узле вложения внутри заметки.

### Сборка, тесты и промо-скрипты

Требования: Node.js 20+ и npm, Rust toolchain, Xcode Command Line Tools (macOS), Visual Studio Build Tools + Perl/NASM (Windows), а также `JAVA_HOME` (JBR 21 из Android Studio), `ANDROID_HOME` и `NDK_HOME` для Android.

```bash
git clone https://github.com/mitiok2002/p2p-notes.git
cd p2p-notes
npm install
npx tauri dev                    # macOS / Windows (режим разработки)
./scripts/android-build.sh       # Android (debug APK, arm64)
```

Второй экземпляр на том же Mac (для проверки синхронизации):

```bash
NOTES_DATA_DIR=/tmp/notes-b NOTES_DEVICE_NAME="Mac B" ./target/debug/notes-p2p
```

> Ключ базы для подписанных сборок на macOS хранится в Keychain (служба `com.mitiok2002.notesp2p`), а для локальных ad-hoc/неподписанных сборок — в `db-key.bin` с правами `0600` в каталоге данных приложения (как в Clipper), чтобы не вызывать повторные системные запросы при пересборках. Для автоматических проверок можно запустить с `NOTES_INSECURE_KEY_FILE=1`: тогда база не шифруется.

Проверки, безголовый CLI, мок-режим и скрипты автоматизации:

```bash
cargo test --workspace           # тесты ядра, синхронизации, сейфа, вложений, PDF, voice ITN и FTS5
npm run check                    # проверка типов svelte-check
npm run build                    # продакшн-сборка фронтенда (Vite)

# «Безголовое» устройство по TCP (список команд — в начале crates/notes-core/examples/cli.rs)
cargo run -p notes-core --example cli -- <dir> <имя> <порт>
echo invite | nc 127.0.0.1 <port>

# Интерфейс в браузере с имитацией бэкенда (src/dev/mock.ts, только в dev-режиме)
npx vite

# Обновление версий, проверки, коммит, тег и публикация релиза
./scripts/release.sh <version>

# Перегенерация логотипа, демо-GIF, MP4 и карточек возможностей для README
node scripts/render-promo.mjs
```

Нативная часть для Android (Keystore, биометрия, `FLAG_SECURE`, чувствительный буфер обмена, ML Kit QR-сканер, системный выбор файлов, сервис фоновой синхронизации) — плагин `crates/tauri-plugin-native` (Kotlin + Rust).

### Лицензия

Проект распространяется под лицензией **Apache License 2.0** — подробности см. в [LICENSE](LICENSE).
