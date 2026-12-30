mod cut;
mod index;
mod read;
mod search;
mod words;

#[cfg(test)]
mod tests;

pub use cut::Passage;
pub use index::{Index, Source, remove};
pub use read::{FORMATS, Section, read};
pub use search::{Found, Hit};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("search index: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("search index: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Unreadable(String),
}

pub type Result<T> = std::result::Result<T, Error>;
