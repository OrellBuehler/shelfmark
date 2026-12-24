use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("the EPUB could not be written: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the PDF is protected with a password")]
    Encrypted,
    #[error("the PDF is damaged or not a PDF")]
    Damaged,
    #[error("the EPUB was changed in the meantime")]
    Changed,
    #[error("no text was found in the PDF")]
    NoText,
    #[error("{0} does not match its checksum")]
    Checksum(&'static str),
    #[error("ONNX Runtime could not be loaded: {0}")]
    Runtime(String),
    #[error("the text recognition failed: {0}")]
    Ocr(String),
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;
