use std::fmt;
use std::io;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    InvalidInput(String),
    CommandFailed {
        program: String,
        status: Option<i32>,
        stderr: String,
    },
    Plist(String),
    Wim(String),
    UnsupportedWim(String),
    DiskChanged(String),
    NotEnoughSpace {
        required: u64,
        available: u64,
    },
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "I/O error: {err}"),
            Error::InvalidInput(msg) => write!(f, "{msg}"),
            Error::CommandFailed {
                program,
                status,
                stderr,
            } => {
                let msg = stderr.trim();
                match (status, msg.is_empty()) {
                    (Some(s), true) => write!(f, "{program} failed (exit {s})"),
                    (Some(s), false) => write!(f, "{program} failed (exit {s}): {msg}"),
                    (None, true) => write!(f, "{program} failed"),
                    (None, false) => write!(f, "{program} failed: {msg}"),
                }
            }
            Error::Plist(msg) => write!(f, "Plist parse error: {msg}"),
            Error::Wim(msg) => write!(f, "WIM error: {msg}"),
            Error::UnsupportedWim(msg) => write!(f, "{msg}"),
            Error::DiskChanged(msg) => write!(f, "Target disk changed: {msg}"),
            Error::NotEnoughSpace {
                required,
                available,
            } => write!(
                f,
                "Not enough space on destination (need {}, available {})",
                crate::progress::format_bytes(*required),
                crate::progress::format_bytes(*available)
            ),
            Error::Cancelled => write!(f, "Operation cancelled by user"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Error::Io(value)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
