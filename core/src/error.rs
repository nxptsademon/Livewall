use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("package error: {0}")]
    Package(String),
    #[error("wallpaper not found: {0}")]
    NotFound(String),
    #[error("unsupported file type: {}", .0.display())]
    Unsupported(PathBuf),
    #[error("{0}")]
    Media(String),
    #[error("{0}")]
    Invalid(String),
}

impl Error {
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(err: zip::result::ZipError) -> Self {
        Self::Package(err.to_string())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Adds a context message to IO errors.
pub trait IoContext<T> {
    fn context(self, context: impl FnOnce() -> String) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn context(self, context: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|source| Error::Io {
            context: context(),
            source,
        })
    }
}
