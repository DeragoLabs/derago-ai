//! Agent tools (opt-in, each confirmed by the user before it runs):
//! run_command, read_file, write_file, read_web.

use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Relative paths resolve inside the conversation's own workspace folder;
/// absolute paths are used as-is.
fn resolve(workdir: &Path, p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { workdir.join(pb) }
}

pub fn specs() -> Value {
    json!([
        {"type":"function","function":{
            "name":"run_command",
            "description":"Jalankan satu perintah shell di Windows. Hasil stdout/stderr dikembalikan. Batas 120 detik. Butuh persetujuan pengguna.",
            "parameters":{"type":"object","properties":{
                "command":{"type":"string","description":"perintah lengkap"},
                "cwd":{"type":"string","description":"folder kerja opsional"},
                "shell":{"type":"string","enum":["cmd","powershell"],"description":"default cmd"}
            },"required":["command"]}
        }},
        {"type":"function","function":{
            "name":"list_dir",
            "description":"Daftar isi sebuah folder (nama file/subfolder).",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"}
            },"required":["path"]}
        }},
        {"type":"function","function":{
            "name":"append_file",
            "description":"Tambahkan teks ke akhir file (dibuat bila belum ada). Butuh persetujuan pengguna.",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"},
                "content":{"type":"string"}
            },"required":["path","content"]}
        }},
        {"type":"function","function":{
            "name":"web_search",
            "description":"Cari di web (DuckDuckGo) dan kembalikan cuplikan hasil teratas.",
            "parameters":{"type":"object","properties":{
                "query":{"type":"string"}
            },"required":["query"]}
        }},
        {"type":"function","function":{
            "name":"read_file",
            "description":"Baca isi file teks di komputer.",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"}
            },"required":["path"]}
        }},
        {"type":"function","function":{
            "name":"write_file",
            "description":"Tulis atau timpa file teks. Butuh persetujuan pengguna.",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"},
                "content":{"type":"string"}
            },"required":["path","content"]}
        }},
        {"type":"function","function":{
            "name":"read_web",
            "description":"Ambil teks dari sebuah URL untuk riset. Hanya membaca, tidak mengisi form.",
            "parameters":{"type":"object","properties":{
                "url":{"type":"string"}
            },"required":["url"]}
        }}
    ])
}

/// Commands that change the machine and must be confirmed (unless auto mode).
/// Read-only tools (read_file, read_web) run without a prompt.
pub fn is_sensitive(name: &str) -> bool {
    matches!(name, "run_command" | "write_file" | "append_file")
}

pub struct Action {
    pub kind: String,
    pub summary: String,
    pub detail: String,
}

pub fn describe(name: &str, args: &Value) -> Action {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match name {
        "run_command" => Action {
            kind: "Terminal".into(),
            summary: format!("Jalankan perintah: {}", s("command")),
            detail: format!("cwd: {}", if s("cwd").is_empty() { "(default)".into() } else { s("cwd") }),
        },
        "read_file" => Action {
            kind: "Baca file".into(),
            summary: format!("Baca file: {}", s("path")),
            detail: String::new(),
        },
        "write_file" => Action {
            kind: "Tulis file".into(),
            summary: format!("Tulis file: {}", s("path")),
            detail: format!("{} karakter", s("content").len()),
        },
        "read_web" => Action {
            kind: "Baca web".into(),
            summary: format!("Buka & baca: {}", s("url")),
            detail: String::new(),
        },
        "list_dir" => Action {
            kind: "Daftar folder".into(),
            summary: format!("Lihat isi folder: {}", s("path")),
            detail: String::new(),
        },
        "append_file" => Action {
            kind: "Tambah ke file".into(),
            summary: format!("Tambah ke file: {}", s("path")),
            detail: format!("{} karakter", s("content").len()),
        },
        "web_search" => Action {
            kind: "Cari web".into(),
            summary: format!("Cari: {}", s("query")),
            detail: String::new(),
        },
        other => Action {
            kind: "Tool".into(),
            summary: other.to_string(),
            detail: String::new(),
        },
    }
}

fn truncate(s: String, max: usize) -> String {
    if s.chars().count() > max {
        let t: String = s.chars().take(max).collect();
        format!("{t}\n…(dipotong)")
    } else {
        s
    }
}

pub fn execute(name: &str, args: &Value, web: &ureq::Agent, cancel: &AtomicBool, workdir: &Path) -> String {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match name {
        "run_command" => {
            let cmd = s("command");
            if cmd.trim().is_empty() {
                return "error: perintah kosong".into();
            }
            let mut c = if s("shell") == "powershell" {
                let mut p = std::process::Command::new("powershell");
                p.args(["-NoProfile", "-NonInteractive", "-Command", &cmd]);
                p
            } else {
                let mut p = std::process::Command::new("cmd");
                p.arg("/C").arg(&cmd);
                p
            };
            c.stdin(Stdio::null())   // never wait for keyboard input (prevents hangs)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let cwd = s("cwd");
            let dir = if cwd.trim().is_empty() { workdir.to_path_buf() } else { resolve(workdir, &cwd) };
            let _ = std::fs::create_dir_all(&dir);
            c.current_dir(&dir);
            let mut child = match c.spawn() {
                Ok(ch) => ch,
                Err(e) => return format!("error menjalankan: {e}"),
            };
            // Drain stdout/stderr on their own threads so a big output can't deadlock.
            let mut so = child.stdout.take().unwrap();
            let mut se = child.stderr.take().unwrap();
            let ho = std::thread::spawn(move || { let mut s = String::new(); let _ = so.read_to_string(&mut s); s });
            let he = std::thread::spawn(move || { let mut s = String::new(); let _ = se.read_to_string(&mut s); s });

            let timeout = Duration::from_secs(120);
            let start = Instant::now();
            let mut note = String::new();
            let code = loop {
                match child.try_wait() {
                    Ok(Some(st)) => break st.code().unwrap_or(-1),
                    Ok(None) => {}
                    Err(e) => { note = format!("(gagal menunggu: {e})"); break -1; }
                }
                if cancel.load(Ordering::SeqCst) {
                    let _ = child.kill(); let _ = child.wait();
                    note = "(DIHENTIKAN oleh pengguna)".into();
                    break -1;
                }
                if start.elapsed() >= timeout {
                    let _ = child.kill(); let _ = child.wait();
                    note = "(DIHENTIKAN: melebihi batas 120 detik)".into();
                    break -1;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            let stdout = ho.join().unwrap_or_default();
            let stderr = he.join().unwrap_or_default();
            truncate(format!("exit={code} {note}\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"), 8000)
        }
        "read_file" => match std::fs::read_to_string(resolve(workdir, &s("path"))) {
            Ok(c) => truncate(c, 16000),
            Err(e) => format!("error baca file: {e}"),
        },
        "write_file" => {
            let path = resolve(workdir, &s("path"));
            let content = s("content");
            if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
            match std::fs::write(&path, content.as_bytes()) {
                Ok(_) => format!("ok: {} byte ditulis ke {}", content.len(), path.display()),
                Err(e) => format!("error tulis file: {e}"),
            }
        }
        "read_web" => {
            let url = s("url");
            let web2 = web.clone();
            with_cancel(cancel, 35, move || match web2.get(&url).call() {
                Ok(resp) => match resp.into_string() {
                    Ok(html) => truncate(strip_html(&html), 8000),
                    Err(e) => format!("error baca isi: {e}"),
                },
                Err(e) => format!("error buka url: {e}"),
            })
        }
        "list_dir" => {
            let path = resolve(workdir, &s("path"));
            match std::fs::read_dir(&path) {
                Ok(rd) => {
                    let mut items: Vec<String> = rd
                        .flatten()
                        .map(|e| {
                            let name = e.file_name().to_string_lossy().to_string();
                            let dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                            if dir { format!("{name}/") } else { name }
                        })
                        .collect();
                    items.sort();
                    if items.is_empty() {
                        "(folder kosong)".into()
                    } else {
                        truncate(items.join("\n"), 8000)
                    }
                }
                Err(e) => format!("error baca folder: {e}"),
            }
        }
        "append_file" => {
            use std::io::Write;
            let path = resolve(workdir, &s("path"));
            let content = s("content");
            if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
            match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                Ok(mut f) => match f.write_all(content.as_bytes()) {
                    Ok(_) => format!("ok: {} byte ditambahkan ke {}", content.len(), path.display()),
                    Err(e) => format!("error tulis: {e}"),
                },
                Err(e) => format!("error buka file: {e}"),
            }
        }
        "web_search" => {
            let q = s("query");
            let url = format!("https://lite.duckduckgo.com/lite/?q={}", urlencode(&q));
            let web2 = web.clone();
            with_cancel(cancel, 35, move || match web2.get(&url).set("User-Agent", "Mozilla/5.0").call() {
                Ok(resp) => match resp.into_string() {
                    Ok(html) => truncate(strip_html(&html), 6000),
                    Err(e) => format!("error baca hasil: {e}"),
                },
                Err(e) => format!("error cari: {e}"),
            })
        }
        other => format!("error: tool tidak dikenal '{other}'"),
    }
}

/// Run a blocking job (e.g. an HTTP fetch) on a worker thread while staying
/// responsive to Stop. Returns the job's result, or a short note if the user
/// cancels or it exceeds `max_secs` — so the agent never freezes on a slow site.
fn with_cancel(cancel: &AtomicBool, max_secs: u64, job: impl FnOnce() -> String + Send + 'static) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    let start = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) => return v,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if cancel.load(Ordering::SeqCst) {
                    return "(DIHENTIKAN oleh pengguna saat membuka web)".into();
                }
                if start.elapsed() >= Duration::from_secs(max_secs) {
                    return format!("(timeout: situs tidak merespons dalam {max_secs} detik)");
                }
            }
            Err(_) => return "(error internal saat membuka web)".into(),
        }
    }
}

/// Minimal percent-encoding for a query string value.
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Very small HTML-to-text: drop script/style and tags, collapse whitespace.
fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let bytes = html.as_bytes();
    let lower = html.to_lowercase();
    let mut i = 0;
    let mut skip_to: Option<&str> = None;
    while i < bytes.len() {
        if let Some(close) = skip_to {
            if lower[i..].starts_with(close) {
                i += close.len();
                skip_to = None;
            } else {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'<' {
            if lower[i..].starts_with("<script") {
                skip_to = Some("</script>");
                i += 1;
                continue;
            }
            if lower[i..].starts_with("<style") {
                skip_to = Some("</style>");
                i += 1;
                continue;
            }
            // skip tag
            if let Some(end) = html[i..].find('>') {
                i += end + 1;
                out.push(' ');
                continue;
            } else {
                break;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    // collapse whitespace
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
