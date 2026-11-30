mod audible;
mod audible_download;
mod audio;
mod devices;
pub mod jobs;
mod library;
mod media;
mod service;
mod state;

pub use service::Service;

type R<T> = Result<T, String>;

fn e(err: impl std::fmt::Display) -> String {
    err.to_string()
}
