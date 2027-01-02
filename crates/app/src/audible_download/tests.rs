use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use shelfmark_audible::{Account, Chapter, Drm, Error, License, Product, parse_libation};
use shelfmark_audio::rename::{self, Pass, template_for};
use shelfmark_audio::{
    AudioStore, LoftyReader, NewRoot, RemoteBook, RootPatch, ScannedBook, ScannedFile, scan,
};
use shelfmark_model::naming::{NameKind, Template};
use shelfmark_model::{AudioLayout, AudioRoot, AudioState, AudiobookId, AudiobookRow};
use tempfile::TempDir;

use super::batch::{Busy, SKIPPED, Summary, account_key, outcome, run_batch};
use super::files::{
    MOVE_TRIES, SPACE_MARGIN, WORK_DIR, human, len, names, place, retried, sidecar, space_needed,
    tidy,
};
use super::pipeline::{Book, Stop, Target, run};
use super::source::{Live, Pace, Source};
use super::target::{DownloadTarget, NO_FOLDER, chosen_root, set_target, target};
use crate::jobs::End;

#[path = "../../../aax/tests/common/mod.rs"]
mod aaxc;

const ASIN: &str = "B01GSIZ5AC";
const FOLDER: &str = "Ego Is the Enemy [B01GSIZ5AC]";
const STEM: &str = "Ego Is the Enemy_ A Subtitle [B01GSIZ5AC]";
const NOTHING: &(dyn Fn(&'static str, u64, u64) + Sync) = &|_, _, _| {};

fn chapters() -> Vec<Chapter> {
    [
        ("Opening Credits", 0),
        ("Chapter 1", 3000),
        ("Epilog", 6000),
    ]
    .into_iter()
    .map(|(title, start_ms)| Chapter {
        title: title.into(),
        start_ms,
        length_ms: 3000,
    })
    .collect()
}

fn license(asin: &str, drm: Drm, size: Option<u64>, acr: &str) -> License {
    let tree: Vec<Value> = chapters()
        .iter()
        .map(|c| json!({"title": c.title, "start_offset_ms": c.start_ms, "length_ms": c.length_ms}))
        .collect();
    License {
        asin: asin.into(),
        url: format!("https://cds.example.test/{asin}.aaxc?token=secret"),
        drm,
        chapters: chapters(),
        runtime_ms: 9300,
        size,
        format: Some("AAX_44_128".into()),
        pdf_url: Some(format!("https://cds.example.test/{asin}.pdf")),
        metadata: json!({
            "content_reference": {"acr": acr, "asin": asin, "file_version": "9876", "version": "24049239"},
            "chapter_info": {"runtime_length_ms": 9300, "chapters": tree},
        }),
    }
}

fn adrm() -> Drm {
    Drm::Adrm {
        key: aaxc::KEY,
        iv: aaxc::IV,
    }
}

fn picture(side: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(side, side, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
    });
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    img.write_with_encoder(encoder).unwrap();
    out
}

fn product() -> Product {
    Product {
        json: json!({
            "asin": ASIN,
            "title": "Ego Is the Enemy",
            "subtitle": "A Subtitle",
            "authors": [{"asin": "B0AUTHOR01", "name": "Ryan Holiday"}],
            "rating": {"overall_distribution": {"display_average_rating": "4.8"}},
            "product_images": {"1215": "https://m.media-amazon.com/images/I/x._SL1215_.jpg"},
        }),
        cover_url: Some("https://m.media-amazon.com/images/I/x._SL1215_.jpg".into()),
        genres: vec!["Self Development".into(), "Success".into()],
    }
}

type Licensing = Box<dyn Fn(usize, &str) -> shelfmark_audible::Result<License>>;

struct Fake {
    license: Licensing,
    content: Vec<u8>,
    pdf: Vec<u8>,
    cover: Option<Vec<u8>>,
    product: Option<Product>,
    cut: Cell<Option<usize>>,
    expired: Cell<u32>,
    raise: Option<Arc<AtomicBool>>,
    readonly: bool,
    log: RefCell<Vec<String>>,
}

impl Fake {
    fn new(content: Vec<u8>) -> Fake {
        let size = content.len() as u64;
        Fake {
            license: Box::new(move |_, asin| Ok(license(asin, adrm(), Some(size), "CR!ONE"))),
            content,
            pdf: b"%PDF-1.7 a manual".to_vec(),
            cover: None,
            product: None,
            cut: Cell::new(None),
            expired: Cell::new(0),
            raise: None,
            readonly: false,
            log: RefCell::new(Vec::new()),
        }
    }

    fn licensed(
        mut self,
        make: impl Fn(usize, &str) -> shelfmark_audible::Result<License> + 'static,
    ) -> Fake {
        self.license = Box::new(make);
        self
    }

    fn calls(&self) -> Vec<String> {
        self.log.borrow().clone()
    }

    fn count(&self, what: &str) -> usize {
        self.log
            .borrow()
            .iter()
            .filter(|c| c.starts_with(what))
            .count()
    }
}

impl Source for Fake {
    fn license(&self, asin: &str) -> shelfmark_audible::Result<License> {
        let n = self.count("license");
        self.log.borrow_mut().push("license".into());
        (self.license)(n, asin)
    }

    fn product(&self, _: &str) -> Option<Product> {
        self.log.borrow_mut().push("product".into());
        self.product.clone()
    }

    fn image(&self, url: &str) -> Option<Vec<u8>> {
        self.log.borrow_mut().push(format!("image {url}"));
        self.cover.clone()
    }

    fn fetch(
        &self,
        url: &str,
        dest: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> shelfmark_audible::Result<()> {
        if url.ends_with(".pdf") {
            self.log.borrow_mut().push("pdf".into());
            fs::write(dest, &self.pdf).unwrap();
            return Ok(());
        }
        let have = len(dest) as usize;
        self.log.borrow_mut().push(format!("fetch@{have}"));
        if self.expired.get() > 0 {
            self.expired.set(self.expired.get() - 1);
            return Err(Error::LinkExpired);
        }
        let end = self.cut.take().unwrap_or(self.content.len());
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dest)
            .unwrap();
        file.write_all(&self.content[have.min(end)..end]).unwrap();
        if self.readonly {
            let mut permissions = file.metadata().unwrap().permissions();
            permissions.set_readonly(true);
            file.set_permissions(permissions).unwrap();
        }
        progress(end as u64, self.content.len() as u64);
        if let Some(flag) = &self.raise {
            flag.store(true, Ordering::SeqCst);
            return Err(Error::Cancelled);
        }
        if end < self.content.len() {
            Err(Error::Incomplete)
        } else {
            Ok(())
        }
    }
}

impl<T: Source + ?Sized> Source for &T {
    fn license(&self, asin: &str) -> shelfmark_audible::Result<License> {
        (**self).license(asin)
    }

    fn product(&self, asin: &str) -> Option<Product> {
        (**self).product(asin)
    }

    fn image(&self, url: &str) -> Option<Vec<u8>> {
        (**self).image(url)
    }

    fn fetch(
        &self,
        url: &str,
        dest: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> shelfmark_audible::Result<()> {
        (**self).fetch(url, dest, progress)
    }
}

fn remote(asin: &str, title: &str) -> RemoteBook {
    RemoteBook {
        asin: asin.into(),
        title: title.into(),
        subtitle: Some("A Subtitle".into()),
        authors: vec!["Ryan Holiday".into()],
        narrators: vec!["Ryan Holiday".into(), "Second Voice".into()],
        series: Some("Stoic".into()),
        series_index: Some(2.0),
        publisher: Some("Penguin".into()),
        language: Some("english".into()),
        release_date: Some("2016-06-14".into()),
        duration_ms: 416 * 60_000,
        description: Some("<p>Text</p>".into()),
        added: Some("2020-01-01T00:00:00Z".into()),
    }
}

struct Rig {
    _lib: TempDir,
    disk: TempDir,
    store: AudioStore,
    root: AudioRoot,
}

impl Rig {
    fn new(layout: AudioLayout) -> Rig {
        let lib = tempfile::tempdir().unwrap();
        let disk = tempfile::tempdir().unwrap();
        let store = AudioStore::open(lib.path()).unwrap();
        let root = store
            .add_root(&NewRoot {
                path: disk.path().to_string_lossy().into_owned(),
                managed: true,
                layout,
                ..Default::default()
            })
            .unwrap();
        Rig {
            _lib: lib,
            disk,
            store,
            root,
        }
    }

    fn dir(&self) -> &Path {
        self.disk.path()
    }

    fn add(&self, account: &str, books: &[RemoteBook]) -> Vec<AudiobookId> {
        self.store.sync_remote(0, account, books).unwrap();
        let rows = self.store.list(0).unwrap();
        books
            .iter()
            .map(|b| {
                rows.iter()
                    .find(|r| r.root_id.is_none() && r.asin.as_deref() == Some(b.asin.as_str()))
                    .unwrap()
                    .id
            })
            .collect()
    }

    fn book(&self) -> Book {
        let id = self.add("acc", &[remote(ASIN, "Ego Is the Enemy")])[0];
        self.book_of(id)
    }

    fn book_of(&self, id: AudiobookId) -> Book {
        Book {
            row: self.store.remote_row(0, id).unwrap().unwrap().1,
            thumb: self.store.cover(id).unwrap(),
        }
    }

    fn target(&self) -> Target {
        Target {
            dir: self.dir().to_path_buf(),
            layout: self.root.layout,
            template: template_for(&self.store, &self.root).unwrap(),
        }
    }

    fn run(&self, source: &Fake) -> Result<PathBuf, Stop> {
        run(
            source,
            &self.target(),
            &self.book(),
            &AtomicBool::new(false),
            NOTHING,
        )
    }

    fn scan(&self) {
        scan(
            &self.store,
            self.root.id,
            &LoftyReader,
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap();
    }

    fn work(&self) -> PathBuf {
        self.dir().join(WORK_DIR)
    }
}

fn tree(dir: &Path) -> BTreeSet<String> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            if entry.path().is_dir() {
                walk(&entry.path(), &path, out);
            } else {
                out.insert(path);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(dir, "", &mut out);
    out
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn synthetic() -> aaxc::Built {
    aaxc::build(&aaxc::Spec::default())
}

fn failed(result: Result<PathBuf, Stop>) -> String {
    match result {
        Err(Stop::Failed(message)) => message,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn places_a_title_with_its_sidecars_and_the_next_scan_picks_it_up() {
    let rig = Rig::new(AudioLayout::Libation);
    let built = synthetic();
    let cover = picture(1215);
    let mut fake = Fake::new(built.bytes.clone());
    fake.cover = Some(cover.clone());
    fake.product = Some(product());
    let phases = Mutex::new(Vec::<&str>::new());
    let report = |phase: &'static str, _: u64, _: u64| {
        let mut seen = phases.lock().unwrap();
        if seen.last() != Some(&phase) {
            seen.push(phase);
        }
    };
    let path = run(
        &fake,
        &rig.target(),
        &rig.book(),
        &AtomicBool::new(false),
        &report,
    )
    .unwrap();

    assert_eq!(path, rig.dir().join(FOLDER).join(format!("{STEM}.m4b")));
    let expected: Vec<String> = ["m4b", "jpg", "metadata.json", "pdf"]
        .iter()
        .map(|ext| format!("{FOLDER}/{STEM}.{ext}"))
        .collect();
    assert_eq!(tree(rig.dir()), expected.into_iter().collect());
    assert_eq!(
        *phases.lock().unwrap(),
        ["license", "downloading", "decrypting", "finishing"]
    );
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .count(),
        1
    );

    let bytes = fs::read(&path).unwrap();
    assert_eq!(aaxc::samples(&bytes, b"soun"), built.plain);
    let file = aaxc::open(&path);
    let ilst = file.ilst().unwrap();
    let text = |id: &[u8; 4]| aaxc::fourcc_text(ilst, id).unwrap();
    assert_eq!(text(b"\xa9nam"), "Ego Is the Enemy");
    assert_eq!(text(b"\xa9ART"), "Ryan Holiday");
    assert_eq!(text(b"\xa9nrt"), "Ryan Holiday; Second Voice");
    assert_eq!(text(b"asin"), ASIN);
    assert_eq!(text(b"\xa9gen"), "Self Development, Success");
    let tone = "com.pilabor.tone";
    assert_eq!(
        aaxc::free_text(ilst, tone, "SUBTITLE").unwrap(),
        "A Subtitle"
    );
    assert_eq!(aaxc::free_text(ilst, tone, "SERIES").unwrap(), "Stoic");
    assert_eq!(aaxc::free_text(ilst, tone, "PART").unwrap(), "2");
    assert_eq!(ilst.pictures().unwrap().next().unwrap().data(), cover);
    let written: Vec<(String, u64)> = shelfmark_aax::read_chapters(&path)
        .unwrap()
        .into_iter()
        .map(|c| (c.title, c.start_ms))
        .collect();
    let wanted: Vec<(String, u64)> = chapters()
        .into_iter()
        .map(|c| (c.title, c.start_ms))
        .collect();
    assert_eq!(written, wanted);
    assert_eq!(fs::read(path.with_extension("jpg")).unwrap(), cover);
    assert_eq!(fs::read(path.with_extension("pdf")).unwrap(), fake.pdf);

    let side = fs::read_to_string(path.with_extension("metadata.json")).unwrap();
    let side: Value = serde_json::from_str(&side).unwrap();
    assert_eq!(side["asin"], ASIN);
    assert_eq!(side["authors"][0]["name"], "Ryan Holiday");
    assert_eq!(side["narrators"][1]["name"], "Second Voice");
    assert_eq!(side["series"][0]["sequence"], "2");
    assert_eq!(side["publisher_name"], "Penguin");
    assert_eq!(side["runtime_length_min"], 416);
    assert_eq!(
        side["rating"]["overall_distribution"]["display_average_rating"],
        "4.8"
    );
    assert_eq!(side["ChapterInfo"]["chapters"].as_array().unwrap().len(), 3);
    assert_eq!(side["ChapterInfo"]["runtime_length_ms"], 9300);
    assert_eq!(side["ContentReference"]["acr"], "CR!ONE");
    let all = side.to_string();
    assert!(!all.contains("token=secret") && !all.contains("0123456789abcdef"));

    let age = SystemTime::now().duration_since(fs::metadata(&path).unwrap().modified().unwrap());
    assert!(age.unwrap() >= Duration::from_secs(30));
    rig.scan();
    let rows = rig.store.list(0).unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(
        (row.state, row.root_id),
        (AudioState::Present, Some(rig.root.id))
    );
    assert_eq!(
        (row.title.as_str(), row.asin.as_deref()),
        ("Ego Is the Enemy", Some(ASIN))
    );
    assert_eq!(row.narrators, ["Ryan Holiday", "Second Voice"]);
    assert_eq!(row.series.as_deref(), Some("Stoic"));
    assert!(row.has_cover);
    assert_eq!(rig.store.remote_missing_count(0).unwrap(), 0);
    let detail = rig.store.detail(row.id).unwrap();
    assert_eq!(detail.chapters.len(), 3);
    let kinds: Vec<&str> = detail.files.iter().map(|f| f.kind.as_str()).collect();
    assert_eq!(kinds, ["audio", "cover", "meta", "pdf"]);
}

#[test]
fn the_author_layout_nests_under_the_author() {
    let rig = Rig::new(AudioLayout::AuthorTitle);
    let fake = Fake::new(synthetic().bytes);
    let path = rig.run(&fake).unwrap();
    assert_eq!(
        path,
        rig.dir()
            .join("Ryan Holiday")
            .join("Ego Is the Enemy_ A Subtitle [B01GSIZ5AC]")
            .join(format!("{STEM}.m4b"))
    );
    rig.scan();
    assert_eq!(rig.store.remote_missing_count(0).unwrap(), 0);
    assert_eq!(rig.store.list(0).unwrap()[0].state, AudioState::Present);
}

#[test]
fn a_location_with_its_own_names_gets_downloads_named_that_way() {
    let rig = Rig::new(AudioLayout::Libation);
    let source = "{author}/{series}/{series_index:00} - {title}/{title}";
    let template = Template::parse(source, NameKind::Audiobooks).unwrap();
    rig.store.set_template(Some(&template)).unwrap();
    let on = RootPatch {
        rename: Some(true),
        ..Default::default()
    };
    let root = rig.store.update_root(rig.root.id, &on).unwrap();
    let rig = Rig { root, ..rig };
    let path = rig.run(&Fake::new(synthetic().bytes)).unwrap();
    let dir = "Ryan Holiday/Stoic/02 - Ego Is the Enemy";
    assert_eq!(path, rig.dir().join(dir).join("Ego Is the Enemy.m4b"));
    assert!(path.with_extension("metadata.json").is_file());
    rig.scan();
    let row = rig.store.list(0).unwrap()[0].clone();
    assert_eq!(
        (row.state, row.asin.as_deref()),
        (AudioState::Present, Some(ASIN))
    );
    let check = rename::run(
        &rig.store,
        rig.root.id,
        Pass::Check,
        &LoftyReader,
        &AtomicBool::new(false),
        &|_, _, _| {},
    )
    .unwrap();
    assert!(check.renames.is_empty(), "{check:?}");
}

#[test]
fn an_existing_copy_is_never_overwritten_and_costs_no_request() {
    let rig = Rig::new(AudioLayout::Libation);
    let built = synthetic();
    let first = rig.run(&Fake::new(built.bytes.clone())).unwrap();
    let before = fs::read(&first).unwrap();
    let again = Fake::new(built.bytes.clone());
    let message = failed(rig.run(&again));
    assert!(
        message.contains("already on disk") && message.contains(STEM),
        "{message}"
    );
    assert!(again.calls().is_empty());
    assert_eq!(fs::read(&first).unwrap(), before);

    let other = Rig::new(AudioLayout::Libation);
    let folder = other.dir().join(FOLDER);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("Another name [b01gsiz5ac].MP3"), b"x").unwrap();
    let fake = Fake::new(built.bytes);
    assert!(failed(other.run(&fake)).contains("already on disk"));
    assert!(fake.calls().is_empty());
    let left = format!("{FOLDER}/Another name [b01gsiz5ac].MP3");
    assert_eq!(tree(other.dir()), set(&[left.as_str()]));
}

#[test]
fn a_cut_download_resumes_and_a_changed_licence_starts_over() {
    let built = synthetic();
    let size = built.bytes.len() as u64;
    let rig = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(built.bytes.clone());
    fake.cut.set(Some(1000));
    let message = failed(rig.run(&fake));
    assert!(
        message.contains("stopped before the whole file"),
        "{message}"
    );
    let part = rig.work().join(format!("{ASIN}.aaxc"));
    assert_eq!(len(&part), 1000);
    let note: Value =
        serde_json::from_slice(&fs::read(rig.work().join(format!("{ASIN}.json"))).unwrap())
            .unwrap();
    assert_eq!(
        note,
        json!({"size": size, "acr": "CR!ONE", "version": "24049239", "fileVersion": "9876"})
    );
    assert!(!rig.dir().join(FOLDER).exists());

    let again = Fake::new(built.bytes.clone());
    let path = rig.run(&again).unwrap();
    assert_eq!(
        again
            .calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .collect::<Vec<_>>(),
        ["fetch@1000"]
    );
    assert_eq!(
        aaxc::samples(&fs::read(&path).unwrap(), b"soun"),
        built.plain
    );
    assert_eq!(tree(rig.dir()).len(), 3);

    let other = Rig::new(AudioLayout::Libation);
    let cut = Fake::new(built.bytes.clone());
    cut.cut.set(Some(1000));
    failed(other.run(&cut));
    let changed = Fake::new(built.bytes.clone())
        .licensed(move |_, asin| Ok(license(asin, adrm(), Some(size), "CR!TWO")));
    other.run(&changed).unwrap();
    assert_eq!(
        changed
            .calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .collect::<Vec<_>>(),
        ["fetch@0"]
    );

    let third = Rig::new(AudioLayout::Libation);
    fs::create_dir_all(third.work()).unwrap();
    fs::write(
        third.work().join(format!("{ASIN}.aaxc")),
        vec![0u8; built.bytes.len() + 10],
    )
    .unwrap();
    fs::write(
        third.work().join(format!("{ASIN}.json")),
        json!({"size": size, "acr": "CR!ONE", "version": "24049239", "fileVersion": "9876"})
            .to_string(),
    )
    .unwrap();
    let oversized = Fake::new(built.bytes);
    third.run(&oversized).unwrap();
    assert_eq!(
        oversized
            .calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .collect::<Vec<_>>(),
        ["fetch@0"]
    );
}

#[test]
fn an_unidentifiable_partial_file_is_not_trusted() {
    let built = synthetic();
    let rig = Rig::new(AudioLayout::Libation);
    fs::create_dir_all(rig.work()).unwrap();
    fs::write(
        rig.work().join(format!("{ASIN}.aaxc")),
        b"leftover from who knows what",
    )
    .unwrap();
    let fake = Fake::new(built.bytes.clone());
    rig.run(&fake).unwrap();
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .collect::<Vec<_>>(),
        ["fetch@0"]
    );
}

#[test]
fn an_expired_link_is_renewed_once() {
    let built = synthetic();
    let rig = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(built.bytes.clone());
    fake.expired.set(1);
    rig.run(&fake).unwrap();
    assert_eq!(fake.count("license"), 2);
    assert_eq!(fake.count("fetch"), 2);

    let other = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(built.bytes);
    fake.expired.set(5);
    let message = failed(other.run(&fake));
    assert!(message.contains("expired"), "{message}");
    assert_eq!(fake.count("license"), 2);
    assert!(!other.work().exists());
}

#[test]
fn cancelling_keeps_the_partial_download_for_the_next_try() {
    let built = synthetic();
    let rig = Rig::new(AudioLayout::Libation);
    let flag = Arc::new(AtomicBool::new(false));
    let mut fake = Fake::new(built.bytes.clone());
    fake.cut.set(Some(2000));
    fake.raise = Some(flag.clone());
    assert_eq!(
        run(&fake, &rig.target(), &rig.book(), &flag, NOTHING),
        Err(Stop::Cancelled)
    );
    assert_eq!(len(&rig.work().join(format!("{ASIN}.aaxc"))), 2000);
    assert!(!rig.dir().join(FOLDER).exists());
    assert_eq!(tree(rig.dir()).len(), 2);

    let before = Fake::new(built.bytes.clone());
    let flag = AtomicBool::new(true);
    assert_eq!(
        run(&before, &rig.target(), &rig.book(), &flag, NOTHING),
        Err(Stop::Cancelled)
    );
    assert!(before.calls().is_empty());

    let fake = Fake::new(built.bytes);
    rig.run(&fake).unwrap();
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .collect::<Vec<_>>(),
        ["fetch@2000"]
    );
    assert!(!rig.work().exists());
}

#[test]
fn a_full_disk_is_reported_before_anything_is_downloaded() {
    let rig = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(synthetic().bytes)
        .licensed(|_, asin| Ok(license(asin, adrm(), Some(u64::MAX / 4), "CR!ONE")));
    let message = failed(rig.run(&fake));
    assert!(
        message.starts_with("Not enough free space in "),
        "{message}"
    );
    assert!(
        message.contains("needed") && message.contains("free"),
        "{message}"
    );
    assert_eq!(fake.calls(), ["license"]);
    assert!(tree(rig.dir()).is_empty() && !rig.work().exists());
}

#[test]
fn a_file_that_does_not_unlock_is_discarded_with_a_plain_message() {
    let built = synthetic();
    let rig = Rig::new(AudioLayout::Libation);
    let mut key = aaxc::KEY;
    key[3] ^= 1;
    let size = built.bytes.len() as u64;
    let fake = Fake::new(built.bytes.clone()).licensed(move |_, asin| {
        Ok(license(
            asin,
            Drm::Adrm { key, iv: aaxc::IV },
            Some(size),
            "CR!ONE",
        ))
    });
    let message = failed(rig.run(&fake));
    assert!(
        message.contains("could not unlock") && message.contains("try the download again"),
        "{message}"
    );
    assert!(tree(rig.dir()).is_empty());

    let other = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(b"this is not an mp4 at all, not even close".to_vec());
    let message = failed(other.run(&fake));
    assert!(
        message.contains("could not be read") && message.contains("discarded"),
        "{message}"
    );
    assert!(tree(other.dir()).is_empty());
}

#[test]
fn unprotected_titles_keep_the_mp3_as_delivered() {
    let rig = Rig::new(AudioLayout::Libation);
    let mp3: Vec<u8> = (0..5000).map(|i| (i % 251) as u8).collect();
    let size = mp3.len() as u64;
    let fake = Fake::new(mp3.clone())
        .licensed(move |_, asin| Ok(license(asin, Drm::None, Some(size), "CR!ONE")));
    let phases = Mutex::new(Vec::<&str>::new());
    let report = |phase: &'static str, _: u64, _: u64| {
        let mut seen = phases.lock().unwrap();
        if seen.last() != Some(&phase) {
            seen.push(phase);
        }
    };
    let path = run(
        &fake,
        &rig.target(),
        &rig.book(),
        &AtomicBool::new(false),
        &report,
    )
    .unwrap();
    assert_eq!(path, rig.dir().join(FOLDER).join(format!("{STEM}.mp3")));
    assert_eq!(fs::read(&path).unwrap(), mp3);
    assert_eq!(
        *phases.lock().unwrap(),
        ["license", "downloading", "finishing"]
    );
    let expected: Vec<String> = ["mp3", "metadata.json", "pdf"]
        .iter()
        .map(|ext| format!("{FOLDER}/{STEM}.{ext}"))
        .collect();
    assert_eq!(tree(rig.dir()), expected.into_iter().collect());
    rig.scan();
    let rows = rig.store.list(0).unwrap();
    assert_eq!(
        (rows[0].state, rows[0].asin.as_deref()),
        (AudioState::Present, Some(ASIN))
    );
    assert_eq!(rig.store.detail(rows[0].id).unwrap().chapters.len(), 3);
}

#[test]
fn the_cover_comes_from_the_catalog_then_the_stored_thumbnail() {
    let big = picture(1215);
    let thumb = picture(300);
    let junk = b"<html>not an image</html>".to_vec();
    let cases = [
        (Some(big.clone()), Some(&thumb), Some(&big)),
        (None, Some(&thumb), Some(&thumb)),
        (Some(junk), Some(&thumb), Some(&thumb)),
        (None, None, None),
        (Some(big.clone()), None, Some(&big)),
    ];
    for (online, stored, wanted) in cases {
        let rig = Rig::new(AudioLayout::Libation);
        let id = rig.add("acc", &[remote(ASIN, "Ego Is the Enemy")])[0];
        if let Some(thumb) = stored {
            rig.store.set_cover(id, thumb, "audible", 0).unwrap();
        }
        let mut fake = Fake::new(synthetic().bytes);
        fake.product = Some(product());
        fake.cover = online;
        let path = run(
            &fake,
            &rig.target(),
            &rig.book_of(id),
            &AtomicBool::new(false),
            NOTHING,
        )
        .unwrap();
        let sidecar = fs::read(path.with_extension("jpg")).ok();
        assert_eq!(sidecar.as_ref(), wanted);
        let file = aaxc::open(&path);
        let embedded = file
            .ilst()
            .and_then(|i| i.pictures())
            .and_then(|mut p| p.next().map(|p| p.data().to_vec()));
        assert_eq!(embedded.as_ref(), wanted);
    }
    let rig = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(synthetic().bytes);
    rig.run(&fake).unwrap();
    assert!(fake.calls().iter().all(|c| !c.starts_with("image")));
}

#[test]
fn the_pdf_is_best_effort_and_must_be_a_pdf() {
    let built = synthetic();
    let rig = Rig::new(AudioLayout::Libation);
    let mut fake = Fake::new(built.bytes.clone());
    fake.pdf = b"<html>access denied</html>".to_vec();
    let path = rig.run(&fake).unwrap();
    assert_eq!(fake.count("pdf"), 1);
    assert!(path.exists() && !path.with_extension("pdf").exists());
    assert_eq!(tree(rig.dir()).len(), 2);

    let other = Rig::new(AudioLayout::Libation);
    let size = built.bytes.len() as u64;
    let fake = Fake::new(built.bytes).licensed(move |_, asin| {
        let mut with = license(asin, adrm(), Some(size), "CR!ONE");
        with.pdf_url = None;
        Ok(with)
    });
    let path = other.run(&fake).unwrap();
    assert_eq!(fake.count("pdf"), 0);
    assert!(!path.with_extension("pdf").exists());
}

#[test]
fn audible_problems_are_told_apart() {
    let rig = Rig::new(AudioLayout::Libation);
    let book = rig.book();
    let run_with = |error: fn() -> Error| {
        let fake = Fake::new(Vec::new()).licensed(move |_, _| Err(error()));
        run(
            &fake,
            &rig.target(),
            &book,
            &AtomicBool::new(false),
            NOTHING,
        )
    };
    assert_eq!(
        run_with(|| Error::Throttled("audible is limiting downloads".into())),
        Err(Stop::Throttled("Audible is limiting downloads".into()))
    );
    assert_eq!(
        run_with(|| Error::Account("the sign-in is incomplete".into())),
        Err(Stop::Account("The sign-in is incomplete".into()))
    );
    assert_eq!(run_with(|| Error::Cancelled), Err(Stop::Cancelled));
    assert!(
        matches!(run_with(|| Error::Denied("Audible refused the download.".into())), Err(Stop::Failed(m)) if m == "Audible refused the download.")
    );
    assert!(matches!(
        run_with(|| Error::Unavailable("No file.".into())),
        Err(Stop::Failed(_))
    ));
    assert!(tree(rig.dir()).is_empty());
}

#[test]
fn folder_and_file_names_stay_bounded_and_safe() {
    let row = |title: &str, subtitle: Option<&str>, asin: &str| AudiobookRow {
        title: title.into(),
        subtitle: subtitle.map(Into::into),
        authors: vec!["A".repeat(200)],
        asin: Some(asin.into()),
        ..Default::default()
    };
    let long = "Eine sehr lange Überschrift: ".repeat(20);
    let n = names(
        AudioLayout::AuthorTitle,
        &row(&long, Some("und ein Untertitel"), ASIN),
    )
    .unwrap();
    let (author, rest) = n.dir.split_once('/').unwrap();
    assert!(author.chars().count() <= 60 && rest.chars().count() <= 80 + 13);
    assert!(n.base.chars().count() <= 60 + 13 && n.base.ends_with(&format!("[{ASIN}]")));
    let longest = n.dir.chars().count() + 1 + n.base.chars().count() + ".metadata.json".len();
    assert!(longest <= 245, "{longest}");

    let n = names(AudioLayout::Libation, &row("Dune", Some("Book One"), ASIN)).unwrap();
    assert_eq!(
        (n.dir.as_str(), n.base.as_str()),
        ("Dune [B01GSIZ5AC]", "Dune_ Book One [B01GSIZ5AC]")
    );
    let n = names(
        AudioLayout::Libation,
        &row("Dune: Book One", Some("Book One"), ASIN),
    )
    .unwrap();
    assert_eq!(n.base, "Dune_ Book One [B01GSIZ5AC]");
    let n = names(AudioLayout::Libation, &row("CON", None, ASIN)).unwrap();
    assert_eq!(n.base, "_CON [B01GSIZ5AC]");
    let n = names(
        AudioLayout::AuthorTitle,
        &AudiobookRow {
            asin: Some(ASIN.into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (n.dir.as_str(), n.base.as_str()),
        ("Unknown/Untitled [B01GSIZ5AC]", "Untitled [B01GSIZ5AC]")
    );
    for bad in ["../x", "a/b", "", "B01 GSIZ5AC", "ÄÖÜ"] {
        assert!(
            names(AudioLayout::Libation, &row("Dune", None, bad)).is_err(),
            "{bad}"
        );
    }
    assert!(names(AudioLayout::Libation, &AudiobookRow::default()).is_err());
}

#[test]
fn the_sidecar_fills_what_the_catalog_lacks_and_keeps_what_it_has() {
    let rig = Rig::new(AudioLayout::Libation);
    let row = rig.book().row;
    let lic = license(ASIN, adrm(), Some(1), "CR!ONE");
    let bare = sidecar(&row, None, &lic);
    assert_eq!(bare["title"], "Ego Is the Enemy");
    assert_eq!(bare["authors"], json!([{"name": "Ryan Holiday"}]));
    assert_eq!(bare["series"], json!([{"title": "Stoic", "sequence": "2"}]));
    assert_eq!(bare["publisher_summary"], "<p>Text</p>");
    assert_eq!(bare["release_date"], "2016-06-14");
    assert_eq!(bare["ChapterInfo"]["chapters"][1]["title"], "Chapter 1");

    let mut partial = product();
    partial.json["title"] = "Catalog Title".into();
    partial.json["authors"] = json!([]);
    partial.json["language"] = "".into();
    let merged = sidecar(&row, Some(&partial), &lic);
    assert_eq!(merged["title"], "Catalog Title");
    assert_eq!(merged["authors"], json!([{"name": "Ryan Holiday"}]));
    assert_eq!(merged["language"], "english");
    assert_eq!(merged["rating"], partial.json["rating"]);

    let mut flat = license(ASIN, adrm(), Some(1), "CR!ONE");
    flat.metadata = json!({});
    let synthesized = sidecar(&row, None, &flat);
    assert_eq!(
        synthesized["ChapterInfo"]["chapters"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        synthesized["ChapterInfo"]["chapters"][2]["start_offset_ms"],
        6000
    );
    assert!(synthesized.get("ContentReference").is_none());

    let mut half = row.clone();
    half.series_index = Some(2.5);
    assert_eq!(sidecar(&half, None, &lic)["series"][0]["sequence"], "2.5");
}

#[test]
fn sizes_and_space_are_worked_out_plainly() {
    assert_eq!(human(10), "1 KB");
    assert_eq!(human(300 << 20), "300 MB");
    assert_eq!(human(3 << 29), "1.5 GB");
    assert_eq!(space_needed(Some(1000), 0), 2000 + SPACE_MARGIN);
    assert_eq!(space_needed(Some(1000), 400), 1600 + SPACE_MARGIN);
    assert_eq!(space_needed(Some(1000), 5000), 1000 + SPACE_MARGIN);
    assert_eq!(space_needed(None, 7), SPACE_MARGIN);
    assert_eq!(
        account_key("audible:0123456789abcdef:B01GSIZ5AC"),
        Some("0123456789abcdef")
    );
    assert_eq!(account_key("Dune/Dune"), None);
}

#[test]
fn only_one_download_runs_at_a_time() {
    let flag = Arc::new(AtomicBool::new(false));
    let first = Busy::take(&flag).unwrap();
    assert!(Busy::take(&flag).is_none());
    drop(first);
    assert!(Busy::take(&flag).is_some());
}

fn people() -> Vec<Account> {
    let one = |id: &str| {
        json!({"AccountId": id, "AccountName": id, "IdentityTokens": {
            "LocaleName": "us", "AdpToken": {"Value": "t"}, "PrivateKey": {"Value": "k"}}})
    };
    parse_libation(&json!({"Accounts": [one("one"), one("two")]}).to_string()).unwrap()
}

fn disk_book(rig: &Rig, asin: &str, title: &str) -> AudiobookId {
    let book = ScannedBook {
        key: format!("{title}/{title}"),
        title: title.into(),
        asin: Some(asin.into()),
        format: "M4B".into(),
        meta_source: "tags".into(),
        added: "2020-01-01T00:00:00Z".into(),
        modified: "2020-01-01T00:00:00Z".into(),
        files: vec![ScannedFile {
            rel_path: format!("{title}/{title}.m4b"),
            kind: "audio".into(),
            size: 10,
            ..Default::default()
        }],
        ..Default::default()
    };
    rig.store.upsert_books(rig.root.id, 1, &[book]).unwrap()[0]
}

fn batch(rig: &Rig, ids: &[AudiobookId], fake: &Fake, cancel: &AtomicBool) -> Summary {
    run_batch(
        &rig.store,
        0,
        &rig.root,
        ids,
        &people(),
        &|_| fake,
        cancel,
        &|_| {},
    )
}

fn titles(n: usize) -> Vec<RemoteBook> {
    ["Alpha", "Bravo", "Charlie"][..n]
        .iter()
        .enumerate()
        .map(|(i, t)| remote(&format!("B00000000{}", i + 1), t))
        .collect()
}

#[test]
fn ids_that_cannot_be_downloaded_fail_one_by_one() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let gone = rig.add("ffffffffffffffff", &[remote("B0000000GO", "Orphan")])[0];
    let mine = rig.add(&accounts[0].key, &[remote(ASIN, "Ego Is the Enemy")])[0];
    let disk = disk_book(&rig, "B000000009", "Dune");
    let fake = Fake::new(synthetic().bytes);
    let summary = batch(
        &rig,
        &[disk, 9999, gone, mine],
        &fake,
        &AtomicBool::new(false),
    );
    assert_eq!(summary.done, 1);
    assert!(!summary.cancelled && !summary.throttled);
    let found: Vec<(i64, &str)> = summary
        .failed
        .iter()
        .map(|f| (f.audiobook_id, f.title.as_str()))
        .collect();
    assert_eq!(
        found,
        [(disk, "Dune"), (9999, "Audiobook 9999"), (gone, "Orphan")]
    );
    assert!(summary.failed[0].message.contains("not an Audible title"));
    assert!(
        summary.failed[2]
            .message
            .contains("no longer in the imported Libation sign-in")
    );
    assert_eq!(fake.count("license"), 1);
    assert_eq!(rig.store.remote_missing_count(0).unwrap(), 1);
    let json = serde_json::to_value(&summary).unwrap();
    assert_eq!(json["done"], 1);
    assert_eq!(json["cancelled"], false);
    assert_eq!(json["throttled"], false);
    assert_eq!(
        json["failed"][1],
        json!({"audiobookId": 9999, "title": "Audiobook 9999", "message": summary.failed[1].message})
    );
}

#[test]
fn titles_already_in_the_library_are_skipped() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let id = rig.add(&accounts[0].key, &[remote("B000000009", "Dune")])[0];
    disk_book(&rig, "B000000009", "Dune");
    let fake = Fake::new(synthetic().bytes);
    let summary = batch(&rig, &[id], &fake, &AtomicBool::new(false));
    assert_eq!(summary.done, 0);
    assert!(
        summary.failed[0]
            .message
            .contains("already in your audiobook library")
    );
    assert!(fake.calls().is_empty());
}

fn registered(id: &str, current: bool) -> Value {
    let (device, serial) = if current {
        ("A10KISP2GWF0E4", "0123456789abcdef0123")
    } else {
        ("A2CZJZGLK2JJVM", "0123456789ABCDEF0123456789ABCDEF01234567")
    };
    json!({"AccountId": id, "AccountName": id, "IdentityTokens": {
        "LocaleName": "germany", "AdpToken": {"Value": "t"}, "PrivateKey": {"Value": "k"},
        "DeviceType": device, "DeviceSerialNumber": serial, "AmazonAccountId": id}})
}

fn used_for(old: Value, new: Value, pick: usize) -> (String, Vec<Account>) {
    let accounts = parse_libation(&json!({"Accounts": [old, new]}).to_string()).unwrap();
    let rig = Rig::new(AudioLayout::Libation);
    for account in &accounts {
        rig.add(&account.key, &[remote("B000000009", "Dune")]);
    }
    let id_of = |account: &Account| {
        rig.store
            .list(0)
            .unwrap()
            .iter()
            .find(|r| {
                rig.store
                    .remote_row(0, r.id)
                    .unwrap()
                    .is_some_and(|(key, _)| key.contains(&account.key))
            })
            .unwrap()
            .id
    };
    let ids = [id_of(&accounts[0]), id_of(&accounts[1])];
    let used = RefCell::new(Vec::new());
    let fake = Fake::new(synthetic().bytes);
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &[ids[pick]],
        &accounts,
        &|account| {
            used.borrow_mut().push(account.key.clone());
            &fake
        },
        &AtomicBool::new(false),
        &|_| {},
    );
    assert_eq!(summary.done, 1, "{:?}", summary.failed);
    let used = used.into_inner();
    assert_eq!(used.len(), 1);
    (used[0].clone(), accounts)
}

#[test]
fn a_title_owned_by_several_accounts_downloads_with_the_current_registration() {
    let (used, accounts) = used_for(registered("old", false), registered("new", true), 0);
    assert_eq!(
        used, accounts[1].key,
        "the old tile downloads through the new account"
    );

    let (used, accounts) = used_for(registered("old", false), registered("new", true), 1);
    assert_eq!(used, accounts[1].key);

    let (used, accounts) = used_for(registered("first", true), registered("second", true), 1);
    assert_eq!(
        used, accounts[1].key,
        "a current account keeps its own tile"
    );

    let (used, accounts) = used_for(registered("old", false), registered("older", false), 1);
    assert_eq!(
        used, accounts[1].key,
        "without a current account the tile decides"
    );

    let mut broken = registered("broken", true);
    broken["IdentityTokens"]["LocaleName"] = json!("mars");
    let (used, accounts) = used_for(registered("old", false), broken, 0);
    assert_eq!(
        used, accounts[0].key,
        "an account with a problem is not preferred"
    );
}

#[test]
fn throttling_stops_the_batch_and_lists_what_was_left() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let ids = rig.add(&accounts[0].key, &titles(3));
    let size = synthetic().bytes.len() as u64;
    let fake = Fake::new(synthetic().bytes).licensed(move |_, asin| {
        if asin == "B000000002" {
            Err(Error::Throttled(
                "Audible is limiting downloads for this account right now.".into(),
            ))
        } else {
            Ok(license(asin, adrm(), Some(size), "CR!ONE"))
        }
    });
    let summary = batch(&rig, &ids, &fake, &AtomicBool::new(false));
    assert_eq!(
        (summary.done, summary.throttled, summary.cancelled),
        (1, true, false)
    );
    let found: Vec<(&str, &str)> = summary
        .failed
        .iter()
        .map(|f| (f.title.as_str(), f.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "Bravo",
                "Audible is limiting downloads for this account right now."
            ),
            ("Charlie", SKIPPED),
        ]
    );
    assert_eq!(fake.count("license"), 2);
    assert_eq!(rig.store.remote_missing_count(0).unwrap(), 2);
}

#[test]
fn an_account_problem_spares_the_rest_of_that_account() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let mut ids = rig.add(&accounts[0].key, &titles(2));
    ids.extend(rig.add(&accounts[1].key, &[remote("B000000003", "Charlie")]));
    let size = synthetic().bytes.len() as u64;
    let fake = Fake::new(synthetic().bytes).licensed(move |_, asin| {
        if asin == "B000000003" {
            Ok(license(asin, adrm(), Some(size), "CR!ONE"))
        } else {
            Err(Error::Account(
                "the sign-in is incomplete, sign in again in Libation".into(),
            ))
        }
    });
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &AtomicBool::new(false),
        &|_| {},
    );
    assert_eq!(summary.done, 1);
    let found: Vec<(&str, &str)> = summary
        .failed
        .iter()
        .map(|f| (f.title.as_str(), f.message.as_str()))
        .collect();
    let message = "The sign-in is incomplete, sign in again in Libation";
    assert_eq!(found, [("Alpha", message), ("Bravo", message)]);
    assert_eq!(fake.count("license"), 2);
    assert!(!summary.throttled);
}

#[test]
fn cancelling_reports_what_finished() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let ids = rig.add(&accounts[0].key, &titles(3));
    let fake = Fake::new(synthetic().bytes);
    let cancel = AtomicBool::new(false);
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &cancel,
        &|p| {
            if p.item == 2 && p.phase == "license" {
                cancel.store(true, Ordering::SeqCst);
            }
        },
    );
    assert_eq!((summary.done, summary.cancelled), (1, true));
    assert!(summary.failed.is_empty());
    assert_eq!(fake.count("license"), 2);
    assert_eq!(rig.store.remote_missing_count(0).unwrap(), 2);
    let End::Done(result) = outcome(summary) else {
        panic!("expected Done")
    };
    assert_eq!((result.done, result.cancelled), (1, true));
    assert!(rig.work().join("B000000002.aaxc").exists());

    let rig = Rig::new(AudioLayout::Libation);
    let ids = rig.add(&accounts[0].key, &titles(2));
    let fake = Fake::new(synthetic().bytes);
    let cancel = AtomicBool::new(false);
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &cancel,
        &|p| {
            if p.item == 1 && p.phase == "downloading" {
                cancel.store(true, Ordering::SeqCst);
            }
        },
    );
    assert_eq!((summary.done, summary.cancelled), (0, true));
    assert!(matches!(outcome(summary), End::Cancelled));
    assert!(matches!(outcome(Summary::default()), End::Done(_)));
}

#[test]
fn progress_is_numbered_and_names_the_title() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let ids = rig.add(&accounts[0].key, &titles(2));
    let fake = Fake::new(synthetic().bytes);
    let seen = Mutex::new(Vec::<(u32, u32, &'static str, String)>::new());
    run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &AtomicBool::new(false),
        &|p| {
            let mut seen = seen.lock().unwrap();
            let entry = (p.item, p.items, p.phase, p.title.to_string());
            if seen.last() != Some(&entry) {
                seen.push(entry);
            }
        },
    );
    let seen = seen.into_inner().unwrap();
    let steps = |item: u32, title: &str| -> Vec<(u32, u32, &'static str, String)> {
        ["license", "downloading", "decrypting", "finishing"]
            .iter()
            .map(|phase| (item, 2, *phase, title.to_string()))
            .collect()
    };
    let mut expected = steps(1, "Alpha");
    expected.extend(steps(2, "Bravo"));
    assert_eq!(seen, expected);
}

#[test]
fn download_folders_are_the_enabled_ones_that_accept_files() {
    let lib = tempfile::tempdir().unwrap();
    let store = AudioStore::open(lib.path()).unwrap();
    assert_eq!(
        target(&store).unwrap(),
        DownloadTarget {
            root_id: None,
            path: None,
            choices: vec![]
        }
    );
    let add = |path: &str, managed: bool, label: Option<&str>| {
        store
            .add_root(&NewRoot {
                path: path.into(),
                managed,
                label: label.map(Into::into),
                ..Default::default()
            })
            .unwrap()
            .id
    };
    let plain = add("/music/plain", false, None);
    let main = add("/music/main", true, Some("Main shelf"));
    let off = add("/music/off", true, None);
    let spare = add("/music/spare", true, None);
    store
        .update_root(
            off,
            &shelfmark_audio::RootPatch {
                enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    let found = target(&store).unwrap();
    assert_eq!(
        (found.root_id, found.path.as_deref()),
        (Some(main), Some("/music/main"))
    );
    let choices: Vec<(i64, &str, &str)> = found
        .choices
        .iter()
        .map(|c| (c.root_id, c.label.as_str(), c.path.as_str()))
        .collect();
    assert_eq!(
        choices,
        [
            (main, "Main shelf", "/music/main"),
            (spare, "spare", "/music/spare")
        ]
    );

    let found = set_target(&store, spare).unwrap();
    assert_eq!(
        (found.root_id, found.path.as_deref()),
        (Some(spare), Some("/music/spare"))
    );
    assert_eq!(chosen_root(&store).unwrap().unwrap().id, spare);
    for bad in [plain, off, 999] {
        let message = set_target(&store, bad).unwrap_err();
        assert!(
            message.contains("Shelfmark may add files here"),
            "{message}"
        );
    }
    assert_eq!(target(&store).unwrap().root_id, Some(spare));

    store
        .update_root(
            spare,
            &shelfmark_audio::RootPatch {
                managed: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(target(&store).unwrap().root_id, Some(main));
    store.remove_root(main).unwrap();
    assert_eq!(target(&store).unwrap().root_id, None);
    assert_eq!(
        NO_FOLDER,
        "No download folder: turn on \"Shelfmark may add files here\" for an audiobook location in Settings."
    );
    let json = serde_json::to_value(target(&store).unwrap()).unwrap();
    assert_eq!(json, json!({"rootId": null, "path": null, "choices": []}));
}

fn names_in(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn the_encrypted_download_is_deleted_as_soon_as_it_is_unlocked() {
    let rig = Rig::new(AudioLayout::Libation);
    let fake = Fake::new(synthetic().bytes);
    let work = rig.work();
    let during = Mutex::new(None);
    let report = |phase: &'static str, _: u64, _: u64| {
        if phase == "finishing" {
            *during.lock().unwrap() = Some(names_in(&work));
        }
    };
    run(
        &fake,
        &rig.target(),
        &rig.book(),
        &AtomicBool::new(false),
        &report,
    )
    .unwrap();
    assert_eq!(
        during.into_inner().unwrap(),
        Some(set(&[&format!("{ASIN}.m4b")]))
    );
    assert!(!rig.work().exists());
}

#[test]
fn a_failure_after_unlocking_starts_the_next_try_from_scratch() {
    let built = synthetic();
    let rig = Rig::new(AudioLayout::Libation);
    let flag = Arc::new(AtomicBool::new(false));
    let fake = Fake::new(built.bytes.clone());
    let raise = flag.clone();
    let report = move |phase: &'static str, _: u64, _: u64| {
        if phase == "finishing" {
            raise.store(true, Ordering::SeqCst);
        }
    };
    assert_eq!(
        run(&fake, &rig.target(), &rig.book(), &flag, &report),
        Err(Stop::Cancelled)
    );
    assert!(!rig.work().exists());
    assert!(!rig.dir().join(FOLDER).exists());

    let again = Fake::new(built.bytes);
    rig.run(&again).unwrap();
    assert_eq!(
        again
            .calls()
            .iter()
            .filter(|c| c.starts_with("fetch"))
            .collect::<Vec<_>>(),
        ["fetch@0"]
    );
}

#[test]
fn tidy_removes_the_hidden_temporary_files_of_the_title_only() {
    let rig = Rig::new(AudioLayout::Libation);
    let work = rig.work();
    fs::create_dir_all(&work).unwrap();
    let files = [
        format!("{ASIN}.aaxc"),
        format!("{ASIN}.json"),
        format!("{ASIN}.m4b"),
        format!(".{ASIN}.m4b.tmp"),
        format!(".{ASIN}.tmp"),
        ".B000000002.m4b.tmp".to_string(),
        "B000000002.aaxc".to_string(),
    ];
    let fill = || {
        files
            .iter()
            .for_each(|f| fs::write(work.join(f), b"x").unwrap())
    };
    fill();
    tidy(&work, ASIN, false);
    assert_eq!(
        names_in(&work),
        set(&[".B000000002.m4b.tmp", "B000000002.aaxc"])
    );

    fs::remove_dir_all(&work).unwrap();
    fs::create_dir_all(&work).unwrap();
    fill();
    tidy(&work, ASIN, true);
    assert_eq!(
        names_in(&work),
        set(&[
            &format!("{ASIN}.aaxc"),
            &format!("{ASIN}.json"),
            ".B000000002.m4b.tmp",
            "B000000002.aaxc"
        ])
    );

    let alone = rig.dir().join("alone");
    fs::create_dir_all(&alone).unwrap();
    fs::write(alone.join(format!(".{ASIN}.m4b.tmp")), b"x").unwrap();
    tidy(&alone, ASIN, true);
    assert!(!alone.exists());
}

struct Parts {
    audio: PathBuf,
    extras: Vec<(PathBuf, String)>,
}

fn parts(rig: &Rig) -> Parts {
    let work = rig.work();
    fs::create_dir_all(&work).unwrap();
    let audio = work.join(format!("{ASIN}.m4b"));
    fs::write(&audio, b"audio").unwrap();
    let cover = work.join(format!("{ASIN}.jpg"));
    fs::write(&cover, b"new cover").unwrap();
    let meta = work.join(format!("{ASIN}.metadata.json"));
    fs::write(&meta, b"new meta").unwrap();
    Parts {
        audio,
        extras: vec![
            (cover, "Book.jpg".into()),
            (meta, "Book.metadata.json".into()),
        ],
    }
}

#[test]
fn placing_never_replaces_a_sidecar_the_user_already_has() {
    let rig = Rig::new(AudioLayout::Libation);
    let dir = rig.dir().join("Book");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Book.jpg"), b"my own cover").unwrap();
    let parts = parts(&rig);
    let dest = place(&parts.audio, "Book.m4b", &parts.extras, &dir).unwrap();
    assert_eq!(fs::read(dir.join("Book.jpg")).unwrap(), b"my own cover");
    assert_eq!(
        fs::read(dir.join("Book.metadata.json")).unwrap(),
        b"new meta"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"audio");
    assert!(!parts.audio.exists());
}

#[test]
fn a_failed_placement_removes_only_what_it_created() {
    let rig = Rig::new(AudioLayout::Libation);
    let dir = rig.dir().join("Book");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Book.jpg"), b"my own cover").unwrap();
    let parts = parts(&rig);
    fs::remove_file(&parts.audio).unwrap();
    assert!(matches!(
        place(&parts.audio, "Book.m4b", &parts.extras, &dir),
        Err(Stop::Failed(_))
    ));
    assert_eq!(names_in(&dir), set(&["Book.jpg"]));
    assert_eq!(fs::read(dir.join("Book.jpg")).unwrap(), b"my own cover");

    let fresh = rig.dir().join("Fresh");
    assert!(place(&parts.audio, "Book.m4b", &parts.extras, &fresh).is_err());
    assert!(!fresh.exists());

    fs::write(&parts.audio, b"audio").unwrap();
    fs::write(dir.join("Book.m4b"), b"already here").unwrap();
    assert!(place(&parts.audio, "Book.m4b", &parts.extras, &dir).is_err());
    assert_eq!(names_in(&dir), set(&["Book.jpg", "Book.m4b"]));
    assert_eq!(fs::read(dir.join("Book.m4b")).unwrap(), b"already here");
}

#[cfg(unix)]
#[test]
fn a_title_whose_timestamp_could_not_be_settled_is_still_indexed() {
    let rig = Rig::new(AudioLayout::Libation);
    let ids = rig.add(&people()[0].key, &[remote(ASIN, "Ego Is the Enemy")]);
    let mp3: Vec<u8> = (0..5000).map(|i| (i % 251) as u8).collect();
    let size = mp3.len() as u64;
    let mut fake =
        Fake::new(mp3).licensed(move |_, asin| Ok(license(asin, Drm::None, Some(size), "CR!ONE")));
    fake.readonly = true;
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &people(),
        &|_| &fake,
        &AtomicBool::new(false),
        &|_| {},
    );
    assert_eq!((summary.done, summary.failed.len()), (1, 0), "{summary:?}");
    let path = rig.dir().join(FOLDER).join(format!("{STEM}.mp3"));
    assert!(path.exists());
    assert_eq!(indexed(&rig), 1);
}

#[test]
fn a_huge_announced_size_does_not_overflow_the_space_check() {
    assert_eq!(space_needed(Some(u64::MAX), 0), u64::MAX);
    assert!(space_needed(Some(u64::MAX - 5), 3) > u64::MAX / 2);
}

#[test]
fn the_batch_is_indexed_once_at_the_end() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let ids = rig.add(&accounts[0].key, &titles(2));
    let fake = Fake::new(synthetic().bytes);
    let early = Mutex::new(None);
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &AtomicBool::new(false),
        &|p| {
            if p.item == 2 && p.phase == "license" {
                *early.lock().unwrap() = Some(indexed(&rig));
            }
        },
    );
    assert_eq!(summary.done, 2);
    assert_eq!(early.into_inner().unwrap(), Some(0));
    assert_eq!(indexed(&rig), 2);
}

#[test]
fn cancelling_the_final_scan_keeps_the_download_a_success() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let ids = rig.add(&accounts[0].key, &titles(1));
    let fake = Fake::new(synthetic().bytes);
    let cancel = AtomicBool::new(false);
    let scanning = Mutex::new(Vec::<&'static str>::new());
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &cancel,
        &|p| {
            if !placed(&rig).is_empty() {
                scanning.lock().unwrap().push(p.phase);
                cancel.store(true, Ordering::SeqCst);
            }
        },
    );
    assert_eq!((summary.done, summary.failed.len()), (1, 0));
    assert!(!scanning.into_inner().unwrap().is_empty());
    assert_eq!(placed(&rig).len(), 3);
    assert_eq!(indexed(&rig), 0);
    assert!(matches!(outcome(summary), End::Done(_)));
}

fn placed(rig: &Rig) -> Vec<String> {
    tree(rig.dir())
        .into_iter()
        .filter(|f| !f.starts_with(WORK_DIR))
        .collect()
}

fn indexed(rig: &Rig) -> usize {
    rig.store
        .list(0)
        .unwrap()
        .iter()
        .filter(|r| r.root_id.is_some() && r.state == AudioState::Present)
        .count()
}

#[test]
fn the_final_scan_reports_progress_as_finishing() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let ids = rig.add(&accounts[0].key, &titles(1));
    let fake = Fake::new(synthetic().bytes);
    let events = Mutex::new(Vec::<(&'static str, u32, u32, bool)>::new());
    run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &AtomicBool::new(false),
        &|p| {
            let on_disk = !placed(&rig).is_empty();
            events
                .lock()
                .unwrap()
                .push((p.phase, p.item, p.items, on_disk));
        },
    );
    let events = events.into_inner().unwrap();
    let phases: BTreeSet<&str> = events.iter().map(|e| e.0).collect();
    assert_eq!(
        phases,
        set(&["license", "downloading", "decrypting", "finishing"])
            .iter()
            .map(String::as_str)
            .collect()
    );
    let after: Vec<_> = events.iter().filter(|e| e.3).collect();
    assert!(after.len() >= 2, "{events:?}");
    assert!(
        after.iter().all(|e| *e == &("finishing", 1, 1, true)),
        "{after:?}"
    );
}

#[test]
fn a_throttled_account_only_holds_back_its_own_titles() {
    let rig = Rig::new(AudioLayout::Libation);
    let accounts = people();
    let first = rig.add(
        &accounts[0].key,
        &[
            remote("B000000001", "Alpha"),
            remote("B000000003", "Charlie"),
        ],
    );
    let second = rig.add(
        &accounts[1].key,
        &[remote("B000000002", "Bravo"), remote("B000000004", "Delta")],
    );
    let ids = [first[0], second[0], first[1], second[1]];
    let size = synthetic().bytes.len() as u64;
    let fake = Fake::new(synthetic().bytes).licensed(move |_, asin| {
        if asin == "B000000001" {
            Err(Error::Throttled(
                "Audible is limiting downloads for this account right now.".into(),
            ))
        } else {
            Ok(license(asin, adrm(), Some(size), "CR!ONE"))
        }
    });
    let summary = run_batch(
        &rig.store,
        0,
        &rig.root,
        &ids,
        &accounts,
        &|_| &fake,
        &AtomicBool::new(false),
        &|_| {},
    );
    assert_eq!(
        (summary.done, summary.throttled, summary.cancelled),
        (2, true, false)
    );
    let found: Vec<(&str, &str)> = summary
        .failed
        .iter()
        .map(|f| (f.title.as_str(), f.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "Alpha",
                "Audible is limiting downloads for this account right now."
            ),
            ("Charlie", SKIPPED),
        ]
    );
    assert_eq!(fake.count("license"), 3);
    assert_eq!(indexed(&rig), 2);
}

#[test]
fn blocking_audible_calls_give_up_at_once_when_cancelled() {
    let account = people().remove(0);
    let cancel = AtomicBool::new(true);
    let pace = Pace::default();
    let live = Live::new(&account, &cancel, &pace);
    let started = Instant::now();
    assert!(matches!(live.license(ASIN), Err(Error::Cancelled)));
    assert!(live.product(ASIN).is_none());
    assert!(live.image("https://127.0.0.1:9/cover.jpg").is_none());
    assert!(started.elapsed() < Duration::from_secs(1));
}

fn assert_sync<T: Sync>() {}

#[test]
fn the_pause_between_audible_requests_is_shared_and_cancellable() {
    assert_sync::<Pace>();
    assert_sync::<crate::state::AppState>();
    let pace = Pace::new(Duration::from_millis(300));
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    pace.wait(&cancel).unwrap();
    assert!(started.elapsed() < Duration::from_millis(100));

    std::thread::scope(|scope| scope.spawn(|| pace.mark()).join().unwrap());
    let marked = Instant::now();
    pace.wait(&cancel).unwrap();
    assert!(
        marked.elapsed() >= Duration::from_millis(250),
        "{:?}",
        marked.elapsed()
    );
    let again = Instant::now();
    pace.wait(&cancel).unwrap();
    assert!(again.elapsed() < Duration::from_millis(100));

    let slow = Pace::new(Duration::from_secs(30));
    slow.mark();
    let stop = AtomicBool::new(false);
    let started = Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(150));
            stop.store(true, Ordering::SeqCst);
        });
        assert!(matches!(slow.wait(&stop), Err(Error::Cancelled)));
    });
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn moving_a_file_is_retried_a_few_times() {
    let calls = Cell::new(0);
    let flaky = |fail: u32| {
        calls.set(0);
        retried(Duration::from_millis(1), || {
            calls.set(calls.get() + 1);
            if calls.get() <= fail {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                Ok(calls.get())
            }
        })
    };
    assert_eq!(flaky(0).unwrap(), 1);
    assert_eq!(flaky(2).unwrap(), 3);
    assert_eq!(
        flaky(99).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(calls.get(), MOVE_TRIES);
    calls.set(0);
    let missing = retried(Duration::from_millis(1), || -> std::io::Result<()> {
        calls.set(calls.get() + 1);
        Err(std::io::ErrorKind::NotFound.into())
    });
    assert!(missing.is_err());
    assert_eq!(calls.get(), 1);
}
