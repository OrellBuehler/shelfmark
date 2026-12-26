#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the file can't be read: {0}")]
    Io(#[from] std::io::Error),
    #[error("this isn't an EPUB file: {0}")]
    NotEpub(String),
    #[error("this isn't a ZIP file: {0}")]
    NotZip(String),
    #[error("the book is copy protected")]
    Protected,
    #[error("the book has no file {0}")]
    Missing(String),
    #[error("the file {0} is too large")]
    TooLarge(String),
    #[error("the file {0} isn't a sound that can be played")]
    NoSound(String),
    #[error("part {0} of the book can't be shown")]
    Broken(usize),
    #[error("the book has no part {0}")]
    NoSection(usize),
}

pub type Result<T> = std::result::Result<T, Error>;
