use serde::Serialize;
use tauri::State;
use ynh_domain::{NicheBundle, NicheDefinition};
use ynh_storage::niches::{self, NicheRow};

use super::{check_token, open_dialog, save_dialog};
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

const MAX_IMPORT_BYTES: u64 = 5 * 1024 * 1024;

#[tauri::command(rename_all = "snake_case")]
pub async fn list_niches(state: State<'_, AppState>) -> CmdResult<Vec<NicheRow>> {
    Ok(state.engine.db().read(niches::list).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_niche(state: State<'_, AppState>, slug: String) -> CmdResult<NicheDefinition> {
    check_token("niche", &Some(slug.clone()))?;
    state
        .engine
        .db()
        .read(move |c| niches::get_definition(c, &slug))
        .await?
        .ok_or_else(|| CmdError {
            kind: "not_found",
            message: "niche not found".into(),
        })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_niche(state: State<'_, AppState>, niche: NicheDefinition) -> CmdResult<i64> {
    niche
        .validate()
        .map_err(|e| CmdError::invalid(e.to_string()))?;
    Ok(state
        .engine
        .db()
        .write(niche.keywords.len() + 1, move |c| {
            niches::save_definition(c, &niche)
        })
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_niche(state: State<'_, AppState>, slug: String) -> CmdResult<()> {
    check_token("niche", &Some(slug.clone()))?;
    Ok(state
        .engine
        .db()
        .write(1, move |c| niches::delete_custom(c, &slug))
        .await?)
}

/// Exports all niche definitions as a versioned JSON bundle. Returns the
/// written path, or `None` if the dialog was cancelled.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_niches(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Option<String>> {
    let Some(path) = save_dialog(&app, "Export niches", "niches.json", ("JSON", &["json"])).await?
    else {
        return Ok(None);
    };
    let defs = state.engine.db().read(niches::all_definitions).await?;
    let json = serde_json::to_vec_pretty(&NicheBundle::new(defs))
        .map_err(|e| CmdError::internal(e.to_string()))?;
    let out = path.clone();
    tokio::task::spawn_blocking(move || std::fs::write(&out, json))
        .await
        .map_err(|e| CmdError::internal(e.to_string()))?
        .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(Some(path.display().to_string()))
}

#[derive(Serialize)]
pub struct ImportReport {
    pub imported: usize,
    pub path: String,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn import_niches(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Option<ImportReport>> {
    let Some(path) = open_dialog(&app, "Import niches", ("JSON", &["json"])).await? else {
        return Ok(None);
    };
    let read_path = path.clone();
    let bytes = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
        let len = std::fs::metadata(&read_path)?.len();
        if len > MAX_IMPORT_BYTES {
            return Err(std::io::Error::other("file is larger than 5 MiB"));
        }
        std::fs::read(&read_path)
    })
    .await
    .map_err(|e| CmdError::internal(e.to_string()))?
    .map_err(|e| CmdError::invalid(e.to_string()))?;
    let bundle: NicheBundle = serde_json::from_slice(&bytes)
        .map_err(|e| CmdError::invalid(format!("not a niche bundle: {e}")))?;
    if bundle.format != NicheBundle::FORMAT {
        return Err(CmdError::invalid("unrecognized file format"));
    }
    if bundle.version > NicheBundle::VERSION {
        return Err(CmdError::invalid(
            "this file was created by a newer version",
        ));
    }
    for n in &bundle.niches {
        n.validate().map_err(|e| CmdError::invalid(e.to_string()))?;
    }
    let weight = bundle.niches.len().max(1);
    let imported = state
        .engine
        .db()
        .write(weight, move |c| niches::import(c, &bundle.niches))
        .await?;
    Ok(Some(ImportReport {
        imported,
        path: path.display().to_string(),
    }))
}
