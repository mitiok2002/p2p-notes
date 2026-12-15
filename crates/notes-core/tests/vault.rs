//! Vault: keys, encrypted notes, sync while locked, recovery, backups, Bitwarden import.

use std::time::Duration;

use loro::{ExportMode, LoroDoc, LoroList, LoroMap, LoroText};
use notes_core::{crypto::KdfParams, Config, Core};

const PW: &str = "correct horse battery";

fn open(dir: &std::path::Path, name: &str, key: Option<[u8; 32]>) -> Core {
    Core::open(&Config {
        data_dir: dir.join(name),
        device_name: name.to_string(),
        public_network: false,
        db_key: key,
    })
    .unwrap()
}

async fn device(dir: &std::path::Path, name: &str) -> Core {
    let core = open(dir, name, Some([name.len() as u8; 32]));
    core.start_sync(false).await.unwrap();
    core
}

fn write_paragraphs(doc: &LoroDoc, lines: &[&str]) {
    let root = doc.get_map("doc");
    root.insert("nodeName", "doc").unwrap();
    let children = match root.get("children") {
        Some(loro::ValueOrContainer::Container(c)) => c.into_list().unwrap(),
        _ => root.insert_container("children", LoroList::new()).unwrap(),
    };
    for l in lines {
        let p = children.push_container(LoroMap::new()).unwrap();
        p.insert("nodeName", "paragraph").unwrap();
        p.insert_container("attributes", LoroMap::new()).unwrap();
        let c = p.insert_container("children", LoroList::new()).unwrap();
        c.push_container(LoroText::new()).unwrap().insert(0, l).unwrap();
    }
    doc.commit();
}

/// Edits a vault note the way the editor does: from its snapshot, sending only the new part.
fn edit_vault_note(core: &Core, id: &str, lines: &[&str]) {
    let ed = LoroDoc::new();
    ed.import(&core.vault_note_snapshot(id).unwrap()).unwrap();
    let before = ed.oplog_vv();
    write_paragraphs(&ed, lines);
    core.vault_push_update(id, &ed.export(ExportMode::updates(&before)).unwrap()).unwrap();
}

async fn wait_for<F: Fn() -> bool>(what: &str, f: F) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for {what}");
}

fn titles(c: &Core) -> Vec<String> {
    let mut t: Vec<String> = c.vault_list(None, false).unwrap().into_iter().map(|n| n.title).collect();
    t.sort();
    t
}

#[test]
fn create_lock_unlock_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let key = [3u8; 32];
    let id;
    {
        let c = open(dir.path(), "a", Some(key));
        assert!(!c.vault_status().exists);
        assert!(c.vault_create_with("short", KdfParams::TEST).is_err());
        let words = c.vault_create_with(PW, KdfParams::TEST).unwrap();
        assert_eq!(words.split(' ').count(), 12);
        assert!(c.vault_status().unlocked);
        id = c.vault_create_note().unwrap();
        edit_vault_note(&c, &id, &["Почта", "пароль от ящика"]);
        assert_eq!(titles(&c), vec!["Почта"]);
        // vault notes stay out of the normal list and search
        assert!(c.list_notes(None, None, false, None, None).unwrap().is_empty());
        assert!(c.list_notes(None, Some("ящика"), false, None, None).unwrap().is_empty());
        assert_eq!(c.vault_list(Some("ЯЩИК"), false).unwrap().len(), 1);
        c.vault_lock();
        assert!(c.vault_list(None, false).is_err());
        assert!(c.vault_note_snapshot(&id).is_err());
        assert!(c.vault_unlock("wrong password").is_err());
        c.vault_unlock(PW).unwrap();
        assert_eq!(titles(&c), vec!["Почта"]);
        // biometric path: VK itself
        let vk = c.vault_key().unwrap();
        c.vault_lock();
        c.vault_unlock_with_key(&vk).unwrap();
        assert!(c.vault_unlock_with_key(&[1u8; 32]).is_err());
        c.vault_change_password(PW, "another long password").unwrap();
        c.vault_lock();
        assert!(c.vault_unlock(PW).is_err());
        c.vault_unlock("another long password").unwrap();
        // many edits get compacted on lock
        for i in 0..40 {
            edit_vault_note(&c, &id, &[&format!("строка {i}")]);
        }
        c.vault_lock();
    }
    // plaintext never reaches the database file
    for entry in std::fs::read_dir(dir.path().join("a")).unwrap() {
        let p = entry.unwrap().path();
        if p.is_file() {
            let raw = std::fs::read(&p).unwrap();
            let needle = "пароль от ящика".as_bytes();
            assert!(!raw.windows(needle.len()).any(|w| w == needle), "{}", p.display());
        }
    }
    let c = open(dir.path(), "a", Some(key));
    assert!(c.vault_status().exists && !c.vault_status().unlocked);
    c.vault_unlock("another long password").unwrap();
    assert_eq!(c.vault_list(Some("строка 39"), false).unwrap().len(), 1);
    c.vault_delete(&id).unwrap();
    assert!(c.vault_list(None, false).unwrap().is_empty());
    assert_eq!(c.vault_list(None, true).unwrap().len(), 1);
}

#[test]
fn recovery_key_resets_password() {
    let dir = tempfile::tempdir().unwrap();
    let c = open(dir.path(), "a", None);
    let words = c.vault_create_with(PW, KdfParams::TEST).unwrap();
    let id = c.vault_create_note().unwrap();
    edit_vault_note(&c, &id, &["Банк"]);
    c.vault_lock();
    assert!(c.vault_unlock_recovery("abandon ability able", "new password 123").is_err());
    c.vault_unlock_recovery(&words.to_uppercase(), "new password 123").unwrap();
    assert_eq!(titles(&c), vec!["Банк"]);
    c.vault_lock();
    assert!(c.vault_unlock(PW).is_err());
    c.vault_unlock("new password 123").unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vault_syncs_while_locked() {
    let _ = tracing_subscriber::fmt().with_env_filter("notes_core=info").try_init();
    let dir = tempfile::tempdir().unwrap();
    let mac = device(dir.path(), "Mac").await;
    let phone = device(dir.path(), "Phone").await;
    let laptop = device(dir.path(), "Laptop").await;

    mac.vault_create_with(PW, KdfParams::TEST).unwrap();
    let a = mac.vault_create_note().unwrap();
    edit_vault_note(&mac, &a, &["Wi-Fi дома", "пароль 12345"]);

    for (x, y) in [(&mac, &phone), (&phone, &laptop)] {
        x.add_peer_addr(y.sync_addr().unwrap());
        y.add_peer_addr(x.sync_addr().unwrap());
        let code = x.invite_code().unwrap();
        y.join(&code).await.unwrap();
    }

    // the phone gets the keys and the encrypted note while its vault stays locked
    wait_for("vault on phone", || phone.vault_status().exists).await;
    assert!(!phone.vault_status().unlocked);
    tokio::time::sleep(Duration::from_millis(800)).await;
    phone.vault_unlock(PW).unwrap();
    wait_for("note on phone", || titles(&phone) == vec!["Wi-Fi дома"]).await;

    // an edit on the phone reaches the Mac live
    edit_vault_note(&phone, &a, &["гостевая сеть: guest"]);
    wait_for("edit on mac", || mac.vault_list(Some("guest"), false).unwrap().len() == 1).await;

    // the laptop is paired only with the phone; a locked phone still relays packets
    phone.vault_lock();
    let b = mac.vault_create_note().unwrap();
    edit_vault_note(&mac, &b, &["Сервер", "ssh root"]);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    laptop.vault_unlock(PW).unwrap();
    wait_for("both notes on laptop", || titles(&laptop) == vec!["Wi-Fi дома", "Сервер"]).await;
    assert_eq!(laptop.vault_list(Some("guest"), false).unwrap().len(), 1);

    // purge travels too and removes the ciphertext everywhere
    laptop.vault_purge(&b).unwrap();
    wait_for("purge on mac", || titles(&mac) == vec!["Wi-Fi дома"]).await;
    phone.vault_unlock(PW).unwrap();
    wait_for("purge on phone", || titles(&phone) == vec!["Wi-Fi дома"]).await;

    for c in [&mac, &phone, &laptop] {
        c.shutdown().await;
    }
}

#[test]
fn backup_restores_on_a_clean_device() {
    let dir = tempfile::tempdir().unwrap();
    let a = open(dir.path(), "a", Some([1u8; 32]));
    // a normal note with an attachment
    let n = a.create_note("").unwrap();
    let blob = a.add_attachment(b"PDF bytes").unwrap();
    let doc = LoroDoc::new();
    write_paragraphs(&doc, &["Договор"]);
    {
        let children = match doc.get_map("doc").get("children") {
            Some(loro::ValueOrContainer::Container(c)) => c.into_list().unwrap(),
            _ => unreachable!(),
        };
        let att = children.push_container(LoroMap::new()).unwrap();
        att.insert("nodeName", "attachment").unwrap();
        let attrs = att.insert_container("attributes", LoroMap::new()).unwrap();
        attrs.insert("hash", blob.hash.as_str()).unwrap();
        attrs.insert("key", blob.key.as_str()).unwrap();
        attrs.insert("name", "договор.pdf").unwrap();
        attrs.insert("size", blob.size as i64).unwrap();
        att.insert_container("children", LoroList::new()).unwrap();
        doc.commit();
    }
    a.push_note_update(&n, &doc.export(ExportMode::Snapshot).unwrap()).unwrap();

    // backups need a vault
    let path = dir.path().join("b.npbackup");
    assert!(a.write_backup(&path).is_err());
    a.vault_create_with(PW, KdfParams::TEST).unwrap();
    let v = a.vault_create_note().unwrap();
    edit_vault_note(&a, &v, &["Паспорт", "4510 123456"]);
    a.vault_lock();
    // written while locked
    let stats = a.write_backup(&path).unwrap();
    assert_eq!(stats.blobs, 1);
    let raw = std::fs::read(&path).unwrap();
    for needle in ["Договор", "4510 123456"] {
        assert!(!raw.windows(needle.len()).any(|w| w == needle.as_bytes()));
    }

    let b = open(dir.path(), "b", Some([2u8; 32]));
    assert!(b.restore_backup(&path, "wrong password").is_err());
    b.restore_backup(&path, PW).unwrap();
    assert_eq!(b.list_notes(None, None, false, None, None).unwrap()[0].title, "Договор");
    assert_eq!(b.read_attachment(&blob.hash, &blob.key).unwrap(), b"PDF bytes");
    b.vault_unlock(PW).unwrap();
    assert_eq!(titles(&b), vec!["Паспорт"]);

    // a device with another vault refuses it
    let c = open(dir.path(), "c", None);
    c.vault_create_with(PW, KdfParams::TEST).unwrap();
    assert!(c.restore_backup(&path, PW).is_err());

    // a truncated file is reported
    let cut = dir.path().join("cut.npbackup");
    std::fs::write(&cut, &raw[..raw.len() - 30]).unwrap();
    let d = open(dir.path(), "d", None);
    assert!(d.restore_backup(&cut, PW).is_err());
}

#[test]
fn bitwarden_import() {
    let dir = tempfile::tempdir().unwrap();
    let c = open(dir.path(), "a", None);
    let json = r#"{
      "encrypted": false,
      "folders": [{"id": "f1", "name": "Работа"}],
      "items": [
        {"type": 1, "name": "GitHub", "folderId": "f1", "favorite": true, "notes": "двухфакторка",
         "login": {"username": "me@example.com", "password": "hunter2", "totp": "JBSWY3DP",
                   "uris": [{"uri": "https://github.com"}]},
         "fields": [{"name": "PIN", "value": "1234", "type": 1}, {"name": "Аккаунт", "value": "личный", "type": 0}]},
        {"type": 2, "name": "Заметка", "notes": "строка 1\nстрока 2", "secureNote": {"type": 0}},
        {"type": 3, "name": "Visa", "card": {"cardholderName": "IVAN", "number": "4111111111111111",
         "expMonth": "1", "expYear": "2030", "code": "123"}},
        {"type": 1, "name": "Удалённая", "deletedDate": "2025-01-01T00:00:00Z", "login": {}}
      ]
    }"#;
    assert!(c.import_bitwarden(json).is_err()); // vault closed
    c.vault_create_with(PW, KdfParams::TEST).unwrap();
    assert!(c.import_bitwarden(r#"{"encrypted": true, "data": "x"}"#).is_err());
    let s = c.import_bitwarden(json).unwrap();
    assert_eq!((s.notes, s.secrets, s.skipped), (3, 5, 1));
    let rows = c.vault_list(None, false).unwrap();
    assert_eq!(rows[0].title, "GitHub"); // favourite → pinned first
    assert!(rows[0].pinned);
    // secret values are not searchable, labels and plain fields are
    assert!(c.vault_list(Some("hunter2"), false).unwrap().is_empty());
    assert!(c.vault_list(Some("4111"), false).unwrap().is_empty());
    assert_eq!(c.vault_list(Some("me@example"), false).unwrap().len(), 1);
    assert_eq!(c.vault_list(Some("Папка Bitwarden: Работа"), false).unwrap().len(), 1);
    // the secret is in the document for the editor
    let snap = c.vault_note_snapshot(&rows[0].id).unwrap();
    let doc = LoroDoc::new();
    doc.import(&snap).unwrap();
    let json = serde_json::to_string(&doc.get_deep_value()).unwrap();
    assert!(json.contains("hunter2") && json.contains("\"secret\""));
}
