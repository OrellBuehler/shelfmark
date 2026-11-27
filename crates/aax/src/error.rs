use std::io::ErrorKind;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(std::io::Error),
    #[error("not an AAXC file: {0}")]
    NotAaxc(String),
    #[error("this is an old .aax file (activation bytes), only AAXC files are supported")]
    OldAax,
    #[error("the key or iv is wrong, the decrypted audio is not valid AAC")]
    WrongKey,
    #[error("corrupt mp4: {0}")]
    Corrupt(String),
    #[error("unsupported mp4: {0}")]
    Unsupported(String),
    #[error("{0}")]
    Invalid(String),
    #[error("cancelled")]
    Cancelled,
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Error {
        if err.kind() == ErrorKind::UnexpectedEof {
            Error::Corrupt("the file ends before the data its headers describe".into())
        } else {
            Error::Io(err)
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_past_the_end_is_corrupt_and_real_failures_stay_io() {
        let eof = std::io::Error::from(ErrorKind::UnexpectedEof);
        assert!(matches!(Error::from(eof), Error::Corrupt(_)));
        let denied = std::io::Error::from(ErrorKind::PermissionDenied);
        assert!(matches!(Error::from(denied), Error::Io(_)));
        let missing = std::io::Error::from(ErrorKind::NotFound);
        assert!(matches!(Error::from(missing), Error::Io(_)));
    }
}
