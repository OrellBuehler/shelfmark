use std::path::Path;

use shelfmark_convert::Places;

use crate::cut::{Passage, ink, passages};
use crate::{Error, Result};

pub const FORMATS: [&str; 3] = ["EPUB", "KEPUB", "PDF"];
const PDF: &str = "application/pdf";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub href: String,
    pub media_type: String,
    pub ink: usize,
    pub start: f64,
    pub span: f64,
    pub passages: Vec<Passage>,
}

pub fn read(path: &Path, format: &str) -> Result<Vec<Section>> {
    match format {
        "PDF" => pdf(path),
        _ => epub(path),
    }
}

fn epub(path: &Path) -> Result<Vec<Section>> {
    let mut places = Places::open(path).map_err(|err| Error::Unreadable(err.to_string()))?;
    let mut chapter = None;
    let mut before = 0;
    let mut sections = Vec::new();
    for index in 0..places.sections() {
        let start = before as f64;
        let size = places.size(index);
        before += size;
        let Some(section) = places.section(index) else {
            continue;
        };
        let made = passages(&section.blocks, &section.chapters, &mut chapter);
        sections.push(Section {
            href: section.href,
            media_type: section.media_type,
            ink: section.ink,
            start,
            span: size as f64,
            passages: made,
        });
    }
    for section in &mut sections {
        section.start /= before.max(1) as f64;
        section.span /= before.max(1) as f64;
    }
    Ok(sections)
}

fn pdf(path: &Path) -> Result<Vec<Section>> {
    let text =
        shelfmark_reflow::pdf_text(path).map_err(|err| Error::Unreadable(err.to_string()))?;
    let count = text.pages.len();
    let mut chapter = None;
    let mut sections = Vec::with_capacity(count);
    for (index, page) in text.pages.iter().enumerate() {
        let mut blocks = Vec::new();
        let mut at = 0;
        for block in page.lines() {
            let block = block.split_whitespace().collect::<Vec<_>>().join(" ");
            if !block.is_empty() {
                let long = ink(&block);
                blocks.push((at, block));
                at += long;
            }
        }
        let titles = text.chapters.iter().filter(|(sheet, _)| *sheet == index);
        let titles: Vec<_> = titles.map(|(_, title)| (0, title.clone())).collect();
        if blocks.is_empty() {
            chapter = titles.last().map(|(_, title)| title.clone()).or(chapter);
            continue;
        }
        sections.push(Section {
            href: (index + 1).to_string(),
            media_type: PDF.to_string(),
            ink: at,
            start: (index + 1) as f64 / count as f64,
            span: 0.0,
            passages: passages(&blocks, &titles, &mut chapter),
        });
    }
    Ok(sections)
}
