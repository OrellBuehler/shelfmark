pub mod duplicates;
mod error;
mod group;
mod layout;
mod names;
pub mod rename;
pub mod scan;
mod sidecar;
mod store;
pub mod tags;
pub mod transfer;
mod walk;

pub use error::{Error, Result};
pub use group::{Group, group};
pub use layout::{book_dir, sanitize};
pub use scan::{ScanProgress, ScanSummary, scan, scan_including};
pub use store::{
    AudioStore, IndexedBook, IndexedFile, Issue, NewRoot, RemoteBook, RemoteSync, RootPatch,
    ScannedBook, ScannedFile, View,
};
pub use tags::{FileTags, LoftyReader, TagReader};
pub use walk::{AUDIO_EXTENSIONS, Entry, Kind, is_settled, settle, walk};
