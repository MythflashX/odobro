//! Crate-wide error type.
//!
//! Commands return [`Result<T>`]; the [`Serialize`] impl flattens the error into
//! a tagged object so the frontend can branch on `kind` without string matching.

use serde::{Serialize, Serializer};

/// Every failure mode the backend can surface to the UI.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Invalid(String),

    #[error("{0}")]
    Conflict(String),

    #[error("storage error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid url: {0}")]
    Url(#[from] url::ParseError),

    #[error("windowing error: {0}")]
    Tauri(#[from] tauri::Error),

    /// A lock was poisoned by a panic in another thread. Unrecoverable in
    /// practice, but we surface it instead of propagating the panic.
    #[error("internal state was poisoned")]
    Poisoned,
}

impl Error {
    /// Stable machine-readable discriminant for the frontend.
    pub fn kind(&self) -> &'static str {
        match self {
            Error::NotFound(_) => "not_found",
            Error::Invalid(_) => "invalid",
            Error::Conflict(_) => "conflict",
            Error::Sqlite(_) => "storage",
            Error::Io(_) => "io",
            Error::Json(_) => "serialization",
            Error::Url(_) => "url",
            Error::Tauri(_) => "window",
            Error::Poisoned => "internal",
        }
    }

    /// Convenience constructor for `NotFound`.
    pub fn not_found(what: impl std::fmt::Display, id: impl std::fmt::Display) -> Self {
        Error::NotFound(format!("{what} `{id}` does not exist"))
    }

    /// Convenience constructor for `Invalid`.
    pub fn invalid(msg: impl Into<String>) -> Self {
        Error::Invalid(msg.into())
    }
}

impl<T> From<std::sync::PoisonError<T>> for Error {
    fn from(_: std::sync::PoisonError<T>) -> Self {
        Error::Poisoned
    }
}

impl Serialize for Error {
    // Fully qualified: `Result` in this module is the crate alias.
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("Error", 2)?;
        s.serialize_field("kind", self.kind())?;
        s.serialize_field("message", &self.to_string())?;
        s.end()
    }
}

/// Result alias used by every fallible backend function.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_to_tagged_object() {
        let err = Error::not_found("workspace", "abc");
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["kind"], "not_found");
        assert_eq!(json["message"], "workspace `abc` does not exist");
    }

    #[test]
    fn io_errors_keep_their_kind() {
        let err: Error = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "nope").into();
        assert_eq!(err.kind(), "io");
    }
}
