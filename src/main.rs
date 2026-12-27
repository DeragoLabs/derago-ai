// DERAGO AI — Tauri desktop client for the official DeepSeek API.
#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod agent;
mod config;
mod db;
mod llm;
mod prompt;
mod skills;
mod state;
mod tools;
mod vworkspace;

use config::{Config, MODELS};
use serde_json::{json, Value};
use state::{AppState, Pending};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, State};

// ---------- config ----------

#[tauri::command]
fn get_config(state: State<AppState>) -> Value {
    let c = state.cfg.lock().unwrap();
    json!({
        "has_key": !c.api_key.trim().is_empty(),
        "profile": c.profile,
        "provider": c.provider,
        "model": c.model,
        "models": MODELS,
        "theme": c.theme,
        "language": c.language,
        "voice": c.voice,
        "tools_enabled": c.tools_enabled,
        "auto_tools": c.auto_tools,
        "virtual_workspace": c.virtual_workspace,
        "agent2_key": c.agent2_key,
        "has_agent2": !c.agent2_key.trim().is_empty(),
        "temperature": c.temperature,
        "max_tokens": c.max_tokens,
    })
}

fn mutate_cfg(state: &State<AppState>, f: impl FnOnce(&mut Config)) {
    let mut c = state.cfg.lock().unwrap();
    f(&mut c);
    c.save();
}

#[tauri::command]
fn set_key(state: State<AppState>, key: String) {
    mutate_cfg(&state, |c| c.api_key = key.trim().to_string());
}
#[tauri::command]
fn set_profile(state: State<AppState>, profile: String) {
    mutate_cfg(&state, |c| c.profile = profile.trim().to_string());
}
#[tauri::command]
fn set_provider(state: State<AppState>, provider: String) {
    // Only DeepSeek is available for now; other providers are coming soon.
    let p = provider.trim();
    if p == "deepseek" {
        mutate_cfg(&state, |c| c.provider = p.to_string());
    }
}
#[tauri::command]
fn set_model(state: State<AppState>, model: String) {
    mutate_cfg(&state, |c| c.model = model);
}
#[tauri::command]
fn set_theme(state: State<AppState>, theme: String) {
    mutate_cfg(&state, |c| c.theme = theme);
}
#[tauri::command]
fn set_language(state: State<AppState>, language: String) {
    mutate_cfg(&state, |c| c.language = language);
}
#[tauri::command]
fn set_voice(state: State<AppState>, voice: bool) {
    mutate_cfg(&state, |c| c.voice = voice);
}
#[tauri::command]
fn set_tools(state: State<AppState>, enabled: bool) {
    mutate_cfg(&state, |c| c.tools_enabled = enabled);
}
#[tauri::command]
fn set_auto_tools(state: State<AppState>, auto: bool) {
    mutate_cfg(&state, |c| c.auto_tools = auto);
    // Turning the setting off also clears any session-wide "always allow".
    if !auto {
        state.auto_session.store(false, Ordering::SeqCst);
    }
}
#[tauri::command]
fn set_virtual_workspace(state: State<AppState>, enabled: bool) {
    mutate_cfg(&state, |c| c.virtual_workspace = enabled);
}
// ---------- Virtual Workspace files (agent2.md, goals/*.md, targets/*.md) ----------
#[tauri::command]
fn get_agent2_md() -> String {
    vworkspace::get_agent2()
}
#[tauri::command]
fn save_agent2_md(content: String) {
    vworkspace::save_agent2(&content);
}
#[tauri::command]
fn vw_list(kind: String) -> Vec<vworkspace::Item> {
    vworkspace::list(&kind)
}
#[tauri::command]
fn vw_create(kind: String, name: String, body: String) -> Result<String, String> {
    vworkspace::create(&kind, &name, &body)
}
#[tauri::command]
fn vw_get(kind: String, id: String) -> Result<String, String> {
    vworkspace::get(&kind, &id)
}
#[tauri::command]
fn vw_save(kind: String, id: String, content: String) -> Result<(), String> {
    vworkspace::save(&kind, &id, &content)
}
#[tauri::command]
fn vw_delete(kind: String, id: String) -> Result<(), String> {
    vworkspace::delete(&kind, &id)
}
#[tauri::command]
fn vw_tasks_list() -> Vec<vworkspace::Task> {
    vworkspace::tasks_list()
}
#[tauri::command]
fn vw_task_add(name: String) -> Result<vworkspace::Task, String> {
    vworkspace::task_add(&name)
}
#[tauri::command]
fn vw_task_toggle(id: String) {
    vworkspace::task_toggle(&id);
}
#[tauri::command]
fn vw_task_delete(id: String) {
    vworkspace::task_delete(&id);
}
// ---------- Update check (GitHub Releases) ----------
fn version_newer(latest: &str, current: &str) -> bool {
    let parse = |s: &str| {
        s.trim().trim_start_matches('v')
            .split(['.', '-', '+'])
            .filter_map(|p| p.parse::<u32>().ok())
            .collect::<Vec<_>>()
    };
    let a = parse(latest);
    let b = parse(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

#[tauri::command]
fn get_update_info(state: State<AppState>) -> Value {
    let repo = { state.cfg.lock().unwrap().gh_repo.clone() };
    json!({ "current": env!("CARGO_PKG_VERSION"), "repo": repo })
}

#[tauri::command]
fn set_github_repo(state: State<AppState>, repo: String) {
    let r = repo.trim().trim_start_matches("https://github.com/").trim_end_matches('/').to_string();
    mutate_cfg(&state, |c| c.gh_repo = r);
}

/// Check the configured GitHub repo's latest release against the running version.
#[tauri::command]
fn check_update(state: State<AppState>) -> Result<Value, String> {
    let repo = { state.cfg.lock().unwrap().gh_repo.clone() };
    let repo = repo.trim();
    if repo.is_empty() {
        return Err("Repo GitHub belum diset".into());
    }
    let current = env!("CARGO_PKG_VERSION");
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = state
        .web
        .get(&url)
        .set("User-Agent", "DERAGO-AI")
        .set("Accept", "application/vnd.github+json")
        .call();
    match resp {
        Ok(r) => {
            let body = r.into_string().map_err(|e| e.to_string())?;
            let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            let latest = v.get("tag_name").and_then(|t| t.as_str()).unwrap_or("");
            let page = v
                .get("html_url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
            Ok(json!({
                "current": current,
                "latest": latest,
                "url": page,
                "has_update": !latest.is_empty() && version_newer(latest, current),
            }))
        }
        // No releases published yet → not an error, just nothing to update to.
        Err(ureq::Error::Status(404, _)) => Ok(json!({
            "current": current,
            "latest": "",
            "url": format!("https://github.com/{repo}"),
            "has_update": false,
            "note": "Belum ada rilis di repo ini.",
        })),
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
        Err(e) => Err(format!("{e}")),
    }
}

/// Save the 2nd-agent API key. When non-empty it unlocks the Virtual Workspace.
#[tauri::command]
fn set_agent2_key(state: State<AppState>, key: String) {
    let k = key.trim().to_string();
    let empty = k.is_empty();
    mutate_cfg(&state, |c| {
        c.agent2_key = k.clone();
        if empty { c.virtual_workspace = false; } // locking removes the workspace too
    });
}
/// Fetch the DeepSeek account balance for display next to the profile name.
#[tauri::command]
fn get_balance(state: State<AppState>) -> Result<String, String> {
    let key = { state.cfg.lock().unwrap().api_key.clone() };
    if key.trim().is_empty() {
        return Err("API key belum diisi".into());
    }
    let resp = state
        .web
        .get("https://api.deepseek.com/user/balance")
        .set("Authorization", &format!("Bearer {key}"))
        .call();
    match resp {
        Ok(r) => {
            let body = r.into_string().map_err(|e| e.to_string())?;
            let v: serde_json::Value =
                serde_json::from_str(&body).map_err(|e| e.to_string())?;
            let info = v
                .get("balance_infos")
                .and_then(|b| b.as_array())
                .and_then(|a| a.first());
            if let Some(info) = info {
                let cur = info.get("currency").and_then(|c| c.as_str()).unwrap_or("");
                let bal = info
                    .get("total_balance")
                    .and_then(|c| c.as_str())
                    .unwrap_or("0");
                let sym = match cur {
                    "CNY" => "¥",
                    "USD" => "$",
                    _ => "",
                };
                Ok(format!("{sym}{bal}"))
            } else {
                Ok(String::new())
            }
        }
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
        Err(e) => Err(format!("{e}")),
    }
}
/// "Always allow for this session" — chosen from a tool card.
#[tauri::command]
fn allow_session(state: State<AppState>) {
    state.auto_session.store(true, Ordering::SeqCst);
}
#[tauri::command]
fn set_temperature(state: State<AppState>, value: f32) {
    mutate_cfg(&state, |c| c.temperature = value.clamp(0.0, 2.0));
}
#[tauri::command]
fn set_max_tokens(state: State<AppState>, value: u32) {
    mutate_cfg(&state, |c| c.max_tokens = value.min(8192));
}

// ---------- conversations ----------

#[tauri::command]
fn list_convos(state: State<AppState>) -> Vec<db::Convo> {
    state.db.lock().unwrap().list_convos()
}
#[tauri::command]
fn open_convo(state: State<AppState>, id: i64) -> Vec<db::Msg> {
    state.db.lock().unwrap().load_messages(id)
}
#[tauri::command]
fn delete_convo(state: State<AppState>, id: i64) {
    let db = state.db.lock().unwrap();
    db.delete_convo(id);
}

// ---------- skills ----------

#[tauri::command]
fn list_skills() -> Vec<skills::Skill> {
    skills::list()
}
#[tauri::command]
fn create_skill(name: String) -> skills::Skill {
    skills::create(&name)
}
#[tauri::command]
fn save_skill(file: String, name: String, description: String, enabled: bool, body: String) {
    let sk = skills::Skill {
        file: std::path::PathBuf::from(file),
        name,
        description,
        enabled,
        body,
    };
    skills::save(&sk);
}
#[tauri::command]
fn delete_skill(file: String) {
    let sk = skills::Skill {
        file: std::path::PathBuf::from(file),
        name: String::new(),
        description: String::new(),
        enabled: false,
        body: String::new(),
    };
    skills::delete(&sk);
}

// ---------- memory ----------

#[tauri::command]
fn list_memories(state: State<AppState>) -> Vec<db::Memory> {
    state.db.lock().unwrap().list_memories()
}
#[tauri::command]
fn add_memory(state: State<AppState>, name: Option<String>, description: Option<String>, text: String) {
    state.db.lock().unwrap().add_memory(
        name.as_deref().unwrap_or(""),
        description.as_deref().unwrap_or(""),
        &text,
    );
}
#[tauri::command]
fn update_memory(state: State<AppState>, id: i64, name: String, description: String, text: String) {
    state.db.lock().unwrap().update_memory(id, &name, &description, &text);
}
#[tauri::command]
fn delete_memory(state: State<AppState>, id: i64) {
    state.db.lock().unwrap().delete_memory(id);
}
#[tauri::command]
fn set_memory_enabled(state: State<AppState>, id: i64, on: bool) {
    state.db.lock().unwrap().set_memory_enabled(id, on);
}

// ---------- agent instructions ----------

#[tauri::command]
fn get_agent() -> String {
    prompt::load_agent()
}
#[tauri::command]
fn save_agent(text: String) {
    prompt::save_agent(&text);
}

// ---------- chat ----------

#[tauri::command]
fn send(
    app: AppHandle,
    state: State<AppState>,
    convo_id: Option<i64>,
    text: String,
    attachments: Option<Vec<String>>,
    folder: Option<String>,
) -> Value {
    let text = text.trim().to_string();
    let id = {
        let db = state.db.lock().unwrap();
        match convo_id {
            Some(id) => id,
            None => {
                let title: String = text.chars().take(42).collect();
                db.create_convo(&title, folder.as_deref().unwrap_or(""))
            }
        }
    };
    // Attached files become a hidden 'context' message fed to the model.
    if let Some(atts) = attachments {
        let mut ctx = String::new();
        for p in atts.iter().take(10) {
            match std::fs::read_to_string(p) {
                Ok(c) => {
                    let body: String = c.chars().take(16000).collect();
                    ctx.push_str(&format!("[File: {p}]\n```\n{body}\n```\n\n"));
                }
                Err(e) => ctx.push_str(&format!("[File: {p}] (gagal dibaca: {e})\n\n")),
            }
        }
        if !ctx.trim().is_empty() {
            state
                .db
                .lock()
                .unwrap()
                .add_message(id, "context", &format!("Konteks file dari pengguna:\n\n{ctx}"));
        }
    }
    let user_msg_id = state.db.lock().unwrap().add_message_id(id, "user", &text);
    state.cancel.store(false, Ordering::SeqCst);

    let app2 = app.clone();
    std::thread::spawn(move || agent::run(app2, id));
    json!({ "convo_id": id, "user_msg_id": user_msg_id })
}

/// The conversation's project folder ("" if none was chosen yet).
#[tauri::command]
fn get_folder(state: State<AppState>, convo_id: i64) -> String {
    state.db.lock().unwrap().folder_of(convo_id)
}

/// Set (or change) the project folder a conversation runs in.
#[tauri::command]
fn set_convo_folder(state: State<AppState>, convo_id: i64, folder: String) {
    state.db.lock().unwrap().set_convo_folder(convo_id, folder.trim());
}

#[tauri::command]
fn rename_convo(state: State<AppState>, convo_id: i64, title: String) {
    let t = title.trim();
    if !t.is_empty() {
        state.db.lock().unwrap().rename_convo(convo_id, t);
    }
}

#[tauri::command]
fn set_pinned(state: State<AppState>, convo_id: i64, pinned: bool) {
    state.db.lock().unwrap().set_pinned(convo_id, pinned);
}

/// Open this conversation's folder (chosen project folder, else its workspace).
/// Open a web URL in the user's default browser.
#[tauri::command]
fn open_url(url: String) {
    let u = url.trim();
    if u.starts_with("http://") || u.starts_with("https://") {
        let _ = std::process::Command::new("explorer").arg(u).spawn();
    }
}
/// Open any folder path in the OS file explorer.
#[tauri::command]
fn open_path(path: String) {
    let p = path.trim();
    if p.is_empty() {
        return;
    }
    let dir = std::path::PathBuf::from(p);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}
#[tauri::command]
fn open_workspace(state: State<AppState>, convo_id: i64) {
    let chosen = state.db.lock().unwrap().folder_of(convo_id);
    let dir = if chosen.trim().is_empty() {
        config::data_dir().join("workspaces").join(convo_id.to_string())
    } else {
        std::path::PathBuf::from(chosen)
    };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

#[tauri::command]
fn rerun(app: AppHandle, state: State<AppState>, convo_id: i64) {
    state.db.lock().unwrap().delete_trailing_nonuser(convo_id);
    state.cancel.store(false, Ordering::SeqCst);
    let app2 = app.clone();
    std::thread::spawn(move || agent::run(app2, convo_id));
}

#[tauri::command]
fn delete_message(state: State<AppState>, id: i64) {
    state.db.lock().unwrap().delete_from(id);
}

#[tauri::command]
fn edit_message(app: AppHandle, state: State<AppState>, id: i64, text: String) {
    let cid = {
        let db = state.db.lock().unwrap();
        match db.convo_of(id) {
            Some(c) => {
                db.update_message(id, text.trim());
                db.delete_after(id);
                c
            }
            None => return,
        }
    };
    state.cancel.store(false, Ordering::SeqCst);
    let app2 = app.clone();
    std::thread::spawn(move || agent::run(app2, cid));
}

#[tauri::command]
fn export_chat(state: State<AppState>, convo_id: i64) -> Result<String, String> {
    let (title, msgs) = {
        let db = state.db.lock().unwrap();
        let title = db
            .list_convos()
            .into_iter()
            .find(|c| c.id == convo_id)
            .map(|c| c.title)
            .unwrap_or_else(|| format!("chat-{convo_id}"));
        (title, db.load_messages(convo_id))
    };
    let mut md = format!("# {title}\n\n");
    for m in &msgs {
        if m.role == "context" {
            continue;
        }
        let who = if m.role == "user" { "Anda" } else { "DERAGO AI" };
        md.push_str(&format!("**{who}:**\n\n{}\n\n---\n\n", m.content));
    }
    let dir = config::data_dir().join("exports");
    let _ = std::fs::create_dir_all(&dir);
    let safe: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let path = dir.join(format!("{convo_id}-{safe}.md"));
    std::fs::write(&path, md).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
fn stop(state: State<AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
    // Deny any tool requests still waiting.
    let mut map = state.pending.map.lock().unwrap();
    for (_, tx) in map.drain() {
        let _ = tx.send(false);
    }
}

#[tauri::command]
fn approve_tool(state: State<AppState>, id: String) {
    if let Some(tx) = state.pending.map.lock().unwrap().remove(&id) {
        let _ = tx.send(true);
    }
}
#[tauri::command]
fn deny_tool(state: State<AppState>, id: String) {
    if let Some(tx) = state.pending.map.lock().unwrap().remove(&id) {
        let _ = tx.send(false);
    }
}

fn main() {
    skills::ensure_examples();
    let _ = prompt::load_agent();

    let web = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30)) // no reply for 30s => error, never an infinite hang
        .timeout_write(Duration::from_secs(20))
        .build();

    let app_state = AppState {
        db: Mutex::new(db::Db::open().expect("open history database")),
        cfg: Mutex::new(Config::load()),
        cancel: Arc::new(AtomicBool::new(false)),
        pending: Arc::new(Pending::new()),
        web,
        auto_session: Arc::new(AtomicBool::new(false)),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            get_config, set_key, set_profile, set_provider, set_model, set_theme, set_language, set_voice, set_tools,
            set_auto_tools, set_virtual_workspace, set_agent2_key, get_balance, allow_session, set_temperature, set_max_tokens,
            get_agent2_md, save_agent2_md, vw_list, vw_create, vw_get, vw_save, vw_delete,
            vw_tasks_list, vw_task_add, vw_task_toggle, vw_task_delete,
            get_update_info, set_github_repo, check_update, open_url,
            list_convos, open_convo, delete_convo,
            list_skills, create_skill, save_skill, delete_skill,
            list_memories, add_memory, update_memory, delete_memory, set_memory_enabled,
            get_agent, save_agent,
            send, stop, approve_tool, deny_tool,
            rerun, delete_message, edit_message, export_chat, open_workspace, open_path,
            get_folder, set_convo_folder, rename_convo, set_pinned
        ])
        .run(tauri::generate_context!())
        .expect("error while running DERAGO AI");
}
