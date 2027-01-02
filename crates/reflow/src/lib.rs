mod book;
mod contents;
mod digital;
mod engine;
mod epub;
mod error;
mod files;
mod look;
mod outline;
mod pdf;
mod pictures;
mod review;
mod series;
mod style;
mod table;
mod text;
mod unread;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use shelfmark_model::Metadata;

pub use engine::{Engine, start};
pub use error::{Error, Result};
pub use files::{Download, absent, install, keep_only, missing, runtime, supported, sweep};
pub use review::{Changes, Closeups, Review, closeups, page, picture, review, revise};

pub struct PdfText {
    pub pages: Vec<String>,
    pub chapters: Vec<(usize, String)>,
}

pub fn pdf_text(src: &Path) -> Result<PdfText> {
    let pdf = pdf::Pdf::open(src)?;
    let marks = pdf.outline().into_iter();
    Ok(PdfText {
        pages: pdf.plain(),
        chapters: marks.map(|mark| (mark.sheet, mark.title)).collect(),
    })
}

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
    let fonts = pdf.fonts();
    let mut trust = engine::Trust::default();
    let mut cover = None;
    let mut scans = Vec::with_capacity(total);
    for index in 0..total {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        progress(index as u64, total as u64);
        let image = pdf.render(index);
        let mut text = pdf.text(index, &fonts, &image);
        if !engine.trusts(&mut trust, &image, &text)? {
            text = digital::Text::default();
        }
        scans.push(engine.read(&image, text)?);
        if index == 0 {
            cover = Some(pdf::cover(&image)?);
        }
    }
    let book = book::book(scans, &pdf.outline());
    if book.blocks.iter().all(book::Block::is_empty) {
        return Err(Error::NoText);
    }
    let picture = &mut |at: usize| book.pictures[at].finished();
    epub::write(dst, meta, &book, cover.as_deref(), picture)?;
    progress(total as u64, total as u64);
    Ok(())
}
