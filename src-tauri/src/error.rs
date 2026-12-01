use serde::Serialize;

/// Error returned to the frontend. Messages are user-facing and never contain
/// secrets (API keys are not part of any error path).
#[derive(Debug, Serialize)]
pub struct CmdError {
    pub kind: &'static str,
    pub message: String,
}

pub type CmdResult<T> = Result<T, CmdError>;

impl CmdError {
    pub fn invalid(message: impl Into<String>) -> Self {
        CmdError {
            kind: "invalid",
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        CmdError {
            kind: "internal",
            message: message.into(),
        }
    }
}

impl From<ynh_engine::EngineError> for CmdError {
    fn from(e: ynh_engine::EngineError) -> Self {
        use ynh_engine::EngineError as E;
        let kind = match &e {
            E::Invalid(_) => "invalid",
            E::Conflict(_) => "conflict",
            E::Provider(_) => "provider",
            E::Secrets(_) => "secrets",
            E::Storage(ynh_storage::StorageError::NotFound(_)) => "not_found",
            E::Storage(ynh_storage::StorageError::Invalid(_)) => "invalid",
            E::Storage(_) => "storage",
        };
        CmdError {
            kind,
            message: e.to_string(),
        }
    }
}

impl From<ynh_storage::StorageError> for CmdError {
    fn from(e: ynh_storage::StorageError) -> Self {
        ynh_engine::EngineError::from(e).into()
    }
}

impl From<ynh_export::ExportError> for CmdError {
    fn from(e: ynh_export::ExportError) -> Self {
        CmdError {
            kind: "export",
            message: e.to_string(),
        }
    }
}
