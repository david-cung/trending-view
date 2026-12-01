pub mod analytics;
pub mod app;
pub mod campaigns;
pub mod data;
pub mod export;
pub mod niches;

use crate::error::{CmdError, CmdResult};

pub(crate) const MAX_TEXT: usize = 200;

pub(crate) fn check_id(id: i64) -> CmdResult<i64> {
    if id > 0 {
        Ok(id)
    } else {
        Err(CmdError::invalid("invalid id"))
    }
}

pub(crate) fn check_text(field: &str, value: &Option<String>) -> CmdResult<()> {
    match value {
        Some(v) if v.chars().count() > MAX_TEXT => {
            Err(CmdError::invalid(format!("{field} is too long")))
        }
        _ => Ok(()),
    }
}

/// Slugs, country/language codes and similar identifiers.
pub(crate) fn check_token(field: &str, value: &Option<String>) -> CmdResult<()> {
    match value {
        Some(v)
            if v.len() > 64
                || !v
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
        {
            Err(CmdError::invalid(format!("{field} has an invalid format")))
        }
        _ => Ok(()),
    }
}

/// Shows a native save dialog. Paths are always chosen by the user through
/// the OS dialog; the frontend never supplies file system paths.
pub(crate) async fn save_dialog(
    app: &tauri::AppHandle,
    title: &str,
    file_name: &str,
    filter: (&str, &[&str]),
) -> CmdResult<Option<std::path::PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .set_file_name(file_name)
        .add_filter(filter.0, filter.1)
        .save_file(move |p| {
            let _ = tx.send(p);
        });
    let picked = rx
        .await
        .map_err(|_| CmdError::internal("dialog closed unexpectedly"))?;
    picked
        .map(|p| p.into_path().map_err(|e| CmdError::invalid(e.to_string())))
        .transpose()
}

pub(crate) async fn open_dialog(
    app: &tauri::AppHandle,
    title: &str,
    filter: (&str, &[&str]),
) -> CmdResult<Option<std::path::PathBuf>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .add_filter(filter.0, filter.1)
        .pick_file(move |p| {
            let _ = tx.send(p);
        });
    let picked = rx
        .await
        .map_err(|_| CmdError::internal("dialog closed unexpectedly"))?;
    picked
        .map(|p| p.into_path().map_err(|e| CmdError::invalid(e.to_string())))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ynh_storage::query::{ChannelQuery, VideoQuery};

    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    #[test]
    fn ids_must_be_positive() {
        assert!(check_id(1).is_ok());
        assert_eq!(check_id(0).unwrap_err().kind, "invalid");
        assert!(check_id(-5).is_err());
    }

    #[test]
    fn text_is_bounded_by_characters() {
        assert!(check_text("search", &None).is_ok());
        assert!(check_text("search", &s(&"ệ".repeat(MAX_TEXT))).is_ok());
        assert!(check_text("search", &s(&"a".repeat(MAX_TEXT + 1))).is_err());
    }

    #[test]
    fn tokens_reject_sql_and_path_characters() {
        for ok in ["gaming", "personal-finance", "VN", "vi_VN"] {
            assert!(check_token("t", &s(ok)).is_ok(), "{ok}");
        }
        for bad in ["a b", "x';--", "../etc", "a/b", "é"] {
            assert!(check_token("t", &s(bad)).is_err(), "{bad}");
        }
        assert!(check_token("t", &s(&"a".repeat(65))).is_err());
    }

    #[test]
    fn query_validation_covers_free_form_fields() {
        let mut q = ChannelQuery::default();
        assert!(data::validate_channel_query(&q).is_ok());
        q.country = s("US;DROP");
        assert!(data::validate_channel_query(&q).is_err());

        let mut v = VideoQuery::default();
        assert!(data::validate_video_query(&v).is_ok());
        v.content_type = s("short video");
        assert!(data::validate_video_query(&v).is_err());
        v.content_type = s("short");
        v.search = s(&"x".repeat(MAX_TEXT + 1));
        assert!(data::validate_video_query(&v).is_err());
    }
}
