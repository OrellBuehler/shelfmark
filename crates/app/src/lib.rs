mod audible;
mod audible_download;
mod audio;
mod caller;
mod devices;
mod discover;
pub mod abs;
pub mod jobs;
mod kindle;
mod library;
mod media;
mod net;
mod policy;
mod prefs;
mod reading;
mod service;
mod state;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use caller::{Caller, Role};
pub use kindle::{DeviceCall, DeviceProgress, DeviceStore, LinkedDevice, Pending, Security, Smtp};
pub use media::audio_mime;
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
