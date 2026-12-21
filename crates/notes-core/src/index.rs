//! Extracts title, plain text, attachments, inline `#tags` and `taskItem` checklists from a note document.
//!
//! Notes are edited in the UI through `loro-prosemirror`, which stores the ProseMirror tree in the
//! root map `doc`: every node is a map with `nodeName`, `attributes` and `children`; text runs are
//! LoroText values (which preserve rich-text marks like `code` and `link`).

use std::collections::HashSet;

use loro::{Container, LoroDoc, LoroList, LoroMap, LoroText, LoroValue, TextDelta, ValueOrContainer};

use crate::store::AttachmentRow;

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedCheckItem {
    pub item_idx: usize,
    pub text: String,
    pub checked: bool,
    pub due: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct NoteContent {
    pub title: String,
    pub snippet: String,
    pub body: String,
    pub source: String,
    pub attachments: Vec<AttachmentRow>,
    pub inline_tags: Vec<String>,
    pub checklist: Vec<ExtractedCheckItem>,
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
    let root = doc.get_map("doc");
    let mut state = WalkState {
        lines: vec![String::new()],
        snippet_lines: vec![String::new()],
        tag_buf: String::new(),
        atts: Vec::new(),
        checklist: Vec::new(),
        task_stack: Vec::new(),
        note_id,
    };
    walk_map(&root, &mut state, false);
    let lines: Vec<String> = state
        .lines
        .into_iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let snip_lines: Vec<String> = state
        .snippet_lines
        .into_iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && l != "☐" && l != "☑")
        .collect();
    let title = snip_lines
        .first()
        .map(|l| l.strip_prefix("☐ ").or_else(|| l.strip_prefix("☑ ")).unwrap_or(l))
        .or_else(|| lines.first().map(|l| l.as_str()))
        .map(|l| truncate(l, 120))
        .unwrap_or_default();
    let snippet = truncate(&snip_lines.iter().skip(1).cloned().collect::<Vec<_>>().join("\n"), 200);
    let inline_tags = extract_inline_tags(&state.tag_buf);
    for item in &mut state.checklist {
        item.text = item.text.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let meta = doc.get_map("meta");
    let source = map_str(&meta, "source");
    NoteContent {
        title,
        snippet,
        body: lines.join("\n"),
        source,
        attachments: state.atts,
        inline_tags,
        checklist: state.checklist,
    }
}

struct WalkState<'a> {
    lines: Vec<String>,
    snippet_lines: Vec<String>,
    tag_buf: String,
    atts: Vec<AttachmentRow>,
    checklist: Vec<ExtractedCheckItem>,
    task_stack: Vec<Option<usize>>,
    note_id: &'a str,
}

impl WalkState<'_> {
    fn push_plain(&mut self, s: &str, collect_tags: bool) {
        self.lines.last_mut().unwrap().push_str(s);
        self.snippet_lines.last_mut().unwrap().push_str(s);
        if collect_tags {
            self.tag_buf.push_str(s);
        } else {
            self.tag_buf.push(' ');
        }
        if let Some(&Some(idx)) = self.task_stack.last() {
            self.checklist[idx].text.push_str(s);
        }
    }

    fn push_block_break(&mut self) {
        if !self.lines.last().unwrap().is_empty() {
            self.lines.push(String::new());
        }
        let snip_last = self.snippet_lines.last().unwrap();
        if !snip_last.is_empty() && snip_last != "☐ " && snip_last != "☑ " {
            self.snippet_lines.push(String::new());
        }
        if !self.tag_buf.ends_with(' ') {
            self.tag_buf.push(' ');
        }
        if let Some(&Some(idx)) = self.task_stack.last() {
            if !self.checklist[idx].text.is_empty() && !self.checklist[idx].text.ends_with(' ') {
                self.checklist[idx].text.push(' ');
            }
        }
    }
}

fn map_str(m: &LoroMap, key: &str) -> String {
    match m.get(key) {
        Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(),
        _ => String::new(),
    }
}

fn attr_str(attrs: &LoroValue, key: &str) -> String {
    if let LoroValue::Map(m) = attrs {
        if let Some(LoroValue::String(s)) = m.get(key) {
            return s.to_string();
        }
    }
    String::new()
}

fn walk_map(m: &LoroMap, state: &mut WalkState<'_>, in_code: bool) {
    let name = map_str(m, "nodeName");
    let is_block = BLOCKS.contains(&name.as_str());
    if is_block {
        state.push_block_break();
    }

    if name == "attachment" {
        if let Some(attrs) = m.get("attributes").map(|v| v.get_deep_value()) {
            let hash = attr_str(&attrs, "hash");
            if !hash.is_empty() {
                let att_name = attr_str(&attrs, "name");
                state.lines.last_mut().unwrap().push_str(&att_name);
                let mime = attr_str(&attrs, "mime");
                if !mime.to_ascii_lowercase().starts_with("image/") {
                    state.snippet_lines.last_mut().unwrap().push_str(&att_name);
                }
                let size = if let LoroValue::Map(am) = &attrs {
                    match am.get("size") {
                        Some(LoroValue::I64(n)) => *n as u64,
                        Some(LoroValue::Double(n)) => *n as u64,
                        Some(LoroValue::String(s)) => s.parse().unwrap_or(0),
                        _ => 0,
                    }
                } else {
                    0
                };
                state.atts.push(AttachmentRow {
                    note_id: state.note_id.to_string(),
                    hash,
                    key: attr_str(&attrs, "key"),
                    name: att_name,
                    mime,
                    size,
                });
            }
        }
    }

    if name == "secret" {
        // only the label is indexed; the value never leaves the note
        if let Some(LoroValue::Map(attrs)) = m.get("attributes").map(|v| v.get_deep_value()) {
            if let Some(LoroValue::String(l)) = attrs.get("label") {
                state.lines.last_mut().unwrap().push_str(l);
                state.snippet_lines.last_mut().unwrap().push_str(l);
            }
        }
        state.push_block_break();
        return;
    }

    if name == "hardBreak" {
        state.lines.push(String::new());
        state.snippet_lines.push(String::new());
        state.tag_buf.push(' ');
        if let Some(&Some(idx)) = state.task_stack.last() {
            state.checklist[idx].text.push(' ');
        }
    }

    let mut pushed_task = false;
    if name == "taskItem" {
        let attrs = m.get("attributes").map(|v| v.get_deep_value());
        let checked = matches!(
            attrs.as_ref(),
            Some(LoroValue::Map(am)) if matches!(am.get("checked"), Some(LoroValue::Bool(true)))
        );
        if !state.snippet_lines.last().unwrap().is_empty() {
            state.snippet_lines.push(String::new());
        }
        state
            .snippet_lines
            .last_mut()
            .unwrap()
            .push_str(if checked { "☑ " } else { "☐ " });
        let due = attrs.as_ref().and_then(|a| {
            let s = attr_str(a, "due");
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        });
        let item_idx = state.checklist.len();
        state.checklist.push(ExtractedCheckItem {
            item_idx,
            text: String::new(),
            checked,
            due,
        });
        state.task_stack.push(Some(item_idx));
        pushed_task = true;
    } else if name == "taskList" {
        state.task_stack.push(None);
        pushed_task = true;
    }

    let child_in_code = in_code || name == "codeBlock";
    if let Some(children) = m.get("children") {
        match children {
            ValueOrContainer::Container(Container::List(list)) => {
                walk_list(&list, state, child_in_code);
            }
            ValueOrContainer::Value(val) => {
                walk_value(&val, state, child_in_code);
            }
            _ => {}
        }
    }

    if pushed_task {
        state.task_stack.pop();
    }
    if name == "taskItem" {
        let snip_last = state.snippet_lines.last().unwrap();
        if snip_last == "☐ " || snip_last == "☑ " {
            state.snippet_lines.push(String::new());
        }
    }
    if is_block {
        state.push_block_break();
    }
}

fn walk_list(list: &LoroList, state: &mut WalkState<'_>, in_code: bool) {
    for i in 0..list.len() {
        match list.get(i) {
            Some(ValueOrContainer::Container(c)) => match c {
                Container::Map(m) => walk_map(&m, state, in_code),
                Container::List(l) => walk_list(&l, state, in_code),
                Container::Text(t) => walk_text(&t, state, in_code),
                _ => {}
            },
            Some(ValueOrContainer::Value(v)) => walk_value(&v, state, in_code),
            None => {}
        }
    }
}

fn walk_text(t: &LoroText, state: &mut WalkState<'_>, in_code: bool) {
    for delta in t.to_delta() {
        if let TextDelta::Insert { insert, attributes } = delta {
            let has_code_or_link = attributes.as_ref().is_some_and(|a| {
                a.get("code")
                    .is_some_and(|v| !matches!(v, LoroValue::Null | LoroValue::Bool(false)))
                    || a.get("link")
                        .is_some_and(|v| !matches!(v, LoroValue::Null | LoroValue::Bool(false)))
            });
            state.push_plain(&insert, !in_code && !has_code_or_link);
        }
    }
}

fn walk_value(v: &LoroValue, state: &mut WalkState<'_>, in_code: bool) {
    match v {
        LoroValue::String(s) => state.push_plain(s, !in_code),
        LoroValue::List(items) => {
            for i in items.iter() {
                walk_value(i, state, in_code);
            }
        }
        LoroValue::Map(m) => {
            let name = match m.get("nodeName") {
                Some(LoroValue::String(s)) => s.to_string(),
                _ => String::new(),
            };
            let is_block = BLOCKS.contains(&name.as_str());
            if is_block {
                state.push_block_break();
            }
            if name == "secret" {
                if let Some(LoroValue::Map(attrs)) = m.get("attributes") {
                    if let Some(LoroValue::String(l)) = attrs.get("label") {
                        state.lines.last_mut().unwrap().push_str(l);
                        state.snippet_lines.last_mut().unwrap().push_str(l);
                    }
                }
                state.push_block_break();
                return;
            }
            if name == "hardBreak" {
                state.lines.push(String::new());
                state.snippet_lines.push(String::new());
                state.tag_buf.push(' ');
            }
            let child_in_code = in_code || name == "codeBlock";
            if let Some(children) = m.get("children") {
                walk_value(children, state, child_in_code);
            }
            if is_block {
                state.push_block_break();
            }
        }
        _ => {}
    }
}

pub fn normalize_tag(raw: &str) -> String {
    raw.trim().trim_start_matches('#').trim().to_lowercase()
}

pub fn extract_inline_tags(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for word in text.split_whitespace() {
        if word.contains("://")
            || word.starts_with("http:")
            || word.starts_with("https:")
            || word.starts_with("mailto:")
        {
            continue;
        }
        let mut prev: Option<char> = None;
        let mut iter = word.char_indices().peekable();
        while let Some((idx, ch)) = iter.next() {
            if ch == '#' {
                let prev_ok = match prev {
                    None => true,
                    Some(p) => {
                        !p.is_alphanumeric()
                            && !matches!(p, '_' | '-' | '/' | '.' | '#' | '?' | '=' | '&' | ':')
                    }
                };
                if prev_ok {
                    let start = idx + ch.len_utf8();
                    let mut end = start;
                    for (j, c) in word[start..].char_indices() {
                        if c.is_alphanumeric() || c == '_' || c == '-' {
                            end = start + j + c.len_utf8();
                        } else {
                            break;
                        }
                    }
                    let cand = &word[start..end];
                    if !cand.is_empty() && cand.chars().any(|c| c.is_alphabetic()) {
                        let norm = cand.to_lowercase();
                        if seen.insert(norm.clone()) {
                            out.push(norm);
                        }
                    }
                }
            }
            prev = Some(ch);
        }
    }
    out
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
        assert_eq!(c.snippet, "молоко, хлеб\nчек.pdf");
        assert_eq!(c.attachments.len(), 1);
        assert_eq!(c.attachments[0].size, 42);
    }

    #[test]
    fn snippet_preserves_lines_checkmarks_and_skips_image_names() {
        let doc = LoroDoc::new();
        let root = doc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        let children = root.insert_container("children", LoroList::new()).unwrap();

        let (_, title) = node(&children, "paragraph");
        title.push_container(LoroText::new()).unwrap().insert(0, "Заголовок").unwrap();
        let (_, p1) = node(&children, "paragraph");
        p1.push_container(LoroText::new()).unwrap().insert(0, "Первый абзац").unwrap();
        let (_, p2) = node(&children, "paragraph");
        p2.push_container(LoroText::new()).unwrap().insert(0, "Второй абзац").unwrap();

        let (att, _) = node(&children, "attachment");
        let attrs = att.get_or_create_container("attributes", LoroMap::new()).unwrap();
        attrs.insert("hash", "img1").unwrap();
        attrs.insert("name", "Снимок экрана.png").unwrap();
        attrs.insert("mime", "image/png").unwrap();
        attrs.insert("size", 1024).unwrap();

        let (_, tl) = node(&children, "taskList");
        let (ti0, ti0_ch) = node(&tl, "taskItem");
        let a0 = ti0.get_or_create_container("attributes", LoroMap::new()).unwrap();
        a0.insert("checked", false).unwrap();
        let (_, tp0) = node(&ti0_ch, "paragraph");
        tp0.push_container(LoroText::new()).unwrap().insert(0, "Хлеб").unwrap();

        let (ti1, ti1_ch) = node(&tl, "taskItem");
        let a1 = ti1.get_or_create_container("attributes", LoroMap::new()).unwrap();
        a1.insert("checked", true).unwrap();
        let (_, tp1) = node(&ti1_ch, "paragraph");
        tp1.push_container(LoroText::new()).unwrap().insert(0, "Молоко").unwrap();
        doc.commit();

        let c = extract("n1", &doc);
        assert_eq!(c.title, "Заголовок");
        assert!(c.body.contains("Снимок экрана.png"));
        assert!(!c.snippet.contains("Снимок экрана.png"));
        assert_eq!(c.snippet, "Первый абзац\nВторой абзац\n☐ Хлеб\n☑ Молоко");
    }

    #[test]
    fn extracts_inline_tags_skipping_code_links_digits_urls() {
        let doc = LoroDoc::new();
        let root = doc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        let children = root.insert_container("children", LoroList::new()).unwrap();

        let (_, p1) = node(&children, "paragraph");
        let t1 = p1.push_container(LoroText::new()).unwrap();
        t1.insert(0, "Note #Work #123 (#Проект-2026) https://a.b/#frag foo.html#anc #dup #DUP ")
            .unwrap();
        let len = t1.len_unicode();
        t1.insert(len, "#codetag").unwrap();
        t1.mark(len..t1.len_unicode(), "code", true).unwrap();
        let len2 = t1.len_unicode();
        t1.insert(len2, " #linktag").unwrap();
        t1.mark(len2 + 1..t1.len_unicode(), "link", LoroValue::from("https://x.y/#linktag"))
            .unwrap();

        let (_, cb) = node(&children, "codeBlock");
        cb.push_container(LoroText::new()).unwrap().insert(0, "#incodeblock").unwrap();
        doc.commit();

        let c = extract("n1", &doc);
        assert_eq!(c.inline_tags, vec!["work", "проект-2026", "dup"]);
    }

    #[test]
    fn extracts_nested_checklist_in_document_order() {
        let doc = LoroDoc::new();
        let root = doc.get_map("doc");
        root.insert("nodeName", "doc").unwrap();
        let children = root.insert_container("children", LoroList::new()).unwrap();
        let (_, tl) = node(&children, "taskList");

        let (ti0, ti0_ch) = node(&tl, "taskItem");
        let a0 = ti0.get_or_create_container("attributes", LoroMap::new()).unwrap();
        a0.insert("checked", false).unwrap();
        a0.insert("due", "2026-12-20").unwrap();
        let (_, p0) = node(&ti0_ch, "paragraph");
        p0.push_container(LoroText::new()).unwrap().insert(0, "Parent task").unwrap();

        let (_, sub_tl) = node(&ti0_ch, "taskList");
        let (ti1, ti1_ch) = node(&sub_tl, "taskItem");
        let a1 = ti1.get_or_create_container("attributes", LoroMap::new()).unwrap();
        a1.insert("checked", true).unwrap();
        let (_, p1) = node(&ti1_ch, "paragraph");
        p1.push_container(LoroText::new()).unwrap().insert(0, "Child task").unwrap();
        doc.commit();

        let c = extract("n1", &doc);
        assert_eq!(
            c.checklist,
            vec![
                ExtractedCheckItem {
                    item_idx: 0,
                    text: "Parent task".into(),
                    checked: false,
                    due: Some("2026-12-20".into()),
                },
                ExtractedCheckItem {
                    item_idx: 1,
                    text: "Child task".into(),
                    checked: true,
                    due: None,
                },
            ]
        );
    }
}
