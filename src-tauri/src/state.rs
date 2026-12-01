use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use ynh_engine::Engine;

use crate::sysmon::Monitor;

pub struct AppState {
    pub engine: Arc<Engine>,
    pub db_path: PathBuf,
    pub config_path: PathBuf,
    pub default_db_path: PathBuf,
    pub exports: Mutex<Exports>,
    pub monitor: Mutex<Monitor>,
    pub started_at: std::time::Instant,
}

/// Export slots. `reserved` counts exports between the capacity check and
/// their start (the save dialog is open), so the limit holds across awaits.
#[derive(Default)]
pub struct Exports {
    pub reserved: usize,
    pub running: HashMap<i64, Arc<AtomicBool>>,
}

/// Bootstrap configuration that must be known before the database is opened.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BootConfig {
    pub database_path: Option<PathBuf>,
}

impl BootConfig {
    pub fn load(path: &Path) -> BootConfig {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
