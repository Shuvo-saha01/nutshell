use serde::Serialize;

use super::registry::Tool;

/// Conversion failures. `Display` is the user-facing message; `detail`
/// carries technical context for logs (never file contents).
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("{tool} is required for this conversion but isn't installed.", tool = .0.name())]
    MissingTool(Tool),
    #[error("Converting {from} to {to} isn't supported.")]
    Unsupported { from: String, to: String },
    #[error("{0}")]
    InvalidInput(String),
    /// The operation would not make the file any smaller.
    #[error("{0}")]
    NotSmaller(String),
    #[error("{message}")]
    Engine { message: String, detail: String },
    #[error("The conversion was cancelled.")]
    Cancelled,
    #[error("The conversion took too long and was stopped.")]
    TimedOut,
    #[error("Nutshell can't write to {0}. Choose another output folder in Settings.")]
    NotWritable(String),
    #[error("A file system error occurred: {0}")]
    Io(String),
}

impl ConvertError {
    pub fn engine(message: impl Into<String>, detail: impl Into<String>) -> Self {
        ConvertError::Engine { message: message.into(), detail: detail.into() }
    }

    pub fn code(&self) -> &'static str {
        match self {
            ConvertError::MissingTool(_) => "missing_tool",
            ConvertError::Unsupported { .. } => "unsupported",
            ConvertError::InvalidInput(_) => "invalid_input",
            ConvertError::NotSmaller(_) => "not_smaller",
            ConvertError::Engine { .. } => "engine",
            ConvertError::Cancelled => "cancelled",
            ConvertError::TimedOut => "timeout",
            ConvertError::NotWritable(_) => "not_writable",
            ConvertError::Io(_) => "io",
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            ConvertError::Engine { detail, .. } => Some(detail),
            _ => None,
        }
    }
}

impl From<std::io::Error> for ConvertError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::PermissionDenied => ConvertError::Io("permission denied".into()),
            std::io::ErrorKind::NotFound => ConvertError::InvalidInput("The file no longer exists.".into()),
            std::io::ErrorKind::StorageFull => ConvertError::Io("the disk is full".into()),
            _ => ConvertError::Io(e.to_string()),
        }
    }
}

/// Serializable shape sent to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorInfo {
    pub code: &'static str,
    pub message: String,
}

impl From<&ConvertError> for ErrorInfo {
    fn from(e: &ConvertError) -> Self {
        ErrorInfo { code: e.code(), message: e.to_string() }
    }
}
