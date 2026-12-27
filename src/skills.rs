//! File-based skills: each is a Markdown file with simple frontmatter in
//! %APPDATA%\DERAGO-AI\skills\*.md. Enabled skills are injected as instructions.

use crate::config::data_dir;
use std::path::{Path, PathBuf};

#[derive(Clone, serde::Serialize)]
pub struct Skill {
    pub file: PathBuf,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub body: String,
}

pub fn skills_dir() -> PathBuf {
    let dir = data_dir().join("skills");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn parse(file: &Path, raw: &str) -> Skill {
    let fallback_name = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();
    let mut name = fallback_name.clone();
    let mut description = String::new();
    let mut enabled = true;
    let mut body = raw.to_string();

    if let Some(rest) = raw.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let front = &rest[..end];
            body = rest[end + 4..].trim_start_matches('\n').to_string();
            for line in front.lines() {
                let line = line.trim();
                if let Some((k, v)) = line.split_once(':') {
                    let v = v.trim();
                    match k.trim().to_lowercase().as_str() {
                        "name" => name = v.to_string(),
                        "description" => description = v.to_string(),
                        "enabled" => enabled = v.eq_ignore_ascii_case("true"),
                        _ => {}
                    }
                }
            }
        }
    }
    Skill { file: file.to_path_buf(), name, description, enabled, body }
}

pub fn list() -> Vec<Skill> {
    let dir = skills_dir();
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("md") {
                if let Ok(raw) = std::fs::read_to_string(&p) {
                    out.push(parse(&p, &raw));
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn save(skill: &Skill) {
    let content = format!(
        "---\nname: {}\ndescription: {}\nenabled: {}\n---\n{}\n",
        skill.name,
        skill.description,
        skill.enabled,
        skill.body.trim_end()
    );
    let _ = std::fs::write(&skill.file, content);
}

fn slugify(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "skill".into() } else { s }
}

pub fn create(name: &str) -> Skill {
    let dir = skills_dir();
    let mut file = dir.join(format!("{}.md", slugify(name)));
    let mut n = 2;
    while file.exists() {
        file = dir.join(format!("{}-{}.md", slugify(name), n));
        n += 1;
    }
    let skill = Skill {
        file,
        name: name.to_string(),
        description: String::new(),
        enabled: true,
        body: "Tulis instruksi skill di sini.".to_string(),
    };
    save(&skill);
    skill
}

pub fn delete(skill: &Skill) {
    let _ = std::fs::remove_file(&skill.file);
}

/// On first run, drop a couple of example skills so the folder isn't empty.
pub fn ensure_examples() {
    let dir = skills_dir();
    let empty = std::fs::read_dir(&dir)
        .map(|mut it| it.next().is_none())
        .unwrap_or(true);
    if !empty {
        return;
    }
    let examples = [
        (
            "ringkas",
            "Penulis Ringkas",
            "Jawab padat, langsung ke inti, tanpa basa-basi.",
            "Saat skill ini aktif: jawab sesingkat mungkin tanpa kehilangan inti. Gunakan poin-poin bila membantu. Hindari pengulangan dan kalimat pembuka yang tidak perlu.",
        ),
        (
            "koding-rust",
            "Pendamping Rust",
            "Bantu menulis Rust yang idiomatik dan jelas.",
            "Saat skill ini aktif: tulis Rust yang idiomatik, aman, dan mudah dibaca. Jelaskan keputusan desain singkat. Sertakan contoh yang bisa dikompilasi bila relevan.",
        ),
    ];
    for (slug, name, desc, body) in examples {
        let file = dir.join(format!("{slug}.md"));
        let s = Skill {
            file,
            name: name.to_string(),
            description: desc.to_string(),
            enabled: false,
            body: body.to_string(),
        };
        save(&s);
    }
}
