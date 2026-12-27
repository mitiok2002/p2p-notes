//! Two devices in one process: pairing, note sync, concurrent edits and attachments.

use std::time::Duration;

use loro::{ExportMode, LoroDoc, LoroList, LoroMap, LoroText};
use notes_core::{Config, Core, Event};

async fn device(dir: &std::path::Path, name: &str) -> Core {
    let core = Core::open(&Config {
        data_dir: dir.join(name),
        device_name: name.to_string(),
        public_network: false,
        db_key: None,
    })
    .unwrap();
    core.start_sync(false).await.unwrap();
    core
}

/// Builds a note body the way loro-prosemirror stores it: paragraphs of text.
fn write_paragraphs(doc: &LoroDoc, lines: &[&str]) {
    let root = doc.get_map("doc");
    root.insert("nodeName", "doc").unwrap();
    let children = root.get_or_create_container("children", LoroList::new()).unwrap();
    for l in lines {
        let p = children.push_container(LoroMap::new()).unwrap();
        p.insert("nodeName", "paragraph").unwrap();
        p.insert_container("attributes", LoroMap::new()).unwrap();
        let c = p.insert_container("children", LoroList::new()).unwrap();
        c.push_container(LoroText::new()).unwrap().insert(0, l).unwrap();
    }
    doc.commit();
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pair_sync_merge_and_attachments() {
    let _ = tracing_subscriber::fmt().with_env_filter("notes_core=info").try_init();
    let dir = tempfile::tempdir().unwrap();
    let mac = device(dir.path(), "Mac").await;
    let phone = device(dir.path(), "Phone").await;

    // notes created before pairing, on both sides
    let a = mac.create_note("").unwrap();
    let doc_a = LoroDoc::new();
    write_paragraphs(&doc_a, &["Покупки", "молоко"]);
    mac.push_note_update(&a, &doc_a.export(ExportMode::Snapshot).unwrap()).unwrap();
    let b = phone.create_note("").unwrap();
    let doc_b = LoroDoc::new();
    write_paragraphs(&doc_b, &["Идея с телефона"]);
    phone.push_note_update(&b, &doc_b.export(ExportMode::Snapshot).unwrap()).unwrap();

    // no public discovery in tests: tell each side where the other is
    mac.add_peer_addr(phone.sync_addr().unwrap());
    phone.add_peer_addr(mac.sync_addr().unwrap());

    // a stranger cannot sync before pairing
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(phone.list_notes(None, None, false, None, None).unwrap().len(), 1);

    let code = mac.invite_code().unwrap();
    let host = phone.join(&code).await.unwrap();
    assert_eq!(host, "Mac");
    // the code is single-use
    assert!(phone.join(&code).await.is_err());

    wait_for("both notes on both devices", || {
        mac.list_notes(None, None, false, None, None).unwrap().len() == 2
            && phone.list_notes(None, None, false, None, None).unwrap().len() == 2
    })
    .await;
    let titles: Vec<String> = phone
        .list_notes(None, None, false, None, None)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    assert!(titles.contains(&"Покупки".to_string()), "{titles:?}");
    assert_eq!(mac.devices().unwrap().len(), 2);
    assert_eq!(phone.devices().unwrap().len(), 2);

    // concurrent edits of the same note from two editors merge
    let snap = phone.note_snapshot(&a).unwrap();
    let ed_mac = LoroDoc::new();
    ed_mac.import(&mac.note_snapshot(&a).unwrap()).unwrap();
    let ed_phone = LoroDoc::new();
    ed_phone.import(&snap).unwrap();
    let v_mac = ed_mac.oplog_vv();
    let v_phone = ed_phone.oplog_vv();
    write_paragraphs(&ed_mac, &["хлеб"]);
    write_paragraphs(&ed_phone, &["яйца"]);
    mac.push_note_update(&a, &ed_mac.export(ExportMode::updates(&v_mac)).unwrap()).unwrap();
    phone.push_note_update(&a, &ed_phone.export(ExportMode::updates(&v_phone)).unwrap()).unwrap();
    wait_for("merged note", || {
        let ok = |c: &Core| {
            c.list_notes(None, Some("хлеб"), false, None, None).unwrap().len() == 1
                && c.list_notes(None, Some("яйца"), false, None, None).unwrap().len() == 1
        };
        ok(&mac) && ok(&phone)
    })
    .await;

    // folders and trash travel through the catalog
    let f = mac.create_folder("Работа", None, None, None).unwrap();
    mac.move_note(&b, &f).unwrap();
    wait_for("folder move", || phone.list_notes(Some(&f), None, false, None, None).unwrap().len() == 1).await;
    phone.delete_note(&b).unwrap();
    wait_for("trash", || mac.list_notes(None, None, true, None, None).unwrap().len() == 1).await;

    // attachment: 1.5 MB file added on the phone, fetched automatically by the Mac
    let mut events = mac.subscribe();
    let payload: Vec<u8> = (0..1_500_000u32).map(|i| (i % 253) as u8).collect();
    let r = phone.add_attachment(&payload).unwrap();
    let ed = LoroDoc::new();
    ed.import(&phone.note_snapshot(&a).unwrap()).unwrap();
    let v = ed.oplog_vv();
    let children = ed.get_map("doc").get_or_create_container("children", LoroList::new()).unwrap();
    let att = children.push_container(LoroMap::new()).unwrap();
    att.insert("nodeName", "attachment").unwrap();
    let attrs = att.insert_container("attributes", LoroMap::new()).unwrap();
    attrs.insert("hash", r.hash.as_str()).unwrap();
    attrs.insert("key", r.key.as_str()).unwrap();
    attrs.insert("name", "чек.bin").unwrap();
    attrs.insert("mime", "application/octet-stream").unwrap();
    attrs.insert("size", r.size as i64).unwrap();
    att.insert_container("children", LoroList::new()).unwrap();
    ed.commit();
    phone.push_note_update(&a, &ed.export(ExportMode::updates(&v)).unwrap()).unwrap();
    let got = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(Event::BlobReady { hash }) = events.recv().await {
                if hash == r.hash {
                    break;
                }
            }
        }
    })
    .await;
    assert!(got.is_ok(), "blob not received");
    assert_eq!(mac.read_attachment(&r.hash, &r.key).unwrap(), payload);

    // removing a device stops sync with it
    let phone_id = phone.device_id().to_string();
    mac.remove_device(&phone_id).unwrap();
    wait_for("disconnect", || mac.devices().unwrap().iter().all(|d| !d.online)).await;
    phone.create_note("").unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(mac.list_notes(None, None, false, None, None).unwrap().len(), 1);

    mac.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test]
async fn data_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config { data_dir: dir.path().join("d"), device_name: "X".into(), public_network: false, db_key: None };
    let id = {
        let core = Core::open(&cfg).unwrap();
        let id = core.create_note("").unwrap();
        let doc = LoroDoc::new();
        write_paragraphs(&doc, &["Заголовок", "текст"]);
        core.push_note_update(&id, &doc.export(ExportMode::Snapshot).unwrap()).unwrap();
        // many small edits trigger compaction
        for i in 0..250 {
            let v = doc.oplog_vv();
            write_paragraphs(&doc, &[&format!("строка {i}")]);
            core.push_note_update(&id, &doc.export(ExportMode::updates(&v)).unwrap()).unwrap();
        }
        id
    };
    let core = Core::open(&cfg).unwrap();
    let notes = core.list_notes(None, None, false, None, None).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].title, "Заголовок");
    let doc = LoroDoc::new();
    doc.import(&core.note_snapshot(&id).unwrap()).unwrap();
    let text = format!("{:?}", doc.get_deep_value());
    assert!(text.contains("строка 249"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remove_and_repair_same_devices() {
    let dir = tempfile::tempdir().unwrap();
    let mac = device(dir.path(), "Mac").await;
    let phone = device(dir.path(), "Phone").await;

    mac.add_peer_addr(phone.sync_addr().unwrap());
    phone.add_peer_addr(mac.sync_addr().unwrap());

    let n0 = mac.create_note("").unwrap();
    let d0 = LoroDoc::new();
    write_paragraphs(&d0, &["initialnote"]);
    mac.push_note_update(&n0, &d0.export(ExportMode::Snapshot).unwrap()).unwrap();

    let code = mac.invite_code().unwrap();
    phone.join(&code).await.unwrap();
    wait_for("initial sync", || {
        phone.list_notes(None, Some("initialnote"), false, None, None).unwrap().len() == 1
    })
    .await;

    // Scenario 1: joiner removes host, then joiner scans host's QR
    phone.remove_device(&mac.device_id().to_string()).unwrap();
    wait_for("phone removed mac", || phone.devices().unwrap().len() == 1).await;

    let code1 = mac.invite_code().unwrap();
    phone.join(&code1).await.unwrap();
    wait_for("both paired and online after scenario 1", || {
        let mac_devs = mac.devices().unwrap();
        let phone_devs = phone.devices().unwrap();
        mac_devs.len() == 2
            && phone_devs.len() == 2
            && mac_devs.iter().any(|d| !d.is_self && d.online)
            && phone_devs.iter().any(|d| !d.is_self && d.online)
    })
    .await;

    let n1 = phone.create_note("").unwrap();
    let d1 = LoroDoc::new();
    write_paragraphs(&d1, &["afterrepair1"]);
    phone.push_note_update(&n1, &d1.export(ExportMode::Snapshot).unwrap()).unwrap();
    wait_for("note synced after scenario 1", || {
        mac.list_notes(None, Some("afterrepair1"), false, None, None).unwrap().len() == 1
    })
    .await;

    // Scenario 2: host removes joiner, then joiner scans host's QR
    mac.remove_device(&phone.device_id().to_string()).unwrap();
    wait_for("mac removed phone", || mac.devices().unwrap().len() == 1).await;

    let code2 = mac.invite_code().unwrap();
    phone.join(&code2).await.unwrap();
    wait_for("both paired and online after scenario 2", || {
        let mac_devs = mac.devices().unwrap();
        let phone_devs = phone.devices().unwrap();
        mac_devs.len() == 2
            && phone_devs.len() == 2
            && mac_devs.iter().any(|d| !d.is_self && d.online)
            && phone_devs.iter().any(|d| !d.is_self && d.online)
    })
    .await;

    let n2 = mac.create_note("").unwrap();
    let d2 = LoroDoc::new();
    write_paragraphs(&d2, &["afterrepair2"]);
    mac.push_note_update(&n2, &d2.export(ExportMode::Snapshot).unwrap()).unwrap();
    wait_for("note synced after scenario 2", || {
        phone.list_notes(None, Some("afterrepair2"), false, None, None).unwrap().len() == 1
    })
    .await;

    mac.shutdown().await;
    phone.shutdown().await;
}
