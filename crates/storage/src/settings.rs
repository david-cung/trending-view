use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use ynh_domain::time::now_ts;
use ynh_domain::AppSettings;

use crate::Result;

pub const APP_SETTINGS_KEY: &str = "app_settings";

pub fn get_json<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM application_settings WHERE key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match raw {
        Some(s) => Some(serde_json::from_str(&s)?),
        None => None,
    })
}

pub fn set_json<T: Serialize>(conn: &Connection, key: &str, value: &T) -> Result<()> {
    conn.execute(
        "INSERT INTO application_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![key, serde_json::to_string(value)?, now_ts()],
    )?;
    Ok(())
}

pub fn load_app_settings(conn: &Connection) -> Result<AppSettings> {
    // Unknown/corrupt settings fall back to defaults rather than blocking startup.
    match get_json::<AppSettings>(conn, APP_SETTINGS_KEY) {
        Ok(Some(s)) => Ok(s.sanitized()),
        Ok(None) => Ok(AppSettings::default()),
        Err(e) => {
            tracing::warn!(error = %e, "invalid stored settings; using defaults");
            Ok(AppSettings::default())
        }
    }
}

pub fn save_app_settings(conn: &Connection, settings: &AppSettings) -> Result<()> {
    set_json(conn, APP_SETTINGS_KEY, settings)
}
