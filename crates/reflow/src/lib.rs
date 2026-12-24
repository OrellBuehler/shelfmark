mod engine;
mod epub;
mod error;
mod files;
mod pdf;
mod text;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use shelfmark_model::Metadata;

pub use engine::Engine;
pub use error::{Error, Result};
pub use files::{Download, install, missing, supported, sweep};

pub fn pdf_to_epub(
    src: &Path,
    dst: &Path,
    meta: &Metadata,
    engine: &Engine,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<()> {
    let pdf = pdf::Pdf::open(src)?;
    let total = pdf.len();
    let mut cover = None;
    let mut scans = Vec::with_capacity(total);
    for index in 0..total {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        progress(index as u64, total as u64);
        let image = pdf.render(index);
        scans.push(engine.read(&image)?);
        if index == 0 {
            cover = Some(pdf::jpeg(&image)?);
        }
    }
    let pages = text::pages(scans);
    if pages.iter().all(|page| page.blocks.is_empty()) {
        return Err(Error::NoText);
    }
    epub::write(dst, meta, &pages, cover.as_deref())?;
    progress(total as u64, total as u64);
    Ok(())
}
