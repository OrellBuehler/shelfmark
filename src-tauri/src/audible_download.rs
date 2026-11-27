mod batch;
mod files;
mod pipeline;
mod source;
mod target;
#[cfg(test)]
mod tests;

pub use batch::{Busy, outcome, run_batch};
pub use source::{Live, Pace};
pub use target::{DownloadTarget, NO_FOLDER, chosen_root, set_target, target};

type R<T> = Result<T, String>;

fn e(err: impl std::fmt::Display) -> String {
    err.to_string()
}
