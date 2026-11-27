use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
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

pub type Result<T> = std::result::Result<T, Error>;
