use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use shelfmark_reader::{Area, Book, Margins, Page, Place, Reader, Result, Screen, Settings};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const XHTML: &str = "application/xhtml+xml";
pub type Files = Vec<(String, Vec<u8>)>;
pub type Color = [u8; 4];

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

pub fn settings() -> Settings {
    Settings {
        font_size: 16.0,
        margins: Margins {
            top: 20.0,
            right: 20.0,
            bottom: 20.0,
            left: 20.0,
        },
        ..Default::default()
    }
}

pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        let method = match bytes.len() {
            200..100_000 => CompressionMethod::Deflated,
            _ => CompressionMethod::Stored,
        };
        zip.start_file(name, SimpleFileOptions::default().compression_method(method))
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub fn w3c_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/epub-tests")
}

pub fn w3c_files(name: &str) -> Files {
    fn add(folder: &Path, prefix: &str, files: &mut Files) {
        let mut entries: Vec<_> = std::fs::read_dir(folder)
            .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
            if entry.path().is_dir() {
                add(&entry.path(), &format!("{name}/"), files);
            } else {
                files.push((name, std::fs::read(entry.path()).unwrap()));
            }
        }
    }
    let mut files = Vec::new();
    add(&w3c_folder().join("tests").join(name), "", &mut files);
    files.sort_by_key(|(name, _)| name != "mimetype");
    files
}

pub fn html(body: &str) -> String {
    page("", body)
}

pub fn page(head: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en"><head><title>t</title>{head}</head><body>{body}</body></html>"#
    )
}

pub fn picture(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
    let [r, g, b] = color;
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba([r, g, b, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

#[derive(Clone)]
pub struct Epub {
    pub package: String,
    pub metadata: String,
    pub manifest: String,
    pub spine: String,
    pub after: String,
    pub files: Files,
}

impl Epub {
    pub fn new() -> Self {
        Self {
            package: r#"version="3.0""#.into(),
            metadata: String::new(),
            manifest: String::new(),
            spine: "<spine>".into(),
            after: String::new(),
            files: Vec::new(),
        }
    }

    pub fn single(body: &str) -> Self {
        Self::new().chapter("a", &html(body))
    }

    pub fn styled(css: &str, body: &str) -> Self {
        Self::new().chapter("a", &page(&format!("<style>{css}</style>"), body))
    }

    pub fn package(mut self, attributes: &str) -> Self {
        self.package = attributes.into();
        self
    }

    pub fn metadata(mut self, metadata: &str) -> Self {
        self.metadata += metadata;
        self
    }

    pub fn file(mut self, name: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.files.push((name.into(), bytes.into()));
        self
    }

    pub fn item(mut self, id: &str, attributes: &str) -> Self {
        self.manifest += &format!(r#"<item id="{id}" {attributes}/>"#);
        self
    }

    pub fn itemref(mut self, id: &str, attributes: &str) -> Self {
        self.spine += &format!(r#"<itemref idref="{id}" {attributes}/>"#);
        self
    }

    pub fn resource(self, name: &str, media_type: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.item(name, &format!(r#"href="{name}" media-type="{media_type}""#))
            .file(&format!("OPS/{name}"), bytes)
    }

    pub fn chapter(self, id: &str, markup: &str) -> Self {
        self.item(id, &format!(r#"href="{id}.xhtml" media-type="{XHTML}""#))
            .itemref(id, "")
            .file(&format!("OPS/{id}.xhtml"), markup)
    }

    pub fn nav(self, body: &str) -> Self {
        self.item(
            "nav",
            &format!(r#"href="nav.xhtml" properties="nav" media-type="{XHTML}""#),
        )
        .file("OPS/nav.xhtml", html(body))
    }

    pub fn files(&self) -> Files {
        let package = format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" unique-identifier="id" {}>
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:x</dc:identifier><dc:title>Book</dc:title><dc:language>en</dc:language>{}</metadata>
<manifest>{}</manifest>{}</spine>{}</package>"#,
            self.package, self.metadata, self.manifest, self.spine, self.after
        );
        let mut files = vec![
            ("mimetype".into(), b"application/epub+zip".to_vec()),
            ("META-INF/container.xml".into(), CONTAINER.into()),
            ("OPS/book.opf".into(), package.into_bytes()),
        ];
        for (name, bytes) in &self.files {
            files.retain(|(other, _)| other != name);
            files.push((name.clone(), bytes.clone()));
        }
        files
    }

    pub fn zip(&self) -> Vec<u8> {
        zip(&self.files())
    }

    pub fn open(&self) -> Result<Arc<Book>> {
        Book::from_bytes(self.zip())
    }

    pub fn book(&self) -> Arc<Book> {
        self.open().expect("the book opens")
    }

    pub fn view(&self) -> View {
        View::new(self.book())
    }
}

pub struct View {
    pub reader: Reader,
    pub size: (u32, u32),
}

impl View {
    pub fn new(book: Arc<Book>) -> Self {
        Self::on(book, 400, 700)
    }

    pub fn on(book: Arc<Book>, width: u32, height: u32) -> Self {
        Self {
            reader: Reader::new(
                book,
                Screen {
                    width,
                    height,
                    density: 1.0,
                },
                settings(),
            ),
            size: (width, height),
        }
    }

    pub fn book(&self) -> &Book {
        self.reader.book()
    }

    pub fn pages(&self) -> Vec<Page> {
        let mut pages = vec![self.reader.first_page().unwrap()];
        while let Some(page) = self.reader.next(pages[pages.len() - 1]).unwrap() {
            pages.push(page);
        }
        pages
    }

    pub fn page(&self, section: usize) -> Page {
        self.reader.page(section, 0).unwrap()
    }

    pub fn at(&self, section: usize, range: std::ops::Range<usize>) -> Area {
        let place = Place {
            section,
            offset: range.start,
        };
        let page = self.reader.page_of(place).unwrap();
        self.reader.areas(page, range).unwrap()[0]
    }

    pub fn found(&self, text: &str) -> Vec<(Page, Vec<Area>)> {
        let mut found = Vec::new();
        for section in 0..self.book().package.sections.len() {
            for hit in self.reader.search(section, text).unwrap() {
                let mut page = self
                    .reader
                    .page_of(Place {
                        section,
                        offset: hit.range.start,
                    })
                    .unwrap();
                let mut areas = Vec::new();
                loop {
                    areas.extend(self.reader.areas(page, hit.range.clone()).unwrap());
                    if hit.range.end <= page.end || page.index + 1 == page.count {
                        break;
                    }
                    page = self.reader.page(section, page.index + 1).unwrap();
                }
                areas.retain(|area| area.width > 0.0 && area.height > 0.0);
                if !areas.is_empty() {
                    found.push((page, areas));
                }
            }
        }
        found
    }

    pub fn sees(&self, text: &str) -> bool {
        !self.found(text).is_empty()
    }

    #[track_caller]
    pub fn shows(&self, text: &str) {
        assert!(self.sees(text), "“{text}” isn't shown");
    }

    #[track_caller]
    pub fn hides(&self, text: &str) {
        assert!(!self.sees(text), "“{text}” is shown");
    }

    #[track_caller]
    pub fn place(&self, text: &str) -> (Page, Area) {
        let Some((page, areas)) = self.found(text).into_iter().next() else {
            panic!("“{text}” isn't shown");
        };
        (page, areas[0])
    }

    #[track_caller]
    pub fn area(&self, text: &str) -> Area {
        self.place(text).1
    }

    #[track_caller]
    pub fn last(&self, text: &str) -> Area {
        let Some((_, areas)) = self.found(text).pop() else {
            panic!("“{text}” isn't shown");
        };
        areas[0]
    }

    #[track_caller]
    pub fn range(&self, from: &str, to: &str) -> (usize, std::ops::Range<usize>) {
        for section in 0..self.book().package.sections.len() {
            let Some(start) = self.reader.search(section, from).unwrap().into_iter().next() else {
                continue;
            };
            let ends = self.reader.search(section, to).unwrap();
            if let Some(end) = ends.into_iter().find(|end| end.range.end > start.range.start) {
                return (section, start.range.start..end.range.end);
            }
        }
        panic!("“{from}” to “{to}” isn't in the book");
    }

    #[track_caller]
    pub fn paragraph(&self, from: &str, to: &str) -> Vec<(Page, Area)> {
        let (section, range) = self.range(from, to);
        let mut page = self
            .reader
            .page_of(Place {
                section,
                offset: range.start,
            })
            .unwrap();
        let mut lines: Vec<(Page, Area)> = Vec::new();
        loop {
            for area in self.reader.areas(page, range.clone()).unwrap() {
                match lines.last_mut() {
                    Some((on, last)) if *on == page && close(last.middle().1, area.middle().1, area.height / 2.0) => {
                        let right = last.right().max(area.right());
                        last.x = last.x.min(area.x);
                        last.width = right - last.x;
                    }
                    _ => lines.push((page, area)),
                }
            }
            if range.end <= page.end || page.index + 1 == page.count {
                return lines;
            }
            page = self.reader.page(section, page.index + 1).unwrap();
        }
    }

    #[track_caller]
    pub fn spaces(&self, from: &str, to: &str) -> Vec<Vec<f32>> {
        let (section, range) = self.range(from, to);
        let mut lines: Vec<(f32, Vec<f32>)> = Vec::new();
        for start in range {
            if !self.reader.text(section, start..start + 1).unwrap().is_empty() {
                continue;
            }
            let page = self.reader.page_of(Place { section, offset: start }).unwrap();
            for space in self.reader.areas(page, start..start + 1).unwrap() {
                match lines.last_mut() {
                    Some((y, spaces)) if close(*y, space.y, 2.0) => spaces.push(space.width),
                    _ => lines.push((space.y, vec![space.width])),
                }
            }
        }
        lines.into_iter().map(|(_, spaces)| spaces).collect()
    }

    #[track_caller]
    pub fn broken(&self, from: &str, to: &str) -> Vec<String> {
        let (section, range) = self.range(from, to);
        let text = self.reader.text(section, range.clone()).unwrap();
        let text = text.replace('\u{ad}', "");
        let mut words: Vec<&str> = text
            .split(|c: char| !c.is_alphabetic())
            .filter(|word| word.chars().count() > 3)
            .collect();
        words.sort_unstable();
        words.dedup();
        let is_broken = |word: &&str| {
            self.reader.search(section, word).unwrap().into_iter().any(|hit| {
                let page = self
                    .reader
                    .page_of(Place {
                        section,
                        offset: hit.range.start,
                    })
                    .unwrap();
                let areas = self.reader.areas(page, hit.range.clone()).unwrap();
                range.contains(&hit.range.start) && areas.windows(2).any(|pair| pair[1].y > pair[0].y + 5.0)
            })
        };
        words.into_iter().filter(is_broken).map(str::to_string).collect()
    }

    pub fn shot(&self, page: Page) -> Shot {
        let pixels = self.reader.render(page, &[]).unwrap();
        if let Some(folder) = std::env::var_os("SHOTS") {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let name = crate::NAME.get().replace('/', "-");
            let file = format!("{name}-{}.png", COUNT.fetch_add(1, Ordering::Relaxed));
            let (width, height) = (page.width, page.height);
            image::save_buffer(
                Path::new(&folder).join(file),
                &pixels,
                width,
                height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        Shot {
            width: page.width as usize,
            height: page.height as usize,
            pixels: pixels.as_chunks::<4>().0.to_vec(),
        }
    }

    pub fn first(&self) -> Shot {
        self.shot(self.page(0))
    }

    pub fn strip(&self) -> Shot {
        let shots: Vec<Shot> = self.pages().into_iter().map(|page| self.shot(page)).collect();
        Shot {
            width: self.size.0 as usize,
            height: shots.iter().map(|shot| shot.height).sum(),
            pixels: shots.into_iter().flat_map(|shot| shot.pixels).collect(),
        }
    }

    #[track_caller]
    pub fn glyphs(&self, text: &str) -> Area {
        let (page, areas) = self.found(text).pop().expect("the text is shown");
        let shot = self.shot(page);
        let ground = shot.at(areas[0].x - 3.0, areas[0].y - 3.0);
        shot.bounds_in(areas[0], |color| color != ground)
            .unwrap_or_else(|| panic!("“{text}” has no ink"))
    }

    #[track_caller]
    pub fn color(&self, text: &str) -> Color {
        let (page, area) = self.place(text);
        self.shot(page).ink(area)
    }
}

pub struct Shot {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Color>,
}

impl Shot {
    pub fn at(&self, x: f32, y: f32) -> Color {
        let x = (x as usize).min(self.width - 1);
        let y = (y as usize).min(self.height - 1);
        self.pixels[y * self.width + x]
    }

    pub fn part(&self, x: usize, width: usize) -> Shot {
        let rows = self.pixels.chunks(self.width).flat_map(|row| &row[x..x + width]);
        Shot {
            width,
            height: self.height,
            pixels: rows.copied().collect(),
        }
    }

    pub fn is_like(&self, other: &Shot) -> bool {
        let differs = |(a, b): &(&Color, &Color)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24);
        let count = self.pixels.iter().zip(&other.pixels).filter(differs).count();
        self.pixels.len() == other.pixels.len() && count < self.pixels.len() / 10_000
    }

    pub fn whole(&self) -> Area {
        Area {
            x: 0.0,
            y: 0.0,
            width: self.width as f32,
            height: self.height as f32,
        }
    }

    fn inside(&self, area: Area) -> impl Iterator<Item = (usize, usize, Color)> + '_ {
        let clamp = |value: f32, max: usize| (value.max(0.0).round() as usize).min(max);
        let xs = clamp(area.x, self.width)..clamp(area.x + area.width, self.width);
        let ys = clamp(area.y, self.height)..clamp(area.y + area.height, self.height);
        ys.flat_map(move |y| xs.clone().map(move |x| (x, y)))
            .map(|(x, y)| (x, y, self.pixels[y * self.width + x]))
    }

    pub fn count(&self, area: Area, matches: impl Fn(Color) -> bool) -> usize {
        self.inside(area).filter(|(_, _, color)| matches(*color)).count()
    }

    pub fn share(&self, area: Area, matches: impl Fn(Color) -> bool) -> f32 {
        self.count(area, matches) as f32 / self.count(area, |_| true).max(1) as f32
    }

    pub fn bounds(&self, matches: impl Fn(Color) -> bool) -> Option<Area> {
        self.bounds_in(self.whole(), matches)
    }

    pub fn bounds_in(&self, area: Area, matches: impl Fn(Color) -> bool) -> Option<Area> {
        let mut found: Option<(usize, usize, usize, usize)> = None;
        for (x, y, _) in self.inside(area).filter(|(_, _, color)| matches(*color)) {
            let (left, top, right, bottom) = found.unwrap_or((x, y, x, y));
            found = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
        }
        found.map(|(left, top, right, bottom)| Area {
            x: left as f32,
            y: top as f32,
            width: (right - left + 1) as f32,
            height: (bottom - top + 1) as f32,
        })
    }

    #[track_caller]
    pub fn seen(&self, matches: impl Fn(Color) -> bool) -> Area {
        self.bounds(matches).expect("the color is on the page")
    }

    pub fn ink(&self, area: Area) -> Color {
        let mut seen = std::collections::HashMap::<Color, usize>::new();
        let ground = self.at(area.x - 3.0, area.y - 3.0);
        for (_, _, color) in self.inside(area) {
            *seen.entry(color).or_default() += 1;
        }
        let far = |color: &Color| -> i32 { (0..3).map(|i| (color[i] as i32 - ground[i] as i32).abs()).sum() };
        seen.into_keys().max_by_key(far).unwrap_or(ground)
    }
}

pub fn red([r, g, b, _]: Color) -> bool {
    r > 180 && g < 80 && b < 80
}

pub fn green([r, g, b, _]: Color) -> bool {
    r < 80 && g > 90 && b < 80
}

pub fn blue([r, g, b, _]: Color) -> bool {
    r < 80 && g < 80 && b > 180
}

pub fn white([r, g, b, _]: Color) -> bool {
    r > 245 && g > 245 && b > 245
}

pub fn dark([r, g, b, _]: Color) -> bool {
    r < 130 && g < 130 && b < 130
}

pub fn close(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() <= by
}

pub fn area(x: f32, y: f32, width: f32, height: f32) -> Area {
    Area { x, y, width, height }
}

pub trait Edges {
    fn right(&self) -> f32;
    fn bottom(&self) -> f32;
    fn middle(&self) -> (f32, f32);
}

impl Edges for Area {
    fn right(&self) -> f32 {
        self.x + self.width
    }

    fn bottom(&self) -> f32 {
        self.y + self.height
    }

    fn middle(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}
