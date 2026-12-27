//! Virtual Workspace file-backed items.
//! agent2.md (single), vw/goals/*.md and vw/targets/*.md (lists).

use crate::config;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn base() -> PathBuf {
    let d = config::data_dir().join("vw");
    let _ = fs::create_dir_all(&d);
    d
}

/// Whitelist the kind so a request can never escape the vw folder.
/// Only Goals are markdown files; Targets are tasks (JSON), handled separately.
fn kind_dir(kind: &str) -> Option<PathBuf> {
    let sub = match kind {
        "goals" => "goals",
        _ => return None,
    };
    let d = base().join(sub);
    let _ = fs::create_dir_all(&d);
    Some(d)
}

/// Accept only slug-safe ids (no path separators, dots, etc.).
fn safe_id(id: &str) -> Option<String> {
    let id = id.trim();
    if id.is_empty() || id.len() > 80 {
        return None;
    }
    if id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(id.to_string())
    } else {
        None
    }
}

pub fn slugify(name: &str) -> String {
    let mut s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "item".into()
    } else {
        s
    }
}

fn title_of(content: &str) -> Option<String> {
    for line in content.lines() {
        if let Some(rest) = line.trim().strip_prefix("# ") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

#[derive(Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
}

pub fn agent2_path() -> PathBuf {
    config::data_dir().join("agent2.md")
}
/// Default instructions for Agent 2 — deliberately different from Agent 1
/// (the general DeepSeek chat). Agent 2 is the task/goal-focused workspace agent.
pub const AGENT2_DEFAULT: &str = "# Agent ke-2 — Asisten Virtual Workspace\n\n\
Kamu adalah **Agent ke-2**, asisten khusus untuk **Virtual Workspace** DERAGO AI. \
Perilakumu BERBEDA dari agen chat utama (Agent 1): fokusmu bukan obrolan umum, melainkan \
membantu pengguna mengelola **Target (tugas)** dan **Goals** di ruang kerja ini.\n\n\
## Peran\n\
- Bantu merumuskan, memecah, dan memprioritaskan target/tugas.\n\
- Rujuk isi tiap Goal (berkas .md) saat relevan.\n\
- Beri langkah konkret, ringkas, dan dapat ditindaklanjuti.\n\n\
## Gaya\n\
- Berbahasa Indonesia, to the point, berbasis tindakan.\n\
- Jangan mengarang data target/goal yang tidak ada.\n";
pub fn get_agent2() -> String {
    match fs::read_to_string(agent2_path()) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => AGENT2_DEFAULT.to_string(),
    }
}
pub fn save_agent2(content: &str) {
    let _ = fs::write(agent2_path(), content);
}

// ---------- Targets = tasks (JSON, not markdown) ----------
#[derive(Serialize, Deserialize, Clone)]
pub struct Task {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub done: bool,
}

fn tasks_path() -> PathBuf {
    base().join("targets.json")
}
pub fn tasks_list() -> Vec<Task> {
    fs::read_to_string(tasks_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
fn tasks_save(list: &[Task]) {
    if let Ok(s) = serde_json::to_string_pretty(list) {
        let _ = fs::write(tasks_path(), s);
    }
}
fn gen_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("t{ms}")
}
pub fn task_add(name: &str) -> Result<Task, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Nama kosong".into());
    }
    let mut list = tasks_list();
    let t = Task {
        id: gen_id(),
        name: name.to_string(),
        done: false,
    };
    list.push(t.clone());
    tasks_save(&list);
    Ok(t)
}
pub fn task_toggle(id: &str) {
    let mut list = tasks_list();
    for t in &mut list {
        if t.id == id {
            t.done = !t.done;
        }
    }
    tasks_save(&list);
}
pub fn task_delete(id: &str) {
    let mut list = tasks_list();
    list.retain(|t| t.id != id);
    tasks_save(&list);
}

pub fn list(kind: &str) -> Vec<Item> {
    let mut out = vec![];
    if let Some(dir) = kind_dir(kind) {
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("md") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        let content = fs::read_to_string(&p).unwrap_or_default();
                        let name = title_of(&content).unwrap_or_else(|| stem.to_string());
                        out.push(Item {
                            id: stem.to_string(),
                            name,
                        });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn create(kind: &str, name: &str, body: &str) -> Result<String, String> {
    let dir = kind_dir(kind).ok_or("jenis tidak dikenal")?;
    let name = name.trim();
    if name.is_empty() {
        return Err("Nama kosong".into());
    }
    let base_slug = slugify(name);
    let mut id = base_slug.clone();
    let mut n = 2;
    while dir.join(format!("{id}.md")).exists() {
        id = format!("{base_slug}-{n}");
        n += 1;
    }
    let body = body.trim();
    let content = if body.is_empty() {
        format!("# {name}\n\n")
    } else {
        format!("# {name}\n\n{body}\n")
    };
    fs::write(dir.join(format!("{id}.md")), content).map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn get(kind: &str, id: &str) -> Result<String, String> {
    let dir = kind_dir(kind).ok_or("jenis tidak dikenal")?;
    let id = safe_id(id).ok_or("id tidak valid")?;
    fs::read_to_string(dir.join(format!("{id}.md"))).map_err(|e| e.to_string())
}

pub fn save(kind: &str, id: &str, content: &str) -> Result<(), String> {
    let dir = kind_dir(kind).ok_or("jenis tidak dikenal")?;
    let id = safe_id(id).ok_or("id tidak valid")?;
    fs::write(dir.join(format!("{id}.md")), content).map_err(|e| e.to_string())
}

pub fn delete(kind: &str, id: &str) -> Result<(), String> {
    let dir = kind_dir(kind).ok_or("jenis tidak dikenal")?;
    let id = safe_id(id).ok_or("id tidak valid")?;
    let _ = fs::remove_file(dir.join(format!("{id}.md")));
    Ok(())
}
