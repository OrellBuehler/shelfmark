mod batch;
mod files;
mod pipeline;
mod source;
mod target;
#[cfg(test)]
mod tests;

pub use batch::{Busy, Summary, outcome, run_batch};
pub(crate) use files::{SPACE_MARGIN, full_title, human, place};
pub(crate) use pipeline::Stop;
pub(crate) use source::block_on;
pub use source::{Live, Pace};
pub use target::{DownloadTarget, NO_FOLDER, chosen_root, set_target, target};

use crate::{R, e};
