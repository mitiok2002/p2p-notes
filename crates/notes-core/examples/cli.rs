//! Headless device for testing sync without a UI.
//!
//!   cargo run -p notes-core --example cli -- <data-dir> <device-name> <port>
//!
//! Then send one command per TCP connection, e.g. `echo invite | nc 127.0.0.1 7801`:
//!   invite | join <code> | list | devices | add <line>|<line>... | append <note-id> <line> | show <note-id>
//!   attach <note-id> <file-path>
//!   vault-create <pw> | vault-unlock <pw> | vault-lock | vault-status | vault-list
//!   vault-add <line>|<line>... | vault-append <id> <line> | vault-secret <id> <label> <value> | vault-show <id>
//!   backup <path> | restore <path> <pw> | bitwarden <path>

use std::time::Duration;

use anyhow::{bail, Context, Result};
use loro::{ExportMode, LoroDoc, LoroList, LoroMap, LoroText};
use notes_core::{Config, Core};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn push_paragraphs(doc: &LoroDoc, lines: &[&str]) -> Result<()> {
    let root = doc.get_map("doc");
    root.insert("nodeName", "doc")?;
    let children = root.get_or_create_container("children", LoroList::new())?;
    for l in lines {
        let p = children.push_container(LoroMap::new())?;
        p.insert("nodeName", "paragraph")?;
        p.insert_container("attributes", LoroMap::new())?;
        let c = p.insert_container("children", LoroList::new())?;
        c.push_container(LoroText::new())?.insert(0, l)?;
    }
    doc.commit();
    Ok(())
}

async fn run(core: &Core, line: &str) -> Result<String> {
    let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
    Ok(match cmd {
        "invite" => core.invite_code()?,
        "join" => format!("joined {}", core.join(rest.trim()).await?),
        "list" => core
            .list_notes(None, None, false, None, None)?
            .into_iter()
            .map(|n| format!("{}\t{}\t{}", n.id, n.title, n.snippet))
            .collect::<Vec<_>>()
            .join("\n"),
        "devices" => core
            .devices()?
            .into_iter()
            .map(|d| format!("{}\t{}\tself={}\tonline={}", d.id, d.name, d.is_self, d.online))
            .collect::<Vec<_>>()
            .join("\n"),
        "add" => {
            let id = core.create_note("")?;
            let doc = LoroDoc::new();
            push_paragraphs(&doc, &rest.split('|').collect::<Vec<_>>())?;
            core.push_note_update(&id, &doc.export(ExportMode::Snapshot)?)?;
            id
        }
        "append" => {
            let (id, text) = rest.split_once(' ').context("append <id> <text>")?;
            let doc = LoroDoc::new();
            doc.import(&core.note_snapshot(id)?)?;
            let v = doc.oplog_vv();
            push_paragraphs(&doc, &[text])?;
            core.push_note_update(id, &doc.export(ExportMode::updates(&v))?)?;
            "ok".into()
        }
        "show" => {
            let doc = LoroDoc::new();
            doc.import(&core.note_snapshot(rest.trim())?)?;
            format!("{:?}", doc.get_deep_value())
        }
        "attach" => {
            let (id, path) = rest.split_once(' ').context("attach <id> <path>")?;
            let data = std::fs::read(path)?;
            let r = core.add_attachment(&data)?;
            let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().to_string();
            let mime = if name.ends_with(".png") { "image/png" } else { "application/octet-stream" };
            let doc = LoroDoc::new();
            doc.import(&core.note_snapshot(id)?)?;
            let v = doc.oplog_vv();
            let children = doc.get_map("doc").get_or_create_container("children", LoroList::new())?;
            let att = children.push_container(LoroMap::new())?;
            att.insert("nodeName", "attachment")?;
            let attrs = att.insert_container("attributes", LoroMap::new())?;
            attrs.insert("hash", r.hash.as_str())?;
            attrs.insert("key", r.key.as_str())?;
            attrs.insert("name", name.as_str())?;
            attrs.insert("mime", mime)?;
            attrs.insert("size", r.size as i64)?;
            att.insert_container("children", LoroList::new())?;
            doc.commit();
            core.push_note_update(id, &doc.export(ExportMode::updates(&v))?)?;
            r.hash
        }
        "vault-create" => core.vault_create(rest.trim())?,
        "vault-unlock" => core.vault_unlock(rest.trim()).map(|_| "ok".to_string())?,
        "vault-lock" => {
            core.vault_lock();
            "ok".into()
        }
        "vault-status" => format!("{:?}", core.vault_status()),
        "vault-list" => core
            .vault_list(None, false)?
            .into_iter()
            .map(|n| format!("{}\t{}\t{}", n.id, n.title, n.snippet))
            .collect::<Vec<_>>()
            .join("\n"),
        "vault-add" => {
            let id = core.vault_create_note()?;
            let doc = LoroDoc::new();
            doc.import(&core.vault_note_snapshot(&id)?)?;
            let v = doc.oplog_vv();
            push_paragraphs(&doc, &rest.split('|').collect::<Vec<_>>())?;
            core.vault_push_update(&id, &doc.export(ExportMode::updates(&v))?)?;
            id
        }
        "vault-append" => {
            let (id, text) = rest.split_once(' ').context("vault-append <id> <text>")?;
            let doc = LoroDoc::new();
            doc.import(&core.vault_note_snapshot(id)?)?;
            let v = doc.oplog_vv();
            push_paragraphs(&doc, &[text])?;
            core.vault_push_update(id, &doc.export(ExportMode::updates(&v))?)?;
            "ok".into()
        }
        "vault-secret" => {
            let mut it = rest.splitn(3, ' ');
            let (id, label, value) = (it.next().unwrap_or(""), it.next().context("label")?, it.next().context("value")?);
            let doc = LoroDoc::new();
            doc.import(&core.vault_note_snapshot(id)?)?;
            let v = doc.oplog_vv();
            let children = doc.get_map("doc").get_or_create_container("children", LoroList::new())?;
            let n = children.push_container(LoroMap::new())?;
            n.insert("nodeName", "secret")?;
            let attrs = n.insert_container("attributes", LoroMap::new())?;
            attrs.insert("label", label)?;
            attrs.insert("value", value)?;
            n.insert_container("children", LoroList::new())?;
            doc.commit();
            core.vault_push_update(id, &doc.export(ExportMode::updates(&v))?)?;
            "ok".into()
        }
        "vault-show" => {
            let doc = LoroDoc::new();
            doc.import(&core.vault_note_snapshot(rest.trim())?)?;
            format!("{:?}", doc.get_deep_value())
        }
        "backup" => format!("{:?}", core.write_backup(std::path::Path::new(rest.trim()))?),
        "restore" => {
            let (path, pw) = rest.split_once(' ').context("restore <path> <pw>")?;
            format!("{:?}", core.restore_backup(std::path::Path::new(path), pw)?)
        }
        "bitwarden" => format!("{:?}", core.import_bitwarden(&std::fs::read_to_string(rest.trim())?)?),
        _ => bail!("unknown command {cmd}"),
    })
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = tracing_subscriber::fmt().with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "notes_core=info".into())).try_init();
    let args: Vec<String> = std::env::args().collect();
    let [_, dir, name, port] = &args[..] else { bail!("usage: cli <data-dir> <device-name> <port>") };
    let core = Core::open(&Config { data_dir: dir.into(), device_name: name.clone(), public_network: true, db_key: None })?;
    core.start_sync(true).await?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port.parse::<u16>()?)).await?;
    println!("ready {} on {port}", core.device_id());
    loop {
        let (sock, _) = listener.accept().await?;
        let core = core.clone();
        tokio::spawn(async move {
            let (r, mut w) = sock.into_split();
            let mut line = String::new();
            let _ = tokio::time::timeout(Duration::from_secs(5), BufReader::new(r).read_line(&mut line)).await;
            let out = match run(&core, line.trim()).await {
                Ok(s) => s,
                Err(e) => format!("error: {e:#}"),
            };
            let _ = w.write_all(out.as_bytes()).await;
            let _ = w.write_all(b"\n").await;
        });
    }
}
