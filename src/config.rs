//! App config + data directory. Stored in %APPDATA%\DERAGO-AI\config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ID model API DeepSeek V4 (deepseek-chat & deepseek-reasoner dipensiunkan 2026-07-24).
// deepseek-flash   = DeepSeek-V4.1-Flash-1214
// deepseek-v4-pro  = DeepSeek-V4-Pro-0813
pub const MODELS: &[&str] = &["deepseek-flash", "deepseek-v4-pro"];
pub const API_URL: &str = "https://api.deepseek.com/chat/completions";

#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub profile: String, // nama profil pengguna (diisi saat onboarding)
    #[serde(default = "default_provider")]
    pub provider: String, // penyedia AI aktif: "deepseek" (yang lain: coming soon)
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_theme")]
    pub theme: String, // "system" | "dark" | "light"
    #[serde(default = "default_lang")]
    pub language: String, // "id" | "en"
    #[serde(default)]
    pub voice: bool,
    #[serde(default = "default_true")]
    pub tools_enabled: bool,
    #[serde(default)]
    pub auto_tools: bool, // true = jalankan semua tool tanpa konfirmasi
    #[serde(default)]
    pub virtual_workspace: bool, // tool Virtual Workspace (coming soon)
    #[serde(default)]
    pub agent2_key: String, // API Key agent ke-2 (membuka Virtual Workspace)
    #[serde(default)]
    pub gh_repo: String, // repo sumber "owner/nama" untuk cek update
    #[serde(default = "default_temp")]
    pub temperature: f32,
    #[serde(default = "default_maxtok")]
    pub max_tokens: u32,
}

fn default_temp() -> f32 { 1.0 }
fn default_maxtok() -> u32 { 4096 }

fn default_model() -> String { "deepseek-flash".into() }
fn default_provider() -> String { "deepseek".into() }
fn default_theme() -> String { "dark".into() }
fn default_lang() -> String { "id".into() }
fn default_true() -> bool { true }

impl Default for Config {
    fn default() -> Self {
        Config {
            api_key: String::new(),
            profile: String::new(),
            provider: default_provider(),
            model: default_model(),
            theme: default_theme(),
            language: default_lang(),
            voice: false,
            tools_enabled: true,
            auto_tools: false,
            virtual_workspace: false,
            agent2_key: String::new(),
            gh_repo: String::new(),
            temperature: default_temp(),
            max_tokens: default_maxtok(),
        }
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("DERAGO-AI");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let mut c = match std::fs::read_to_string(config_path()) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Config::default(),
        };
        // Migrate retired model ids (deepseek-chat / deepseek-reasoner) to a current one.
        if !MODELS.contains(&c.model.as_str()) {
            c.model = default_model();
        }
        c
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_path(), s);
        }
    }
}
