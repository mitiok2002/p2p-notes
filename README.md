# Notes P2P

Заметки с прямой синхронизацией между своими устройствами (macOS + Android), без сервера.

- **Ядро** — `crates/notes-core` (Rust): заметки как Loro CRDT-документы, SQLite-индекс с полнотекстовым поиском (FTS5),
  зашифрованные вложения (XChaCha20-Poly1305), синхронизация и сопряжение устройств поверх [iroh](https://iroh.computer).
- **Приложение** — Tauri v2 (`src-tauri`) + Svelte 5 + TipTap (`src`). Редактор связан с Loro через `loro-prosemirror`.

## Запуск

```bash
npm install
npx tauri dev                    # macOS
npx tauri android build --debug --apk --target aarch64   # Android
```

Для Android нужны `JAVA_HOME` (JBR 21 из Android Studio), `ANDROID_HOME`, `NDK_HOME`.

Второй экземпляр на том же Mac (для проверки синхронизации):

```bash
NOTES_DATA_DIR=/tmp/notes-b NOTES_DEVICE_NAME="Mac B" ./target/debug/notes-p2p
```

## Проверки

```bash
cargo test -p notes-core          # сопряжение, синхронизация, слияние правок, вложения, перезапуск
npx svelte-check
```

`cargo run -p notes-core --example cli -- <dir> <имя> <порт>` — «безголовое» устройство: команды по TCP
(`echo invite | nc 127.0.0.1 <порт>`), удобно для проверки синхронизации с телефоном или эмулятором.

`npx vite` в обычном браузере открывает интерфейс с имитацией бэкенда (`src/dev/mock.ts`, только в dev-режиме).

## Устройство данных

| Документ | Что внутри |
|---|---|
| `catalog` | папки и метаданные заметок (папка, закреплена, удалена) |
| `group` | доверенные устройства |
| `note:<uuid>` | текст заметки (схема loro-prosemirror) |

Вложения хранятся в `blobs/` зашифрованными; ключ файла лежит в узле вложения внутри заметки.
Синхронизируются только с устройствами из `group`; приглашение — одноразовый код `NP1-…`, действует 15 минут.
