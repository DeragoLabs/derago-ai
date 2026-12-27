//! Shared application state managed by Tauri.

use crate::config::Config;
use crate::db::Db;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// Tracks tool-approval channels keyed by request id.
pub struct Pending {
    pub map: Mutex<HashMap<String, Sender<bool>>>,
}
impl Pending {
    pub fn new() -> Self {
        Pending { map: Mutex::new(HashMap::new()) }
    }
}

pub struct AppState {
    pub db: Mutex<Db>,
    pub cfg: Mutex<Config>,
    pub cancel: Arc<AtomicBool>,
    pub pending: Arc<Pending>,
    pub web: ureq::Agent,
    /// Set true when the user picks "always allow" for this session.
    pub auto_session: Arc<AtomicBool>,
}
