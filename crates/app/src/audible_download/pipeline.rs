use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shelfmark_aax::Error as AaxError;
use shelfmark_audible::{Drm, Error, License, Product};
use shelfmark_audio::rename::spot_for_new;
use shelfmark_audio::transfer::free_space;
use shelfmark_model::naming::Template;
use shelfmark_model::{AudioLayout, AudiobookRow};

use super::e;
use super::files::{
    Names, WORK_DIR, discard, existing, human, image_ext, len, names, place, remove, sidecar,
    space_needed, starts_with_pdf, tidy, work_file,
};
use super::source::Source;

pub type Report<'a> = &'a (dyn Fn(&'static str, u64, u64) + Sync);

pub struct Book {
    pub row: AudiobookRow,
    pub thumb: Option<Vec<u8>>,
}

pub struct Target {
    pub dir: PathBuf,
    pub layout: AudioLayout,
    pub template: Option<Template>,
}

#[derive(Debug, PartialEq)]
pub enum Stop {
    Cancelled,
    Throttled(String),
    Account(String),
    Failed(String),
}

#[derive(Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Identity {
    size: Option<u64>,
    acr: Option<String>,
    version: Option<String>,
    file_version: Option<String>,
}

impl Identity {
    fn of(license: &License) -> Self {
        let reference = &license.metadata["content_reference"];
        let field = |name: &str| match &reference[name] {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        };
        Identity {
            size: license.size,
            acr: field("acr"),
            version: field("version"),
            file_version: field("file_version"),
        }
    }
}

pub(super) fn disk(err: std::io::Error) -> Stop {
    Stop::Failed(format!("Could not write to the download folder: {err}"))
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn stop(err: Error) -> Stop {
    match err {
        Error::Cancelled => Stop::Cancelled,
        Error::Throttled(message) => Stop::Throttled(sentence(&message)),
        Error::Account(message) => Stop::Account(sentence(&message)),
        Error::Io(err) => disk(err),
        other => Stop::Failed(sentence(&other.to_string())),
    }
}

pub(super) fn check(cancel: &AtomicBool) -> Result<(), Stop> {
    if cancel.load(Ordering::Relaxed) {
        Err(Stop::Cancelled)
    } else {
        Ok(())
    }
}

fn unlock_message(err: &AaxError) -> String {
    match err {
        AaxError::WrongKey => "Shelfmark could not unlock the downloaded file with the key Audible sent. The file was discarded, try the download again.".into(),
        AaxError::OldAax => "Audible delivered this title in its older AAX format, which Shelfmark cannot unlock.".into(),
        other => format!("The downloaded file could not be read ({other}). It was discarded, try the download again."),
    }
}

struct Ctx<'a> {
    source: &'a dyn Source,
    cancel: &'a AtomicBool,
    report: Report<'a>,
    root: &'a Path,
    work: PathBuf,
    names: Names,
}

impl Ctx<'_> {
    fn prepare(&self, license: &License, part: &Path) -> Result<(), Stop> {
        fs::create_dir_all(&self.work).map_err(disk)?;
        let note = work_file(&self.work, &self.names.asin, "json");
        let fresh = Identity::of(license);
        let kept: Option<Identity> = fs::read(&note)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let same = fresh != Identity::default() && kept.as_ref() == Some(&fresh);
        let oversized = license.size.is_some_and(|size| len(part) > size);
        if !same || oversized {
            remove(part);
        }
        fs::write(
            &note,
            serde_json::to_vec(&fresh)
                .map_err(e)
                .map_err(Stop::Failed)?,
        )
        .map_err(disk)
    }

    fn check_space(&self, license: &License, part: &Path) -> Result<(), Stop> {
        let need = space_needed(license.size, len(part));
        match free_space(self.root) {
            Some(free) if free < need => Err(Stop::Failed(format!(
                "Not enough free space in {}: about {} needed, {} free.",
                self.root.display(),
                human(need),
                human(free)
            ))),
            _ => Ok(()),
        }
    }

    fn obtain(&self) -> Result<(License, PathBuf), Stop> {
        let asin = &self.names.asin;
        let report = self.report;
        let mut renewed = false;
        loop {
            check(self.cancel)?;
            report("license", 0, 0);
            let license = self.source.license(asin).map_err(stop)?;
            let ext = match license.drm {
                Drm::Adrm { .. } => "aaxc",
                Drm::None => "mp3",
            };
            let part = work_file(&self.work, asin, ext);
            self.prepare(&license, &part)?;
            self.check_space(&license, &part)?;
            let step = move |done, total| report("downloading", done, total);
            match self.source.fetch(&license.url, &part, &step) {
                Ok(()) => return Ok((license, part)),
                Err(Error::LinkExpired) if !renewed => renewed = true,
                Err(err) => return Err(stop(err)),
            }
        }
    }

    fn cover(&self, product: Option<&Product>, thumb: Option<&[u8]>) -> Option<Vec<u8>> {
        product
            .and_then(|p| p.cover_url.as_deref())
            .and_then(|url| self.source.image(url))
            .filter(|bytes| image_ext(bytes).is_some())
            .or_else(|| {
                thumb
                    .filter(|bytes| image_ext(bytes).is_some())
                    .map(<[u8]>::to_vec)
            })
    }

    fn unlock(
        &self,
        download: &Path,
        plain: &Path,
        key: &[u8; 16],
        iv: &[u8; 16],
    ) -> Result<(), Stop> {
        let report = self.report;
        let step = move |done, total| report("decrypting", done, total);
        remove(plain);
        match shelfmark_aax::decrypt(download, plain, key, iv, self.cancel, &step) {
            Ok(()) => Ok(()),
            Err(AaxError::Cancelled) => Err(Stop::Cancelled),
            Err(AaxError::Io(err)) => Err(disk(err)),
            Err(err) => {
                discard(download);
                Err(Stop::Failed(unlock_message(&err)))
            }
        }
    }

    fn tag(
        &self,
        plain: &Path,
        book: &Book,
        license: &License,
        product: Option<&Product>,
        cover: Option<Vec<u8>>,
    ) -> Result<(), Stop> {
        let row = &book.row;
        let tags = shelfmark_aax::Tags {
            title: if row.title.trim().is_empty() {
                self.names.asin.clone()
            } else {
                row.title.clone()
            },
            subtitle: row.subtitle.clone(),
            authors: row.authors.clone(),
            narrators: row.narrators.clone(),
            series: row.series.clone(),
            series_index: row.series_index,
            publisher: row.publisher.clone(),
            language: row.language.clone(),
            release_date: row.release_date.clone(),
            description: row.description.clone(),
            asin: Some(self.names.asin.clone()),
            genres: product.map(|p| p.genres.clone()).unwrap_or_default(),
            cover,
        };
        let failed =
            |err: AaxError| Stop::Failed(format!("Could not write the audiobook's tags: {err}"));
        shelfmark_aax::write_tags(plain, &tags).map_err(failed)?;
        if license.chapters.is_empty() {
            return Ok(());
        }
        let chapters: Vec<shelfmark_aax::Chapter> = license
            .chapters
            .iter()
            .map(|c| shelfmark_aax::Chapter {
                title: c.title.clone(),
                start_ms: c.start_ms,
                length_ms: c.length_ms,
            })
            .collect();
        shelfmark_aax::write_chapters(plain, &chapters).map_err(failed)
    }

    fn pdf(&self, url: &str) -> Result<Option<PathBuf>, Stop> {
        let path = work_file(&self.work, &self.names.asin, "pdf");
        remove(&path);
        let result = self.source.fetch(url, &path, &|_, _| {});
        let valid = result.is_ok() && starts_with_pdf(&path);
        if !valid {
            remove(&path);
        }
        match result {
            Err(Error::Cancelled) => Err(Stop::Cancelled),
            _ => Ok(valid.then_some(path)),
        }
    }

    fn extras(
        &self,
        book: &Book,
        license: &License,
        product: Option<&Product>,
        cover: Option<&[u8]>,
    ) -> Result<Vec<(PathBuf, String)>, Stop> {
        let (asin, base) = (&self.names.asin, &self.names.base);
        let mut out = Vec::new();
        if let Some((bytes, ext)) = cover.and_then(|b| Some((b, image_ext(b)?))) {
            let path = work_file(&self.work, asin, ext);
            fs::write(&path, bytes).map_err(disk)?;
            out.push((path, format!("{base}.{ext}")));
        }
        let json = serde_json::to_vec_pretty(&sidecar(&book.row, product, license))
            .map_err(e)
            .map_err(Stop::Failed)?;
        let path = work_file(&self.work, asin, "metadata.json");
        fs::write(&path, json).map_err(disk)?;
        out.push((path, format!("{base}.metadata.json")));
        if let Some(url) = &license.pdf_url
            && let Some(path) = self.pdf(url)?
        {
            out.push((path, format!("{base}.pdf")));
        }
        Ok(out)
    }

    fn process(&self, book: &Book, dir: &Path) -> Result<PathBuf, Stop> {
        let asin = &self.names.asin;
        let (license, download) = self.obtain()?;
        let product = self.source.product(asin);
        let cover = self.cover(product.as_ref(), book.thumb.as_deref());
        check(self.cancel)?;
        let (audio, ext) = match license.drm {
            Drm::Adrm { key, iv } => {
                let plain = work_file(&self.work, asin, "m4b");
                self.unlock(&download, &plain, &key, &iv)?;
                discard(&download);
                (self.report)("finishing", 0, 0);
                self.tag(&plain, book, &license, product.as_ref(), cover.clone())?;
                (plain, "m4b")
            }
            Drm::None => {
                (self.report)("finishing", 0, 0);
                (download, "mp3")
            }
        };
        check(self.cancel)?;
        let extras = self.extras(book, &license, product.as_ref(), cover.as_deref())?;
        check(self.cancel)?;
        place(&audio, &format!("{}.{ext}", self.names.base), &extras, dir)
    }
}

pub fn run(
    source: &dyn Source,
    target: &Target,
    book: &Book,
    cancel: &AtomicBool,
    report: Report,
) -> Result<PathBuf, Stop> {
    let mut names = names(target.layout, &book.row)?;
    if let Some(template) = &target.template
        && let Some((dir, base)) = spot_for_new(template, &target.dir, &book.row)
    {
        (names.dir, names.base) = (dir, base);
    }
    let dir = target.dir.join(&names.dir);
    if let Some(found) = existing(&dir, &names.asin) {
        return Err(Stop::Failed(format!(
            "This title is already on disk: {}",
            found.display()
        )));
    }
    let ctx = Ctx {
        source,
        cancel,
        report,
        root: &target.dir,
        work: target.dir.join(WORK_DIR),
        names,
    };
    let result = ctx.process(book, &dir);
    tidy(&ctx.work, &ctx.names.asin, result.is_err());
    result
}
