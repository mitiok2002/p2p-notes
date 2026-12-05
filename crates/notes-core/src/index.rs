//! Extracts title, plain text and attachments from a note document.
//!
//! Notes are edited in the UI through `loro-prosemirror`, which stores the ProseMirror tree in the
//! root map `doc`: every node is a map with `nodeName`, `attributes` and `children`; text runs are
//! LoroText values (plain strings in the deep value).

use loro::{LoroDoc, LoroValue};

use crate::store::AttachmentRow;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct NoteContent {
    pub title: String,
    pub snippet: String,
    pub body: String,
    pub attachments: Vec<AttachmentRow>,
}

const BLOCKS: &[&str] = &[
    "paragraph",
    "heading",
    "codeBlock",
    "blockquote",
    "listItem",
    "taskItem",
    "horizontalRule",
    "attachment",
    "secret",
];

pub fn extract(note_id: &str, doc: &LoroDoc) -> NoteContent {
    let root = doc.get_map("doc").get_deep_value();
    let mut lines: Vec<String> = vec![String::new()];
    let mut attachments = Vec::new();
    walk(&root, &mut lines, &mut attachments, note_id);
    let lines: Vec<String> = lines
        .into_iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let title = lines.first().map(|l| truncate(l, 120)).unwrap_or_default();
    let snippet = truncate(&lines.iter().skip(1).cloned().collect::<Vec<_>>().join(" "), 200);
    NoteContent { title, snippet, body: lines.join("\n"), attachments }
}

fn walk(v: &LoroValue, lines: &mut Vec<String>, atts: &mut Vec<AttachmentRow>, note_id: &str) {
    match v {
        LoroValue::String(s) => lines.last_mut().unwrap().push_str(s),
        LoroValue::List(items) => {
            for i in items.iter() {
                walk(i, lines, atts, note_id);
            }
        }
        LoroValue::Map(m) => {
            let name = match m.get("nodeName") {
                Some(LoroValue::String(s)) => s.to_string(),
                _ => String::new(),
            };
            let is_block = BLOCKS.contains(&name.as_str());
            if is_block && !lines.last().unwrap().is_empty() {
                lines.push(String::new());
            }
            if name == "attachment" {
                if let Some(LoroValue::Map(attrs)) = m.get("attributes") {
                    let s = |k: &str| match attrs.get(k) {
                        Some(LoroValue::String(s)) => s.to_string(),
                        _ => String::new(),
                    };
                    let size = match attrs.get("size") {
                        Some(LoroValue::I64(n)) => *n as u64,
                        Some(LoroValue::Double(n)) => *n as u64,
                        Some(LoroValue::String(s)) => s.parse().unwrap_or(0),
                        _ => 0,
                    };
                    let hash = s("hash");
                    if !hash.is_empty() {
                        let name = s("name");
                        lines.last_mut().unwrap().push_str(&name);
                        atts.push(AttachmentRow {
                            note_id: note_id.to_string(),
                            hash,
                            key: s("key"),
                            name,
                            mime: s("mime"),
                            size,
                        });
                    }
                }
            }
            if name == "secret" {
                // only the label is indexed; the value never leaves the note
                if let Some(LoroValue::Map(attrs)) = m.get("attributes") {
                    if let Some(LoroValue::String(l)) = attrs.get("label") {
                        lines.last_mut().unwrap().push_str(l);
                    }
                }
                lines.push(String::new());
                return;
            }
            if name == "hardBreak" {
                lines.push(String::new());
            }
            if let Some(children) = m.get("children") {
                walk(children, lines, atts, note_id);
            }
            if is_block {
                lines.push(String::new());
            }
        }
        _ => {}
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::{LoroList, LoroMap, LoroText};

    fn node(parent: &LoroList, name: &str) -> (LoroMap, LoroList) {
        let m = parent.push_container(LoroMap::new()).unwrap();
        m.insert("nodeName", name).unwrap();
        let attrs = m.insert_container("attributes", LoroMap::new()).unwrap();
        let _ = attrs;
        let children = m.insert_container("children", LoroList::new()).unwrap();
        (m, children)
    }

    #[test]
    fn extracts_title_and_body() {
        let doc = LoroDoc::new();
        let root = doc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        let children = root.insert_container("children", LoroList::new()).unwrap();
        let (_, p1) = node(&children, "paragraph");
        p1.push_container(LoroText::new()).unwrap().insert(0, "Покупки").unwrap();
        let (_, p2) = node(&children, "paragraph");
        p2.push_container(LoroText::new()).unwrap().insert(0, "молоко, хлеб").unwrap();
        let (att, _) = node(&children, "attachment");
        let attrs = att.get_or_create_container("attributes", LoroMap::new()).unwrap();
        attrs.insert("hash", "abc").unwrap();
        attrs.insert("name", "чек.pdf").unwrap();
        attrs.insert("size", 42).unwrap();
        doc.commit();
        let c = extract("n1", &doc);
        assert_eq!(c.title, "Покупки");
        assert_eq!(c.snippet, "молоко, хлеб чек.pdf");
        assert_eq!(c.attachments.len(), 1);
        assert_eq!(c.attachments[0].size, 42);
    }
}
