//! What can go wrong with a file, as every process of Leview says it.

use std::{fmt, io};

use serde::{Deserialize, Serialize};

/// Windows codes of a disk that was disconnected, or of a network that no longer answers, for which
/// Rust has no name of its own.
const DRIVE_GONE: [i32; 7] = [
    3,    // ERROR_PATH_NOT_FOUND
    15,   // ERROR_INVALID_DRIVE
    21,   // ERROR_NOT_READY
    53,   // ERROR_BAD_NETPATH
    64,   // ERROR_NETNAME_DELETED
    67,   // ERROR_BAD_NET_NAME
    1167, // ERROR_DEVICE_NOT_CONNECTED
];
/// `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
const IN_USE: [i32; 2] = [32, 33];
/// `ERROR_INVALID_NAME`: no file can have that name, so there is none.
const INVALID_NAME: i32 = 123;

/// The reason, which the user sees as a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Unsupported,
    Damaged,
    NotFound,
    NoPermission,
    TooLarge,
    DiskFull,
    InUse,
    Internal,
}

/// A reason with technical text for the trace. The user never sees `detail`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    pub kind: ErrorKind,
    #[serde(default)]
    pub detail: String,
}

impl Error {
    pub fn new(kind: ErrorKind, detail: impl fmt::Display) -> Self {
        Self {
            kind,
            detail: detail.to_string(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.detail)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        let kind = match (error.kind(), error.raw_os_error()) {
            (_, Some(code)) if IN_USE.contains(&code) => ErrorKind::InUse,
            (_, Some(code)) if DRIVE_GONE.contains(&code) || code == INVALID_NAME => {
                ErrorKind::NotFound
            }
            (io::ErrorKind::NotFound, _) => ErrorKind::NotFound,
            (io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem, _) => {
                ErrorKind::NoPermission
            }
            (io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded, _) => ErrorKind::DiskFull,
            // The content ends before it should, or does not make sense.
            (io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData, _) => ErrorKind::Damaged,
            _ => ErrorKind::Internal,
        };
        Self::new(kind, error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_errors_become_reasons() {
        for (code, kind) in [
            (2, ErrorKind::NotFound),
            (3, ErrorKind::NotFound),
            (5, ErrorKind::NoPermission),
            (19, ErrorKind::NoPermission),
            (32, ErrorKind::InUse),
            (53, ErrorKind::NotFound),
            (112, ErrorKind::DiskFull),
            (1295, ErrorKind::DiskFull),
            (123, ErrorKind::NotFound),
        ] {
            assert_eq!(
                Error::from(io::Error::from_raw_os_error(code)).kind,
                kind,
                "{code}"
            );
        }
        let cut = io::Error::from(io::ErrorKind::UnexpectedEof);
        assert_eq!(Error::from(cut).kind, ErrorKind::Damaged);
    }

    #[test]
    fn it_travels_with_the_names_of_the_protocol() {
        let error = Error::new(ErrorKind::NotFound, "no file");
        let text = serde_json::to_string(&error).unwrap();
        assert_eq!(text, r#"{"kind":"not_found","detail":"no file"}"#);
        assert_eq!(serde_json::from_str::<Error>(&text).unwrap(), error);
    }
}
