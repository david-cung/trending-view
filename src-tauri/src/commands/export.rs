use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use ynh_export::{ExportFormat, ExportOptions, ExportScope};
use ynh_storage::maintenance::{self, ExportHistoryRow};

use super::data::{validate_channel_query, validate_video_query};
use super::save_dialog;
use crate::error::{CmdError, CmdResult};
use crate::events::{ExportProgress, EXPORT_PROGRESS};
use crate::state::{lock, AppState};

const MAX_CONCURRENT_EXPORTS: usize = 2;

#[derive(Serialize)]
pub struct ExportStarted {
    pub export_id: i64,
    pub path: String,
}

/// Asks the user for a destination and starts a streaming export in the
/// background. Progress is reported through `export-progress` events.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_export(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    scope: ExportScope,
    format: ExportFormat,
    options: Option<ExportOptions>,
) -> CmdResult<Option<ExportStarted>> {
    match &scope {
        ExportScope::Channels(q) => validate_channel_query(q)?,
        ExportScope::Videos(q) => validate_video_query(q)?,
    }
    if lock(&state.exports).len() >= MAX_CONCURRENT_EXPORTS {
        return Err(CmdError {
            kind: "conflict",
            message: "wait for running exports to finish".into(),
        });
    }
    let entity = match &scope {
        ExportScope::Channels(_) => "channels",
        ExportScope::Videos(_) => "videos",
    };
    let ext = format.extension();
    let file_name = format!("{entity}-{}.{ext}", chrono_stamp());
    let Some(path) = save_dialog(&app, "Export", &file_name, (ext, &[ext])).await? else {
        return Ok(None);
    };
    ynh_export::validate_output_path(&path, format)?;
    let opts = options.unwrap_or(ExportOptions {
        include_descriptions: state.engine.settings().export_include_descriptions,
    });

    let path_str = path.display().to_string();
    let (fmt, desc, p) = (ext.to_string(), scope.describe(), path_str.clone());
    let export_id = state
        .engine
        .db()
        .write(1, move |c| maintenance::export_started(c, &fmt, &desc, &p))
        .await?;
    let cancel = Arc::new(AtomicBool::new(false));
    lock(&state.exports).insert(export_id, cancel.clone());

    let conn = state.engine.db().open_dedicated_reader()?;
    let handle = app.clone();
    let out_path = path_str.clone();
    tauri::async_runtime::spawn(async move {
        let emit_path = out_path.clone();
        let progress_handle = handle.clone();
        let result = tokio::task::spawn_blocking(move || {
            let mut last = Instant::now();
            ynh_export::export(&conn, &scope, format, &path, &opts, &cancel, |rows| {
                if last.elapsed() >= Duration::from_millis(500) {
                    last = Instant::now();
                    let _ = progress_handle.emit(
                        EXPORT_PROGRESS,
                        ExportProgress {
                            export_id,
                            rows,
                            status: "running",
                            path: emit_path.clone(),
                            error: None,
                        },
                    );
                }
            })
        })
        .await;
        let (rows, status, error) = match result {
            Ok(Ok(rows)) => (rows, "done", None),
            Ok(Err(ynh_export::ExportError::Cancelled)) => (0, "cancelled", None),
            Ok(Err(e)) => (0, "failed", Some(e.to_string())),
            Err(e) => (0, "failed", Some(e.to_string())),
        };
        let state = handle.state::<AppState>();
        lock(&state.exports).remove(&export_id);
        let err = error.clone();
        if let Err(e) = state
            .engine
            .db()
            .write(1, move |c| {
                maintenance::export_finished(c, export_id, rows as i64, status, err.as_deref())
            })
            .await
        {
            tracing::warn!(error = %e, "failed to record export result");
        }
        let _ = handle.emit(
            EXPORT_PROGRESS,
            ExportProgress {
                export_id,
                rows,
                status,
                path: out_path,
                error,
            },
        );
    });
    Ok(Some(ExportStarted {
        export_id,
        path: path_str,
    }))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_export(state: State<'_, AppState>, export_id: i64) -> CmdResult<bool> {
    Ok(match lock(&state.exports).get(&export_id) {
        Some(flag) => {
            flag.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn export_history(state: State<'_, AppState>) -> CmdResult<Vec<ExportHistoryRow>> {
    Ok(state
        .engine
        .db()
        .read(|c| maintenance::export_history(c, 50))
        .await?)
}

fn chrono_stamp() -> String {
    ynh_domain::time::to_rfc3339(ynh_domain::time::now_ts())
        .map(|s| s.chars().filter(|c| c.is_ascii_digit()).take(14).collect())
        .unwrap_or_else(|| "export".into())
}
