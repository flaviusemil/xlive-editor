use std::path::PathBuf;

/// Errors produced while reading or validating X-Live data.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{path} is too small: expected at least {expected} bytes, found {found}")]
    TooSmall {
        path: PathBuf,
        expected: usize,
        found: usize,
    },

    #[error("not a RIFF/WAVE file ({path}): {detail}")]
    NotWave { path: PathBuf, detail: String },

    #[error("missing `data` chunk in {path}")]
    NoDataChunk { path: PathBuf },

    #[error("inconsistent session at {path}: {detail}")]
    Inconsistent { path: PathBuf, detail: String },

    #[error("not an X-Live session folder: {0}")]
    NotASession(PathBuf),

    #[error("audio error: {0}")]
    Audio(String),

    #[error("unsupported export: {detail}")]
    Unsupported { detail: String },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
