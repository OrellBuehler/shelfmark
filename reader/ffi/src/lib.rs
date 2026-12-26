use std::ops::Range;
use std::sync::Arc;

use shelfmark_reader as engine;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ReaderError {
    #[error("{0}")]
    NotEpub(String),
    #[error("{0}")]
    Protected(String),
    #[error("{0}")]
    Failed(String),
}

impl From<engine::Error> for ReaderError {
    fn from(error: engine::Error) -> Self {
        let message = error.to_string();
        match error {
            engine::Error::NotEpub(_) => Self::NotEpub(message),
            engine::Error::Protected => Self::Protected(message),
            _ => Self::Failed(message),
        }
    }
}

type Result<T> = std::result::Result<T, ReaderError>;

#[derive(Debug, Clone, uniffi::Record)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub density: f32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Style {
    pub font_size: f32,
    #[uniffi(default = None)]
    pub font_family: Option<String>,
    #[uniffi(default = None)]
    pub line_height: Option<f32>,
    #[uniffi(default = 0.0)]
    pub letter_spacing: f32,
    #[uniffi(default = 0.0)]
    pub word_spacing: f32,
    #[uniffi(default = None)]
    pub paragraph_spacing: Option<f32>,
    #[uniffi(default = None)]
    pub justify: Option<bool>,
    #[uniffi(default = true)]
    pub hyphenate: bool,
    #[uniffi(default = None)]
    pub language: Option<String>,
    pub margin_top: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub background: u32,
    pub ink: u32,
    pub link: u32,
    #[uniffi(default = true)]
    pub book_colors: bool,
    #[uniffi(default = None)]
    pub scroll: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Scrolling {
    No,
    Chapter,
    Book,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum ScrollDirection {
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Identifier {
    pub value: String,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct BookInfo {
    pub title: String,
    pub title_right_to_left: bool,
    pub creators: Vec<String>,
    pub creators_right_to_left: Vec<bool>,
    pub languages: Vec<String>,
    pub identifier: String,
    pub identifiers: Vec<Identifier>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub right_to_left: bool,
    pub sections: Vec<SectionInfo>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SectionInfo {
    pub href: String,
    pub linear: bool,
    pub fixed: bool,
    pub spread: Spread,
    pub orientation: Orientation,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Orientation {
    Auto,
    Landscape,
    Portrait,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Spread {
    Auto,
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ContentsEntry {
    pub title: String,
    pub href: Option<String>,
    pub level: u32,
    pub progress: Option<f64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ContentsList {
    pub kind: String,
    pub title: String,
    pub entries: Vec<ContentsEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Page {
    pub section: u32,
    pub index: u32,
    pub count: u32,
    pub start: u32,
    pub end: u32,
    pub width: u32,
    pub height: u32,
    pub at: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Locator {
    pub href: Option<String>,
    #[uniffi(default = None)]
    pub title: Option<String>,
    #[uniffi(default = None)]
    pub progress: Option<f64>,
    #[uniffi(default = None)]
    pub total_progress: Option<f64>,
    #[uniffi(default = None)]
    pub cfi: Option<String>,
    #[uniffi(default = None)]
    pub text_before: Option<String>,
    #[uniffi(default = None)]
    pub text: Option<String>,
    #[uniffi(default = None)]
    pub text_after: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct TextRange {
    pub section: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Mark {
    pub range: TextRange,
    pub color: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct Shade {
    pub areas: Vec<Area>,
    pub start: Option<Area>,
    pub end: Option<Area>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Block {
    pub area: Area,
    pub text: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Match {
    pub range: TextRange,
    pub before: String,
    pub text: String,
    pub after: String,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum Hit {
    Page {
        page: Page,
    },
    Note {
        text: String,
        page: Option<Page>,
        range: TextRange,
    },
    Web {
        url: String,
    },
    Picture {
        path: String,
        description: String,
    },
    Sound {
        part: Part,
    },
    Text {
        section: u32,
        offset: u32,
    },
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Part {
    pub index: u32,
    pub range: TextRange,
    pub element: Option<String>,
    pub clip: Option<Clip>,
    pub text: String,
    pub language: Option<String>,
    pub sounds: Vec<Sound>,
    pub role: Role,
    pub group_end: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Clip {
    pub path: String,
    pub start: f64,
    pub end: Option<f64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Sound {
    pub start: u32,
    pub end: u32,
    pub ipa: String,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Role {
    Text,
    Note,
    PageNumber,
}

#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct Skip {
    #[uniffi(default = true)]
    pub notes: bool,
    #[uniffi(default = true)]
    pub page_numbers: bool,
}

#[derive(uniffi::Object)]
pub struct EpubReader {
    reader: engine::Reader,
}

fn screen(screen: Screen) -> engine::Screen {
    engine::Screen {
        width: screen.width.clamp(1, 8192),
        height: screen.height.clamp(1, 8192),
        density: screen.density,
    }
}

fn settings(style: Style) -> engine::Settings {
    engine::Settings {
        font_size: style.font_size,
        font_family: style.font_family,
        line_height: style.line_height,
        letter_spacing: style.letter_spacing,
        word_spacing: style.word_spacing,
        paragraph_spacing: style.paragraph_spacing,
        justify: style.justify,
        hyphenate: style.hyphenate,
        language: style.language,
        margins: engine::Margins {
            top: style.margin_top,
            right: style.margin_right,
            bottom: style.margin_bottom,
            left: style.margin_left,
        },
        theme: engine::Theme {
            background: style.background & 0xff_ffff,
            text: style.ink & 0xff_ffff,
            link: style.link & 0xff_ffff,
            book_colors: style.book_colors,
        },
        scroll: style.scroll,
    }
}

fn from_page(page: engine::Page) -> Page {
    Page {
        section: page.section as u32,
        index: page.index as u32,
        count: page.count as u32,
        start: page.start as u32,
        end: page.end as u32,
        width: page.width,
        height: page.height,
        at: page.at,
    }
}

fn to_page(page: Page) -> engine::Page {
    engine::Page {
        section: page.section as usize,
        index: page.index as usize,
        count: page.count as usize,
        start: page.start as usize,
        end: page.end as usize,
        width: page.width,
        height: page.height,
        at: page.at,
    }
}

fn to_range(range: TextRange) -> Range<usize> {
    range.start as usize..range.end.max(range.start) as usize
}

fn to_marks(marks: Vec<Mark>) -> Vec<engine::Mark> {
    marks
        .into_iter()
        .map(|mark| engine::Mark {
            section: mark.range.section as usize,
            range: to_range(mark.range),
            color: mark.color & 0xff_ffff,
        })
        .collect()
}

fn from_range(section: usize, range: Range<usize>) -> TextRange {
    TextRange {
        section: section as u32,
        start: range.start as u32,
        end: range.end as u32,
    }
}

fn from_area(area: engine::Area) -> Area {
    Area {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
    }
}

fn from_part(part: engine::Part) -> Part {
    let units = |end: usize| part.text[..end].encode_utf16().count() as u32;
    Part {
        index: part.index as u32,
        range: from_range(part.section, part.range),
        clip: part.clip.map(|clip| Clip {
            path: clip.path,
            start: clip.start,
            end: clip.end,
        }),
        sounds: part
            .sounds
            .into_iter()
            .map(|sound| Sound {
                start: units(sound.range.start),
                end: units(sound.range.end),
                ipa: sound.ipa,
            })
            .collect(),
        role: match part.role {
            engine::Role::Text => Role::Text,
            engine::Role::Note => Role::Note,
            engine::Role::PageNumber => Role::PageNumber,
        },
        group_end: part.group_end.map(|end| end as u32),
        element: part.element,
        text: part.text,
        language: part.language,
    }
}

fn to_part(part: Part) -> engine::Part {
    engine::Part {
        section: part.range.section as usize,
        index: part.index as usize,
        range: to_range(part.range),
        element: part.element,
        group_end: part.group_end.map(|end| end as usize),
        ..Default::default()
    }
}

fn to_skip(skip: Skip) -> engine::Skip {
    engine::Skip {
        notes: skip.notes,
        page_numbers: skip.page_numbers,
    }
}

fn entries(book: &engine::Book, links: Vec<(usize, &engine::Link)>) -> Vec<ContentsEntry> {
    links
        .into_iter()
        .map(|(level, link)| ContentsEntry {
            title: link.title.clone(),
            href: link.href.clone(),
            level: level as u32,
            progress: book.start_of(link),
        })
        .collect()
}

fn to_locator(locator: Locator) -> engine::Locator {
    engine::Locator {
        href: locator.href,
        progress: locator.progress,
        total_progress: locator.total_progress,
        cfi: locator.cfi,
        text_before: locator.text_before,
        text: locator.text,
        text_after: locator.text_after,
    }
}

#[derive(uniffi::Object)]
pub struct Archive {
    files: engine::Archive,
}

#[uniffi::export]
impl Archive {
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>> {
        let files = engine::Archive::open(path)?;
        Ok(Arc::new(Self { files }))
    }

    pub fn names(&self) -> Vec<String> {
        self.files.names().to_vec()
    }

    pub fn read(&self, index: u32) -> Result<Vec<u8>> {
        Ok(self.files.read(index as usize)?)
    }
}

impl EpubReader {
    fn page_for(&self, place: engine::Place) -> Result<Page> {
        Ok(from_page(self.reader.page_of(place)?))
    }

    fn spread_of(&self, page: Page) -> Result<Vec<engine::Page>> {
        Ok(self.reader.spread(to_page(page))?)
    }

    fn paint(&self, page: Page, marks: Vec<Mark>) -> Result<Vec<u8>> {
        Ok(self.reader.render(to_page(page), &to_marks(marks))?)
    }
}

#[uniffi::export]
impl EpubReader {
    #[uniffi::constructor]
    pub fn open(path: String, screen: Screen, style: Style) -> Result<Arc<Self>> {
        let book = engine::Book::open(path)?;
        let reader = engine::Reader::new(book, self::screen(screen), settings(style));
        Ok(Arc::new(Self { reader }))
    }

    pub fn info(&self) -> BookInfo {
        let package = &self.reader.book().package;
        let metadata = package.metadata.clone();
        BookInfo {
            right_to_left: package.right_to_left(),
            title: metadata.title,
            title_right_to_left: metadata.title_direction == engine::Direction::RightToLeft,
            creators: metadata.creators,
            creators_right_to_left: metadata
                .creator_directions
                .iter()
                .map(|direction| *direction == engine::Direction::RightToLeft)
                .collect(),
            languages: metadata.languages,
            identifier: metadata.identifier,
            identifiers: metadata
                .identifiers
                .into_iter()
                .map(|identifier| Identifier {
                    value: identifier.value,
                    kind: identifier.kind,
                })
                .collect(),
            publisher: metadata.publisher,
            description: metadata.description,
            sections: package
                .sections
                .iter()
                .map(|section| SectionInfo {
                    href: section.href.clone(),
                    linear: section.linear,
                    fixed: section.fixed,
                    spread: match section.spread {
                        engine::PageSpread::Auto => Spread::Auto,
                        engine::PageSpread::Left => Spread::Left,
                        engine::PageSpread::Right => Spread::Right,
                        engine::PageSpread::Center => Spread::Center,
                    },
                    orientation: match section.orientation {
                        engine::Orientation::Auto => Orientation::Auto,
                        engine::Orientation::Landscape => Orientation::Landscape,
                        engine::Orientation::Portrait => Orientation::Portrait,
                    },
                })
                .collect(),
        }
    }

    pub fn contents(&self) -> Vec<ContentsEntry> {
        let book = self.reader.book();
        entries(book, book.contents())
    }

    pub fn measure_contents(&self) -> Vec<ContentsEntry> {
        let starts = self.reader.measure_contents();
        let entries = self.contents().into_iter().zip(starts);
        entries
            .map(|(entry, progress)| ContentsEntry { progress, ..entry })
            .collect()
    }

    pub fn lists(&self) -> Vec<ContentsList> {
        let book = self.reader.book();
        let lists = book.package.lists.iter();
        lists
            .map(|list| ContentsList {
                kind: list.kind.clone(),
                title: list.title.clone(),
                entries: entries(book, engine::flatten(&list.links)),
            })
            .collect()
    }

    pub fn cover(&self) -> Option<Vec<u8>> {
        let book = self.reader.book();
        book.resource(book.package.cover.as_deref()?).ok()
    }

    pub fn resource(&self, path: String) -> Result<Vec<u8>> {
        Ok(self.reader.book().resource(&path)?)
    }

    pub fn save_sound(&self, path: String, folder: String, caf: bool) -> Result<String> {
        let saved = self.reader.book().save_sound(&path, folder.as_ref(), caf)?;
        Ok(saved.to_string_lossy().into_owned())
    }

    pub fn set_screen(&self, screen: Screen) {
        self.reader.set_screen(self::screen(screen));
    }

    pub fn set_style(&self, style: Style) {
        self.reader.set_settings(settings(style));
    }

    pub fn scrolling(&self) -> Scrolling {
        match self.reader.scrolling() {
            engine::Scrolling::No => Scrolling::No,
            engine::Scrolling::Chapter => Scrolling::Chapter,
            engine::Scrolling::Book => Scrolling::Book,
        }
    }

    pub fn scroll_direction(&self) -> ScrollDirection {
        match self.reader.axis() {
            None => ScrollDirection::Down,
            Some(engine::Turn::LeftToRight) => ScrollDirection::Right,
            Some(engine::Turn::RightToLeft) => ScrollDirection::Left,
        }
    }

    pub fn add_font(&self, bytes: Vec<u8>) -> Vec<String> {
        self.reader.add_font(bytes)
    }

    pub fn first_page(&self) -> Result<Page> {
        Ok(from_page(self.reader.first_page()?))
    }

    pub fn page(&self, section: u32, offset: u32) -> Result<Page> {
        self.page_for(engine::Place {
            section: section as usize,
            offset: offset as usize,
        })
    }

    pub fn spread(&self, page: Page) -> Result<Vec<Page>> {
        Ok(self.spread_of(page)?.into_iter().map(from_page).collect())
    }

    pub fn next_page(&self, page: Page) -> Result<Option<Page>> {
        Ok(self.reader.next(to_page(page))?.map(from_page))
    }

    pub fn previous_page(&self, page: Page) -> Result<Option<Page>> {
        Ok(self.reader.previous(to_page(page))?.map(from_page))
    }

    pub fn open_href(&self, href: String) -> Result<Option<Page>> {
        self.reader.open(&href).map(|place| self.page_for(place)).transpose()
    }

    pub fn open_locator(&self, locator: Locator) -> Result<Option<Page>> {
        let place = self.reader.locate(&to_locator(locator));
        place.map(|place| self.page_for(place)).transpose()
    }

    pub fn find_locator(&self, locator: Locator) -> Option<TextRange> {
        let (section, range) = self.reader.locate_range(&to_locator(locator))?;
        Some(from_range(section, range))
    }

    pub fn locator(&self, range: TextRange) -> Result<Locator> {
        let position = self.reader.position(range.section as usize, to_range(range))?;
        Ok(Locator {
            href: Some(position.href),
            title: position.title,
            progress: Some(position.progress),
            total_progress: Some(position.total_progress),
            cfi: Some(position.cfi).filter(|cfi| !cfi.is_empty()),
            text_before: Some(position.text_before),
            text: Some(position.text),
            text_after: Some(position.text_after),
        })
    }

    pub fn render(&self, page: Page, marks: Vec<Mark>) -> Result<Vec<u8>> {
        self.paint(page, marks)
    }

    pub fn render_into(&self, page: Page, marks: Vec<Mark>, address: u64, length: u64) -> Result<()> {
        let pixels = self.paint(page, marks)?;
        if address == 0 || length != pixels.len() as u64 {
            return Err(ReaderError::Failed(format!(
                "a page needs {} bytes, not {length}",
                pixels.len()
            )));
        }
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), address as usize as *mut u8, pixels.len()) };
        Ok(())
    }

    pub fn preview(&self, page: Page, marks: Vec<Mark>, width: u32) -> Result<Vec<u8>> {
        Ok(self.reader.preview(to_page(page), &to_marks(marks), width)?)
    }

    pub fn links(&self, page: Page) -> Result<Vec<Area>> {
        let mut links = Vec::new();
        for page in self.spread_of(page)? {
            links.extend(self.reader.links(page)?.into_iter().map(from_area));
        }
        Ok(links)
    }

    pub fn hit(&self, page: Page, x: f32, y: f32) -> Result<Option<Hit>> {
        let page = self.reader.page_under(to_page(page), x)?;
        let section = page.section;
        let Some(hit) = self.reader.hit(page, x, y)? else {
            return Ok(None);
        };
        Ok(match hit {
            engine::Hit::Text { offset } => Some(Hit::Text {
                section: section as u32,
                offset: offset as u32,
            }),
            engine::Hit::Image { path, alt } => Some(Hit::Picture { path, description: alt }),
            engine::Hit::Sound { path, range } => Some(Hit::Sound {
                part: from_part(engine::Part {
                    section,
                    range,
                    clip: Some(engine::Clip {
                        path,
                        start: 0.0,
                        end: None,
                    }),
                    ..Default::default()
                }),
            }),
            engine::Hit::Link { href, offset, .. } => {
                let target = self.reader.follow(section, &href);
                match (target, self.reader.note(section, &href, offset)) {
                    (Some(engine::Target::External(url)), _) => Some(Hit::Web { url }),
                    (Some(engine::Target::Place(place)), Some(note)) => Some(Hit::Note {
                        text: note.text,
                        page: self.page_for(place).ok(),
                        range: from_range(note.section, note.range),
                    }),
                    (Some(engine::Target::Place(place)), None) => Some(Hit::Page {
                        page: self.page_for(place)?,
                    }),
                    (None, _) => None,
                }
            }
        })
    }

    pub fn another(&self, screen: Screen, style: Style) -> Arc<Self> {
        let reader = self.reader.another(self::screen(screen), settings(style));
        Arc::new(Self { reader })
    }

    pub fn open_note(&self, range: TextRange, screen: Screen, style: Style) -> Option<Arc<Self>> {
        let section = range.section as usize;
        let reader = self
            .reader
            .open_note(section, to_range(range), self::screen(screen), settings(style))?;
        Some(Arc::new(Self { reader }))
    }

    pub fn word(&self, page: Page, x: f32, y: f32) -> Result<Option<TextRange>> {
        let page = self.reader.page_under(to_page(page), x)?;
        let word = self.reader.word(page, x, y)?;
        Ok(word.map(|range| from_range(page.section, range)))
    }

    pub fn offset_near(&self, page: Page, x: f32, y: f32) -> Result<Option<TextRange>> {
        let page = self.reader.page_under(to_page(page), x)?;
        let offset = self.reader.offset_near(page, x, y)?;
        Ok(offset.map(|offset| from_range(page.section, offset..offset)))
    }

    pub fn areas(&self, page: Page, range: TextRange) -> Result<Vec<Area>> {
        let mut areas = Vec::new();
        for page in self.spread_of(page)? {
            if page.section == range.section as usize {
                areas.extend(self.reader.areas(page, to_range(range))?.into_iter().map(from_area));
            }
        }
        Ok(areas)
    }

    pub fn extend(&self, page: Page, x: f32, y: f32, range: TextRange) -> Result<TextRange> {
        let page = self.reader.page_under(to_page(page), x)?;
        let section = range.section as usize;
        let range = self.reader.extend(page, x, y, section, to_range(range))?;
        Ok(from_range(section, range))
    }

    pub fn shade(&self, page: Page, range: TextRange) -> Result<Shade> {
        let mut whole = Shade::default();
        for page in self.spread_of(page)? {
            if page.section == range.section as usize {
                let shade = self.reader.shade(page, to_range(range))?;
                whole.areas.extend(shade.areas.into_iter().map(from_area));
                whole.start = whole.start.or(shade.start.map(from_area));
                whole.end = shade.end.map(from_area).or(whole.end);
            }
        }
        Ok(whole)
    }

    pub fn text(&self, range: TextRange) -> Result<String> {
        Ok(self.reader.text(range.section as usize, to_range(range))?)
    }

    pub fn blocks(&self, page: Page) -> Result<Vec<Block>> {
        let mut blocks = Vec::new();
        for page in self.spread_of(page)? {
            blocks.extend(self.reader.page_blocks(page)?.into_iter().map(|(area, text)| Block {
                area: from_area(area),
                text,
            }));
        }
        Ok(blocks)
    }

    pub fn part_on(&self, page: Page, skip: Skip) -> Result<Option<Part>> {
        Ok(self.reader.part_on(to_page(page), to_skip(skip))?.map(from_part))
    }

    pub fn part_at(&self, section: u32, offset: u32, skip: Skip) -> Result<Option<Part>> {
        let place = engine::Place {
            section: section as usize,
            offset: offset as usize,
        };
        Ok(self.reader.part_at(place, to_skip(skip))?.map(from_part))
    }

    pub fn part_after(&self, part: Part, skip: Skip) -> Result<Option<Part>> {
        Ok(self.reader.part_after(&to_part(part), to_skip(skip))?.map(from_part))
    }

    pub fn part_before(&self, part: Part, skip: Skip) -> Result<Option<Part>> {
        Ok(self.reader.part_before(&to_part(part), to_skip(skip))?.map(from_part))
    }

    pub fn part_outside(&self, part: Part, skip: Skip) -> Result<Option<Part>> {
        Ok(self.reader.part_outside(&to_part(part), to_skip(skip))?.map(from_part))
    }

    pub fn speak(&self, part: Option<Part>, color: u32) -> bool {
        let part = part.map(to_part);
        self.reader.speak(part.as_ref(), color & 0xff_ffff)
    }

    pub fn search(&self, section: u32, query: String) -> Result<Vec<Match>> {
        let matches = self.reader.search(section as usize, &query)?;
        Ok(matches
            .into_iter()
            .map(|found| Match {
                range: from_range(found.section, found.range),
                before: found.before,
                text: found.text,
                after: found.after,
            })
            .collect())
    }
}
