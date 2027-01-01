use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Runtime(#[from] shelfmark_reflow::Error),
    #[error("the speech recognition failed: {0}")]
    Speech(#[from] ort::Error),
    #[error("the speech recognition is damaged: {0}")]
    Model(String),
    #[error("FFmpeg could not read the audio: {0}")]
    Audio(String),
    #[error("the EPUB could not be read: {0}")]
    Book(String),
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;
