//! Import of an unencrypted Bitwarden JSON export into the vault: one item becomes one note,
//! logins, card numbers, TOTP seeds and hidden fields become secret fields.

use anyhow::{anyhow, bail, Result};
use loro::{LoroDoc, LoroList, LoroMap, LoroText, LoroValue};
use serde_json::Value;

use crate::Core;

#[derive(Debug, Clone, serde::Serialize, Default)]
pub struct ImportStats {
    pub notes: usize,
    pub secrets: usize,
    pub skipped: usize,
}

pub(crate) enum Block {
    Heading(String),
    Text(String),
    Secret { label: String, value: String },
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn text(out: &mut Vec<Block>, label: &str, value: String) {
    if !value.is_empty() {
        out.push(Block::Text(format!("{label}: {value}")));
    }
}

fn secret(out: &mut Vec<Block>, label: &str, value: String) {
    if !value.is_empty() {
        out.push(Block::Secret { label: label.to_string(), value });
    }
}

/// The note contents for one Bitwarden item.
fn item_blocks(item: &Value, folders: &std::collections::HashMap<String, String>) -> Vec<Block> {
    let mut b = Vec::new();
    let name = s(item, "name");
    b.push(Block::Heading(if name.is_empty() { "Без названия".into() } else { name }));
    match item.get("type").and_then(Value::as_i64) {
        Some(1) => {
            let l = &item["login"];
            text(&mut b, "Логин", s(l, "username"));
            secret(&mut b, "Пароль", s(l, "password"));
            secret(&mut b, "TOTP", s(l, "totp"));
            if let Some(uris) = l.get("uris").and_then(Value::as_array) {
                for u in uris {
                    let uri = s(u, "uri");
                    if !uri.is_empty() {
                        b.push(Block::Text(uri));
                    }
                }
            }
        }
        Some(3) => {
            let c = &item["card"];
            text(&mut b, "Владелец", s(c, "cardholderName"));
            text(&mut b, "Платёжная система", s(c, "brand"));
            secret(&mut b, "Номер карты", s(c, "number"));
            let (m, y) = (s(c, "expMonth"), s(c, "expYear"));
            if !m.is_empty() || !y.is_empty() {
                b.push(Block::Text(format!("Срок: {m:0>2}/{y}")));
            }
            secret(&mut b, "CVV", s(c, "code"));
        }
        Some(4) => {
            let i = &item["identity"];
            let full = ["title", "firstName", "middleName", "lastName"]
                .iter()
                .map(|k| s(i, k))
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            text(&mut b, "Имя", full);
            for (k, label) in [
                ("company", "Компания"),
                ("email", "Почта"),
                ("phone", "Телефон"),
                ("username", "Имя пользователя"),
                ("address1", "Адрес"),
                ("address2", "Адрес 2"),
                ("address3", "Адрес 3"),
                ("city", "Город"),
                ("state", "Регион"),
                ("postalCode", "Индекс"),
                ("country", "Страна"),
            ] {
                text(&mut b, label, s(i, k));
            }
            secret(&mut b, "Номер паспорта", s(i, "passportNumber"));
            secret(&mut b, "Водительское удостоверение", s(i, "licenseNumber"));
            secret(&mut b, "SSN", s(i, "ssn"));
        }
        Some(5) => {
            let k = &item["sshKey"];
            secret(&mut b, "Закрытый ключ", s(k, "privateKey"));
            text(&mut b, "Открытый ключ", s(k, "publicKey"));
            text(&mut b, "Отпечаток", s(k, "keyFingerprint"));
        }
        _ => {}
    }
    if let Some(fields) = item.get("fields").and_then(Value::as_array) {
        for f in fields {
            let (name, value) = (s(f, "name"), s(f, "value"));
            let label = if name.is_empty() { "Поле".to_string() } else { name };
            match f.get("type").and_then(Value::as_i64) {
                Some(1) => secret(&mut b, &label, value),
                _ => text(&mut b, &label, value),
            }
        }
    }
    let notes = s(item, "notes");
    if !notes.is_empty() {
        for line in notes.lines() {
            b.push(Block::Text(line.to_string()));
        }
    }
    if let Some(folder) = item.get("folderId").and_then(Value::as_str).and_then(|id| folders.get(id)) {
        b.push(Block::Text(format!("Папка Bitwarden: {folder}")));
    }
    b
}

fn node(list: &LoroList, name: &str, attrs: &[(&str, LoroValue)]) -> Result<LoroList> {
    let m = list.push_container(LoroMap::new())?;
    m.insert("nodeName", name)?;
    let a = m.insert_container("attributes", LoroMap::new())?;
    for (k, v) in attrs {
        a.insert(k, v.clone())?;
    }
    Ok(m.insert_container("children", LoroList::new())?)
}

fn push_text(list: &LoroList, s: &str) -> Result<()> {
    if !s.is_empty() {
        list.push_container(LoroText::new())?.insert(0, s)?;
    }
    Ok(())
}

/// Writes blocks as a loro-prosemirror document (the schema the editor uses).
pub(crate) fn write_blocks(doc: &LoroDoc, blocks: &[Block]) -> Result<usize> {
    let root = doc.get_map("doc");
    root.insert("nodeName", "doc")?;
    root.insert_container("attributes", LoroMap::new())?;
    let children = root.insert_container("children", LoroList::new())?;
    let mut secrets = 0;
    for b in blocks {
        match b {
            Block::Heading(t) => push_text(&node(&children, "heading", &[("level", 2i64.into())])?, t)?,
            Block::Text(t) => push_text(&node(&children, "paragraph", &[])?, t)?,
            Block::Secret { label, value } => {
                node(&children, "secret", &[("label", label.as_str().into()), ("value", value.as_str().into())])?;
                secrets += 1;
            }
        }
    }
    Ok(secrets)
}

impl Core {
    pub fn import_bitwarden(&self, json: &str) -> Result<ImportStats> {
        self.vault_key()?; // must be open
        let v: Value = serde_json::from_str(json).map_err(|_| anyhow!("Это не JSON-экспорт Bitwarden"))?;
        if v.get("encrypted").and_then(Value::as_bool) == Some(true) {
            bail!("Это зашифрованный экспорт. В Bitwarden выберите формат «.json» без шифрования.");
        }
        let items = v
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("В файле нет записей Bitwarden"))?;
        let folders = v
            .get("folders")
            .and_then(Value::as_array)
            .map(|f| f.iter().map(|x| (s(x, "id"), s(x, "name"))).collect())
            .unwrap_or_default();
        let mut stats = ImportStats::default();
        for item in items {
            if item.get("deletedDate").is_some_and(|d| !d.is_null()) {
                stats.skipped += 1;
                continue;
            }
            let blocks = item_blocks(item, &folders);
            let mut secrets = 0;
            let favorite = item.get("favorite").and_then(Value::as_bool).unwrap_or(false);
            self.vault_create_note_with(|doc| {
                secrets = write_blocks(doc, &blocks)?;
                if favorite {
                    doc.get_map("meta").insert("pinned", true)?;
                }
                Ok(())
            })?;
            stats.notes += 1;
            stats.secrets += secrets;
        }
        Ok(stats)
    }
}
