use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shelfmark_model::Metadata;
use zip::ZipArchive;
use zip::result::ZipError;

use crate::book::{Block, Book, Inline, Shape, Source};
use crate::pdf::{Pdf, closeup, jpeg};
use crate::text::Rect;
use crate::{Error, Result, epub};

pub(crate) const SAVED: &str = "META-INF/shelfmark.json";
const SURE: f32 = 0.9;
const LOWEST: u8 = 4;
const CLOSEUP_HEIGHT: u32 = 1600;

type Zip = ZipArchive<BufReader<File>>;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Origin {
    pub(crate) page: usize,
    pub(crate) rect: [f32; 4],
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Spot {
    pub(crate) page: usize,
    pub(crate) rect: [f32; 4],
    pub(crate) text: String,
    pub(crate) done: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct Saved {
    pub(crate) digest: String,
    pub(crate) book: Book,
}

#[derive(Serialize, JsonSchema)]
pub struct Review {
    version: String,
    pages: usize,
    colors: Vec<[u8; 3]>,
    blocks: Vec<Block>,
    spots: Vec<Spot>,
}

pub struct Closeups {
    pub page: Vec<u8>,
    pub spots: Vec<Vec<u8>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum Entry {
    Kept(usize),
    New(Box<Block>),
}

#[derive(Deserialize, JsonSchema)]
pub struct Changes {
    version: String,
    blocks: Vec<Entry>,
    done: Vec<usize>,
    #[serde(default)]
    read: BTreeMap<usize, String>,
}

impl Review {
    pub fn open_spots(&self) -> usize {
        self.spots.iter().filter(|spot| !spot.done).count()
    }
}

fn share(rect: &Rect, (width, height): (f32, f32)) -> [f32; 4] {
    let share = |at: f32, side: f32| {
        let share = (at / side.max(1.0)).clamp(0.0, 1.0);
        (share * 10_000.0).round() / 10_000.0
    };
    [
        share(rect.x0, width),
        share(rect.y0, height),
        share(rect.x1, width),
        share(rect.y1, height),
    ]
}

pub(crate) fn origins(
    read: &[usize],
    own: Option<(usize, Rect)>,
    sources: &[Source],
    sides: &[(f32, f32)],
) -> Vec<Origin> {
    let read = read.iter().map(|&at| (sources[at].page, sources[at].rect));
    let mut pages: Vec<(usize, Rect)> = Vec::new();
    for (page, rect) in own.into_iter().chain(read) {
        match pages.iter_mut().find(|other| other.0 == page) {
            Some((_, other)) => *other = other.union(&rect),
            None => pages.push((page, rect)),
        }
    }
    let pages = pages.into_iter().map(|(page, rect)| Origin {
        page,
        rect: share(&rect, sides[page]),
    });
    pages.collect()
}

pub(crate) fn spots(
    blocks: impl Iterator<Item = Vec<usize>>,
    sources: &[Source],
    unread: &[Vec<Rect>],
    sides: &[(f32, f32)],
) -> Vec<Spot> {
    let mut found: Vec<(usize, Rect, String)> = Vec::new();
    let mut seen = HashSet::new();
    for block in blocks {
        let read: Vec<usize> = block.into_iter().filter(|&at| seen.insert(at)).collect();
        let near = |&a: &usize, &b: &usize| {
            let (a, b) = (&sources[a], &sources[b]);
            a.confidence < SURE && b.confidence < SURE && a.page == b.page
        };
        for run in read.chunk_by(near) {
            let run = run.iter().map(|&at| &sources[at]);
            for source in run.clone().take(1).filter(|first| first.confidence < SURE) {
                let rects = run.clone().map(|source| source.rect);
                let rect = rects.fold(source.rect, |all, rect| all.union(&rect));
                let texts: Vec<&str> = run.clone().map(|source| source.text.as_str()).collect();
                found.push((source.page, rect, texts.join(" ")));
            }
        }
    }
    for (page, rects) in unread.iter().enumerate() {
        found.extend(rects.iter().map(|&rect| (page, rect, String::new())));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.y0.total_cmp(&b.1.y0)));
    let spots = found.into_iter().map(|(page, rect, text)| Spot {
        page,
        rect: share(&rect, sides[page]),
        text,
        done: false,
    });
    spots.collect()
}

fn entry(zip: &mut Zip, name: &str) -> Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    match zip.by_name(name) {
        Ok(mut file) => file.read_to_end(&mut data)?,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    Ok(Some(data))
}

fn hex(hash: Sha256) -> String {
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn digest(parts: impl Iterator<Item = Vec<u8>>) -> String {
    let mut hash = Sha256::new();
    parts.for_each(|part| hash.update(part));
    hex(hash)
}

fn open(epub: &Path) -> Result<Option<(Zip, String, Book)>> {
    let mut zip = ZipArchive::new(BufReader::new(File::open(epub)?))?;
    let Some(data) = entry(&mut zip, SAVED)? else {
        return Ok(None);
    };
    let Ok(saved) = serde_json::from_slice::<Saved>(&data) else {
        return Ok(None);
    };
    let mut parts = Vec::new();
    while let Some(part) = entry(&mut zip, &epub::part(parts.len()))? {
        parts.push(part);
    }
    let same = digest(parts.into_iter()) == saved.digest;
    let version = digest(std::iter::once(data));
    Ok(same.then_some((zip, version, saved.book)))
}

pub fn review(epub: &Path) -> Result<Option<Review>> {
    Ok(open(epub)?.map(|(_, version, book)| Review {
        version,
        pages: book.pages,
        colors: book.colors,
        blocks: book.blocks,
        spots: book.spots,
    }))
}

pub fn page(pdf: &Path, index: usize) -> Result<Option<Vec<u8>>> {
    let pdf = Pdf::open(pdf)?;
    (index < pdf.len()).then(|| pdf.preview(index)).transpose()
}

pub fn closeups(pdf: &Path, index: usize, rects: &[[f32; 4]]) -> Result<Option<Closeups>> {
    let pdf = Pdf::open(pdf)?;
    if index >= pdf.len() {
        return Ok(None);
    }
    let image = pdf.render(index);
    let spots = rects.iter().map(|rect| closeup(&image, rect));
    Ok(Some(Closeups {
        spots: spots.collect::<Result<_>>()?,
        page: jpeg(&image, CLOSEUP_HEIGHT)?,
    }))
}

pub fn picture(epub: &Path, index: usize) -> Result<Option<Vec<u8>>> {
    let mut zip = ZipArchive::new(BufReader::new(File::open(epub)?))?;
    entry(&mut zip, &epub::picture(index))
}

struct Check {
    ids: HashSet<String>,
    pictures: HashSet<usize>,
    colors: usize,
    pages: usize,
    numbers: HashSet<usize>,
}

impl Check {
    fn text(&mut self, text: &mut Vec<Inline>) {
        text.retain_mut(|inline| match inline {
            Inline::Text(text, style) => {
                style.color = style.color.filter(|&color| color < self.colors);
                !text.is_empty()
            }
            Inline::Break => true,
            Inline::Page(number) => self.numbers.insert(*number),
        });
    }

    fn block(&mut self, mut block: Block) -> Vec<Block> {
        self.text(&mut block.text);
        block.id = block.id.filter(|id| self.ids.remove(id));
        block.origins.retain(|origin| origin.page < self.pages);
        match &mut block.shape {
            Shape::Page(number) => {
                if !self.numbers.insert(*number) {
                    return Vec::new();
                }
            }
            Shape::Heading(level) => *level = (*level).clamp(1, LOWEST),
            Shape::Table { rows, .. } => {
                for cell in rows.iter_mut().flatten() {
                    self.text(cell);
                }
            }
            Shape::Pictures(figures) => {
                figures.retain(|figure| self.pictures.remove(&figure.picture));
                for figure in figures.iter_mut() {
                    self.text(&mut figure.caption);
                }
                if figures.is_empty() {
                    return Vec::new();
                }
            }
            Shape::Paragraph | Shape::Code | Shape::Bullet | Shape::Numbered(_) => {}
        }
        let says =
            |inline: &Inline| matches!(inline, Inline::Text(text, _) if !text.trim().is_empty());
        let plain = !matches!(
            block.shape,
            Shape::Page(_) | Shape::Table { .. } | Shape::Pictures(_)
        );
        if plain && !block.text.iter().any(says) {
            let pages = block.text.iter().filter_map(|inline| match inline {
                Inline::Page(number) => Some(Block {
                    shape: Shape::Page(*number),
                    text: Vec::new(),
                    ..block.clone()
                }),
                _ => None,
            });
            return pages.collect();
        }
        vec![block]
    }
}

fn pictures(blocks: &[Block]) -> HashSet<usize> {
    let shown = blocks.iter().filter_map(|block| match &block.shape {
        Shape::Pictures(figures) => Some(figures.iter().map(|figure| figure.picture)),
        _ => None,
    });
    shown.flatten().collect()
}

pub fn revise(src: &Path, dst: &Path, meta: &Metadata, mut changes: Changes) -> Result<()> {
    let (mut zip, version, mut book) = open(src)?.ok_or(Error::Changed)?;
    if version != changes.version {
        return Err(Error::Changed);
    }
    let mut check = Check {
        ids: book.blocks.iter().filter_map(|b| b.id.clone()).collect(),
        pictures: pictures(&book.blocks),
        colors: book.colors.len(),
        pages: book.pages,
        numbers: HashSet::new(),
    };
    let blocks = changes.blocks.into_iter().filter_map(|entry| match entry {
        Entry::Kept(at) => book.blocks.get(at).cloned(),
        Entry::New(block) => Some(*block),
    });
    book.blocks = blocks.flat_map(|block| check.block(block)).collect();
    for (at, spot) in book.spots.iter_mut().enumerate() {
        spot.done = changes.done.contains(&at);
        if let Some(text) = changes.read.remove(&at) {
            spot.text = text;
        }
    }
    let cover = entry(&mut zip, epub::COVER)?;
    let picture = &mut |at| {
        let data = entry(&mut zip, &epub::picture(at))?;
        data.ok_or(Error::Zip(ZipError::FileNotFound))
    };
    epub::write(dst, meta, &book, cover.as_deref(), picture)
}
