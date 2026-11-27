mod aac;
mod chapters;
mod decrypt;
mod error;
mod fixup;
mod mp4;
mod tables;
mod tags;
mod update;

pub use chapters::{Chapter, read_chapters, write_chapters};
pub use decrypt::decrypt;
pub use error::{Error, Result};
pub use tags::{Tags, write_tags};
