mod audible;
mod audible_download;
mod audio;
mod audio_import;
mod caller;
mod device_files;
mod device_library;
mod devices;
mod discover;
mod highlights;
pub mod abs;
pub mod jobs;
mod kindle;
mod library;
mod media;
mod naming;
mod net;
pub mod openapi;
mod ops;
mod passages;
mod policy;
mod prefs;
mod reading;
mod reflow;
mod send_rules;
mod service;
mod state;
mod sync;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use caller::{Caller, Role};
pub use device_files::DeviceReport;
pub use device_library::{Browse, Grouping, MetaRequest};
pub use kindle::{
    DeviceCall, DeviceCondition, DeviceProgress, DeviceStore, DeviceSync, LinkedDevice, Pending,
    Security, Smtp,
};
pub use media::audio_mime;
pub use ops::describe;
pub use policy::{Hosted, NEEDS_ADMIN};
pub use prefs::PrefsStore;
pub use service::Service;

type R<T> = Result<T, String>;

fn e(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
