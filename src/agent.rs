//! The agent turn: streams a reply, and when the model calls a tool, asks the
//! user to approve it before running, then continues until a final answer.

use crate::state::AppState;
use crate::{llm, prompt, skills, tools};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const MAX_STEPS: usize = 12;

pub fn run(app: AppHandle, convo_id: i64) {
    let st = app.state::<AppState>();

    let (key, model, tools_on, auto_tools, temperature, max_tokens, profile) = {
        let c = st.cfg.lock().unwrap();
        (c.api_key.clone(), c.model.clone(), c.tools_enabled, c.auto_tools, c.temperature, c.max_tokens, c.profile.clone())
    };
    if key.trim().is_empty() {
        let _ = app.emit("stream:error", "API key DeepSeek belum diisi (Pengaturan).");
        return;
    }

    let cancel = st.cancel.clone();
    let pending = st.pending.clone();
    let web = st.web.clone();

    // Assemble system message + history.
    let agent_md = prompt::load_agent();
    let sk = skills::list();
    let mems = st.db.lock().unwrap().list_memories();
    let mut system = prompt::build_system(&agent_md, &profile, &sk, &mems);
    // The conversation runs in its chosen project folder; if none was picked,
    // fall back to a private per-conversation workspace.
    let chosen = st.db.lock().unwrap().folder_of(convo_id);
    let workdir = if chosen.trim().is_empty() {
        crate::config::data_dir()
            .join("workspaces")
            .join(convo_id.to_string())
    } else {
        std::path::PathBuf::from(chosen)
    };
    let _ = std::fs::create_dir_all(&workdir);

    if tools_on {
        system.push_str(
            "\n\nKamu punya tool: run_command (terminal cmd/powershell), read_file, write_file, \
             append_file, list_dir, read_web, web_search. Gunakan hanya bila perlu. Membaca \
             berjalan otomatis; perintah & menulis file minta persetujuan pengguna.",
        );
        system.push_str(&format!(
            "\n\nWorkspace khusus obrolan ini (untuk file & perintah): {}\n\
             Path relatif mengacu ke sana. Tiap obrolan punya folder terpisah.",
            workdir.display()
        ));
    }

    let history = st.db.lock().unwrap().load_messages(convo_id);
    let mut messages: Vec<Value> = Vec::new();
    if !system.trim().is_empty() {
        messages.push(json!({"role":"system","content":system}));
    }
    for m in &history {
        // 'context' (attached files) is fed to the model as a user message.
        let role = if m.role == "context" { "user" } else { m.role.as_str() };
        messages.push(json!({"role": role, "content": m.content}));
    }
    let mut msgs = Value::Array(messages);

    let tool_specs = if tools_on { Some(tools::specs()) } else { None };
    let mut full = String::new();
    let mut total = 0u32;

    for _ in 0..MAX_STEPS {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let app_tok = app.clone();
        let app_rsn = app.clone();
        let turn = llm::complete(
            &web,
            &key,
            &model,
            &msgs,
            tool_specs.as_ref(),
            temperature,
            max_tokens,
            &cancel,
            move |t| {
                let _ = app_tok.emit("stream:token", t.to_string());
            },
            move |r| {
                let _ = app_rsn.emit("stream:reasoning", r.to_string());
            },
        );
        let turn = match turn {
            Ok(t) => t,
            Err(e) => {
                let _ = app.emit("stream:error", e);
                break;
            }
        };
        total += turn.total_tokens;
        if !turn.content.is_empty() {
            if !full.is_empty() {
                full.push_str("\n\n");
            }
            full.push_str(&turn.content);
        }

        // Stop pressed while streaming: don't run any tool calls it produced.
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if turn.tool_calls.is_empty() {
            break;
        }

        // Record the assistant's tool-call message.
        let tcs_json: Vec<Value> = turn
            .tool_calls
            .iter()
            .map(|tc| {
                json!({"id": tc.id, "type":"function",
                       "function": {"name": tc.name, "arguments": tc.arguments}})
            })
            .collect();
        msgs.as_array_mut().unwrap().push(json!({
            "role":"assistant", "content": turn.content, "tool_calls": tcs_json
        }));

        // Execute each tool call, gated by user approval.
        for (idx, tc) in turn.tool_calls.iter().enumerate() {
            let args: Value = serde_json::from_str(&tc.arguments).unwrap_or(json!({}));
            let act = tools::describe(&tc.name, &args);
            let req_id = format!("{}#{}", tc.id, idx);

            // Read-only tools run freely; commands/writes ask unless auto mode
            // (config) or the user picked "always allow" this session.
            let auto = auto_tools || st.auto_session.load(Ordering::SeqCst);
            let needs = tools::is_sensitive(&tc.name) && !auto;

            let _ = app.emit(
                "tool:request",
                json!({"id": req_id, "kind": act.kind, "summary": act.summary,
                       "detail": act.detail, "needs": needs}),
            );

            let approved = if needs {
                let (tx, rx) = channel::<bool>();
                pending.map.lock().unwrap().insert(req_id.clone(), tx);
                let a = rx.recv_timeout(Duration::from_secs(600)).unwrap_or(false);
                pending.map.lock().unwrap().remove(&req_id);
                a
            } else {
                true
            };

            let result = if approved && !cancel.load(Ordering::SeqCst) {
                let _ = app.emit("tool:running", json!({"summary": act.summary}));
                tools::execute(&tc.name, &args, &web, &cancel, &workdir)
            } else {
                "Pengguna menolak atau membatalkan tindakan ini.".to_string()
            };

            let preview: String = result.chars().take(500).collect();
            let _ = app.emit(
                "tool:result",
                json!({"name": tc.name, "summary": act.summary, "approved": approved, "preview": preview}),
            );

            msgs.as_array_mut().unwrap().push(json!({
                "role":"tool", "tool_call_id": tc.id, "content": result
            }));
        }
    }

    // Persist the final answer and harvest any [[remember: ...]] facts.
    let (mut clean, facts) = prompt::extract_remembers(&full);
    // Never end a turn with a blank reply — always show the user something.
    if clean.trim().is_empty() {
        clean = if cancel.load(Ordering::SeqCst) {
            "_(Dihentikan.)_".to_string()
        } else {
            "_(Selesai tanpa teks jawaban — coba ulangi atau perjelas permintaan.)_".to_string()
        };
    }
    {
        let db = st.db.lock().unwrap();
        for f in &facts {
            db.add_memory("Otomatis", "Diingat oleh AI", f);
        }
        db.add_message(convo_id, "assistant", &clean);
    }
    let _ = app.emit(
        "stream:done",
        json!({"total_tokens": total, "learned": facts.len(), "content": clean}),
    );
}
