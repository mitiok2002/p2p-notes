//! Unified tasks: standalone Quick Tasks (stored in Loro doc `"tasks"`) and Note Checklists
//! (stored inside `note:<uuid>` ProseMirror `taskList`/`taskItem` trees and indexed in SQLite).

use anyhow::{anyhow, bail, Result};
use loro::{Container, LoroList, LoroMap, LoroText, LoroValue, ValueOrContainer};
use serde::Serialize;

use crate::{now_ms, Core, Event};

pub const TASKS_DOC: &str = "tasks";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct QuickTask {
    pub id: String,
    pub text: String,
    pub due: Option<String>,
    pub done: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NoteCheckItem {
    pub item_idx: usize,
    pub text: String,
    pub checked: bool,
    pub due: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NoteChecklist {
    pub note_id: String,
    pub note_title: String,
    pub folder_id: String,
    pub updated_at: i64,
    pub items: Vec<NoteCheckItem>,
}

fn normalize_due(due: Option<&str>) -> Option<String> {
    due.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl Core {
    // ------------------------------------------------------------------ quick tasks

    pub fn list_quick_tasks(&self) -> Result<Vec<QuickTask>> {
        let doc = self.doc(TASKS_DOC)?;
        let LoroValue::Map(items) = doc.get_map("items").get_deep_value() else {
            return Ok(Vec::new());
        };
        let mut out: Vec<QuickTask> = items
            .iter()
            .filter_map(|(id, v)| {
                let LoroValue::Map(m) = v else { return None };
                if matches!(m.get("deleted"), Some(LoroValue::Bool(true))) {
                    return None;
                }
                let text = match m.get("text") {
                    Some(LoroValue::String(s)) => s.to_string(),
                    _ => String::new(),
                };
                let due = match m.get("due") {
                    Some(LoroValue::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
                    _ => None,
                };
                let done = matches!(m.get("done"), Some(LoroValue::Bool(true)));
                let i = |k: &str| match m.get(k) {
                    Some(LoroValue::I64(n)) => *n,
                    Some(LoroValue::Double(n)) => *n as i64,
                    _ => 0,
                };
                Some(QuickTask {
                    id: id.to_string(),
                    text,
                    due,
                    done,
                    created_at: i("created_at"),
                    updated_at: i("updated_at"),
                })
            })
            .collect();

        out.sort_by(|a, b| {
            a.done.cmp(&b.done).then_with(|| {
                if !a.done {
                    // Open tasks: dated ascending first, then undated by created_at DESC.
                    match (&a.due, &b.due) {
                        (Some(da), Some(db)) => da
                            .cmp(db)
                            .then_with(|| b.created_at.cmp(&a.created_at))
                            .then_with(|| a.id.cmp(&b.id)),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => b.created_at.cmp(&a.created_at).then_with(|| a.id.cmp(&b.id)),
                    }
                } else {
                    // Completed tasks: updated_at DESC.
                    b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id))
                }
            })
        });
        Ok(out)
    }

    pub fn create_quick_task(&self, text: &str, due: Option<&str>) -> Result<String> {
        let text = text.trim();
        if text.is_empty() {
            bail!("Текст задачи не может быть пустым");
        }
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let due = normalize_due(due);
        self.edit(TASKS_DOC, |doc| {
            let m = doc.get_map("items").insert_container(&id, LoroMap::new())?;
            m.insert("text", text)?;
            match &due {
                Some(d) => m.insert("due", d.as_str())?,
                None => m.insert("due", LoroValue::Null)?,
            }
            m.insert("done", false)?;
            m.insert("created_at", now)?;
            m.insert("updated_at", now)?;
            Ok(())
        })?;
        Ok(id)
    }

    pub fn update_quick_task(
        &self,
        id: &str,
        text: Option<&str>,
        due: Option<&str>,
        clear_due: Option<bool>,
        done: Option<bool>,
    ) -> Result<()> {
        let now = now_ms();
        self.edit(TASKS_DOC, |doc| {
            let m = match doc.get_map("items").get(id) {
                Some(ValueOrContainer::Container(c)) => c.into_map().map_err(|_| anyhow!("bad task"))?,
                _ => bail!("task {id} not found"),
            };
            if let Some(t) = text {
                let t = t.trim();
                if t.is_empty() {
                    bail!("Текст задачи не может быть пустым");
                }
                m.insert("text", t)?;
            }
            if clear_due == Some(true) {
                m.insert("due", LoroValue::Null)?;
            } else if let Some(d) = due {
                match normalize_due(Some(d)) {
                    Some(dd) => m.insert("due", dd.as_str())?,
                    None => m.insert("due", LoroValue::Null)?,
                }
            }
            if let Some(d) = done {
                m.insert("done", d)?;
            }
            m.insert("updated_at", now)?;
            Ok(())
        })
    }

    pub fn delete_quick_task(&self, id: &str) -> Result<()> {
        self.edit(TASKS_DOC, |doc| {
            let items = doc.get_map("items");
            if items.get(id).is_none() {
                bail!("task {id} not found");
            }
            items.delete(id)?;
            Ok(())
        })
    }

    pub fn clear_completed_quick_tasks(&self, scope: &str, today: &str) -> Result<usize> {
        let tasks = self.list_quick_tasks()?;
        let to_delete: Vec<String> = match scope {
            "today" => tasks
                .into_iter()
                .filter(|t| t.done && t.due.as_deref().is_some_and(|d| d <= today))
                .map(|t| t.id)
                .collect(),
            "upcoming" => tasks
                .into_iter()
                .filter(|t| t.done && t.due.as_deref().is_some_and(|d| d > today))
                .map(|t| t.id)
                .collect(),
            "quick" | "inbox" | "all" => tasks.into_iter().filter(|t| t.done).map(|t| t.id).collect(),
            other => bail!("unknown scope {other}"),
        };
        if to_delete.is_empty() {
            return Ok(0);
        }
        let count = to_delete.len();
        self.edit(TASKS_DOC, |doc| {
            let items = doc.get_map("items");
            for id in &to_delete {
                items.delete(id)?;
            }
            Ok(())
        })?;
        Ok(count)
    }

    // ------------------------------------------------------------------ note checklists

    pub fn list_note_checklists(&self) -> Result<Vec<NoteChecklist>> {
        self.inner.store.lock().unwrap().list_note_checklists()
    }

    pub fn toggle_note_check_item(&self, note_id: &str, item_idx: usize) -> Result<()> {
        self.ensure_regular_note_exists(note_id)?;
        let (_, bytes) = self.edit_with_bytes(&crate::note_doc_id(note_id), |doc| {
            let item = find_task_item(&doc.get_map("doc"), item_idx)
                .ok_or_else(|| anyhow!("task item {item_idx} not found"))?;
            let attrs = ensure_map(&item, "attributes")?;
            let cur = matches!(
                attrs.get("checked"),
                Some(ValueOrContainer::Value(LoroValue::Bool(true)))
            );
            attrs.insert("checked", !cur)?;
            Ok(())
        })?;
        self.emit_note_checklist_events(note_id, bytes);
        Ok(())
    }

    pub fn set_note_check_due(&self, note_id: &str, item_idx: usize, due: Option<&str>) -> Result<()> {
        self.ensure_regular_note_exists(note_id)?;
        let due = normalize_due(due);
        let (_, bytes) = self.edit_with_bytes(&crate::note_doc_id(note_id), |doc| {
            let item = find_task_item(&doc.get_map("doc"), item_idx)
                .ok_or_else(|| anyhow!("task item {item_idx} not found"))?;
            let attrs = ensure_map(&item, "attributes")?;
            match &due {
                Some(d) => attrs.insert("due", d.as_str())?,
                None => attrs.insert("due", LoroValue::Null)?,
            }
            Ok(())
        })?;
        self.emit_note_checklist_events(note_id, bytes);
        Ok(())
    }

    pub fn add_note_check_item(&self, note_id: &str, text: &str, due: Option<&str>) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            bail!("Текст задачи не может быть пустым");
        }
        self.ensure_regular_note_exists(note_id)?;
        let due = normalize_due(due);
        let (_, bytes) = self.edit_with_bytes(&crate::note_doc_id(note_id), |doc| {
            let root = doc.get_map("doc");
            if !matches!(
                root.get("nodeName"),
                Some(ValueOrContainer::Value(LoroValue::String(ref s))) if s.as_str() == "doc"
            ) {
                root.insert("nodeName", "doc")?;
            }
            ensure_map(&root, "attributes")?;
            let children = ensure_list(&root, "children")?;

            let mut target_list: Option<LoroList> = None;
            for i in (0..children.len()).rev() {
                if let Some(ValueOrContainer::Container(Container::Map(m))) = children.get(i) {
                    if map_node_name(&m) == "taskList" {
                        target_list = Some(ensure_list(&m, "children")?);
                        break;
                    }
                }
            }
            let list = match target_list {
                Some(l) => l,
                None => {
                    let tl = children.push_container(LoroMap::new())?;
                    tl.insert("nodeName", "taskList")?;
                    tl.insert_container("attributes", LoroMap::new())?;
                    tl.insert_container("children", LoroList::new())?
                }
            };

            let ti = list.push_container(LoroMap::new())?;
            ti.insert("nodeName", "taskItem")?;
            let attrs = ti.insert_container("attributes", LoroMap::new())?;
            attrs.insert("checked", false)?;
            if let Some(d) = &due {
                attrs.insert("due", d.as_str())?;
            }
            let ti_children = ti.insert_container("children", LoroList::new())?;
            let p = ti_children.push_container(LoroMap::new())?;
            p.insert("nodeName", "paragraph")?;
            p.insert_container("attributes", LoroMap::new())?;
            let p_children = p.insert_container("children", LoroList::new())?;
            p_children.push_container(LoroText::new())?.insert(0, text)?;
            Ok(())
        })?;
        self.emit_note_checklist_events(note_id, bytes);
        Ok(())
    }

    pub fn clear_note_completed_items(&self, note_id: &str) -> Result<usize> {
        self.ensure_regular_note_exists(note_id)?;
        let (removed, bytes) = self.edit_with_bytes(&crate::note_doc_id(note_id), |doc| {
            let root = doc.get_map("doc");
            let Some(ValueOrContainer::Container(Container::List(children))) = root.get("children") else {
                return Ok(0);
            };
            let removed = prune_checked_items(&children)?;
            if removed > 0 && children.len() == 0 {
                let p = children.push_container(LoroMap::new())?;
                p.insert("nodeName", "paragraph")?;
                p.insert_container("attributes", LoroMap::new())?;
                p.insert_container("children", LoroList::new())?;
            }
            Ok(removed)
        })?;
        self.emit_note_checklist_events(note_id, bytes);
        Ok(removed)
    }

    pub fn create_note_list(&self, title: &str, folder: Option<&str>) -> Result<String> {
        let title = title.trim();
        let folder_id = folder.unwrap_or("");
        let id = self.create_note_with_checklist(folder_id, true)?;
        let (_, bytes) = self.edit_with_bytes(&crate::note_doc_id(&id), |doc| {
            let root = doc.get_map("doc");
            root.insert("nodeName", "doc")?;
            ensure_map(&root, "attributes")?;
            let children = ensure_list(&root, "children")?;
            let h = children.push_container(LoroMap::new())?;
            h.insert("nodeName", "heading")?;
            let attrs = h.insert_container("attributes", LoroMap::new())?;
            attrs.insert("level", 1i64)?;
            let h_children = h.insert_container("children", LoroList::new())?;
            if !title.is_empty() {
                h_children.push_container(LoroText::new())?.insert(0, title)?;
            }
            Ok(())
        })?;
        self.emit_note_checklist_events(&id, bytes);
        Ok(id)
    }

    fn ensure_regular_note_exists(&self, note_id: &str) -> Result<()> {
        let doc = self.doc(crate::CATALOG)?;
        let entry = Self::note_entry(&doc, note_id)?;
        if matches!(
            entry.get("purged"),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        ) {
            bail!("note {note_id} is purged");
        }
        Ok(())
    }

    fn emit_note_checklist_events(&self, note_id: &str, bytes: Option<Vec<u8>>) {
        if let Some(data) = bytes {
            self.emit(Event::NoteUpdated {
                id: note_id.to_string(),
                data,
            });
            self.emit(Event::NotesChanged);
            self.emit(Event::TasksChanged);
        }
    }
}

fn ensure_map(parent: &LoroMap, key: &str) -> Result<LoroMap> {
    match parent.get(key) {
        Some(ValueOrContainer::Container(Container::Map(m))) => Ok(m),
        _ => Ok(parent.insert_container(key, LoroMap::new())?),
    }
}

fn ensure_list(parent: &LoroMap, key: &str) -> Result<LoroList> {
    match parent.get(key) {
        Some(ValueOrContainer::Container(Container::List(l))) => Ok(l),
        _ => Ok(parent.insert_container(key, LoroList::new())?),
    }
}

fn map_node_name(m: &LoroMap) -> String {
    match m.get("nodeName") {
        Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(),
        _ => String::new(),
    }
}

fn find_task_item(root: &LoroMap, target_idx: usize) -> Option<LoroMap> {
    let mut cur = 0usize;
    find_task_item_in_map(root, target_idx, &mut cur)
}

fn find_task_item_in_map(m: &LoroMap, target_idx: usize, cur: &mut usize) -> Option<LoroMap> {
    if map_node_name(m) == "taskItem" {
        if *cur == target_idx {
            return Some(m.clone());
        }
        *cur += 1;
    }
    if let Some(ValueOrContainer::Container(Container::List(children))) = m.get("children") {
        for i in 0..children.len() {
            if let Some(ValueOrContainer::Container(Container::Map(child))) = children.get(i) {
                if let Some(found) = find_task_item_in_map(&child, target_idx, cur) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn count_checked_in_map(m: &LoroMap) -> usize {
    let mut count = 0;
    if map_node_name(m) == "taskItem" {
        if is_task_item_checked(m) {
            count += 1;
        }
    }
    if let Some(ValueOrContainer::Container(Container::List(children))) = m.get("children") {
        for i in 0..children.len() {
            if let Some(ValueOrContainer::Container(Container::Map(child))) = children.get(i) {
                count += count_checked_in_map(&child);
            }
        }
    }
    count
}

fn is_task_item_checked(m: &LoroMap) -> bool {
    match m.get("attributes") {
        Some(ValueOrContainer::Container(Container::Map(attrs))) => matches!(
            attrs.get("checked"),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        ),
        Some(ValueOrContainer::Value(LoroValue::Map(attrs))) => {
            matches!(attrs.get("checked"), Some(LoroValue::Bool(true)))
        }
        _ => false,
    }
}

fn prune_checked_items(list: &LoroList) -> Result<usize> {
    let mut removed = 0;
    for i in (0..list.len()).rev() {
        let Some(ValueOrContainer::Container(Container::Map(m))) = list.get(i) else {
            continue;
        };
        let name = map_node_name(&m);
        if name == "taskItem" {
            if is_task_item_checked(&m) {
                let c = count_checked_in_map(&m).max(1);
                list.delete(i, 1)?;
                removed += c;
            } else if let Some(ValueOrContainer::Container(Container::List(ch))) = m.get("children") {
                removed += prune_checked_items(&ch)?;
            }
        } else if name == "taskList" {
            if let Some(ValueOrContainer::Container(Container::List(ch))) = m.get("children") {
                removed += prune_checked_items(&ch)?;
                if ch.len() == 0 {
                    list.delete(i, 1)?;
                }
            }
        } else if let Some(ValueOrContainer::Container(Container::List(ch))) = m.get("children") {
            removed += prune_checked_items(&ch)?;
        }
    }
    Ok(removed)
}
