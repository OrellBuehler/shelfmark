use std::cmp::Ordering as CompareOrdering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

use blitz_dom::{BaseDocument, FontContext};
use parley::fontique::GenericFamily;
use url::Url;

use crate::book::Book;
use crate::chapter::{self, Area, Chapter, Frame, Hit, Mark, Shade, Spoken};
use crate::error::{Error, Result};
use crate::notes::{self, Sign};
use crate::package::Scrolling;
use crate::pages::page_at;
use crate::settings::{Screen, Settings};
use crate::speech::{Part, Skip};
use crate::spreads::{self, Seat};
use crate::text::{ChapterText, fold};
use crate::turn::Turn;
use crate::{cfi, container, pictures};

const CACHED_CHAPTERS: usize = 6;
const STACK_SIZE: usize = 16 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    pub section: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub section: usize,
    pub index: usize,
    pub count: usize,
    pub start: usize,
    pub end: usize,
    pub width: u32,
    pub height: u32,
    pub at: u32,
}

impl Page {
    pub fn place(&self) -> Place {
        Place {
            section: self.section,
            offset: self.start,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Position {
    pub href: String,
    pub title: Option<String>,
    pub progress: f64,
    pub total_progress: f64,
    pub cfi: String,
    pub text_before: String,
    pub text: String,
    pub text_after: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Locator {
    pub href: Option<String>,
    pub progress: Option<f64>,
    pub total_progress: Option<f64>,
    pub cfi: Option<String>,
    pub text_before: Option<String>,
    pub text: Option<String>,
    pub text_after: Option<String>,
}

impl Locator {
    fn quoted(&self, text: &ChapterText, near: usize) -> Option<Range<usize>> {
        let quote = self.text.as_deref().filter(|quote| !fold(quote).is_empty())?;
        let tail = |text: &str| -> Vec<char> { fold(text).chars().rev().take(12).collect() };
        let before = tail(self.text_before.as_deref().unwrap_or_default());
        text.find(quote).into_iter().min_by_key(|range| {
            let found = tail(&text.quote(range.start, 40, 0).0);
            let same = before.iter().zip(&found).take_while(|(a, b)| a == b).count();
            (before.len() - same, range.start.abs_diff(near))
        })
    }

    fn resolve(
        &self,
        path: Option<&(cfi::Path, Option<cfi::Path>)>,
        doc: &BaseDocument,
        text: &ChapterText,
    ) -> Range<usize> {
        if let Some((start, end)) = path
            && let Some(from) = start.offset(doc, text)
        {
            let to = end.as_ref().and_then(|end| end.offset(doc, text)).unwrap_or(from);
            let expected = self.text.as_deref().map(fold).unwrap_or_default();
            let found = fold(&text.quote(from, 0, 40).1);
            if expected.chars().zip(found.chars()).take(20).all(|(a, b)| a == b) {
                return from..to.max(from);
            }
            return self.quoted(text, from).unwrap_or(from..to.max(from));
        }
        let near = self.progress.map(|progress| text.at_progress(progress));
        self.quoted(text, near.unwrap_or(0)).unwrap_or_else(|| {
            let fragment = self
                .href
                .as_deref()
                .and_then(|href| href.split_once('#'))
                .and_then(|(_, id)| chapter::fragment(doc, text, id));
            let at = near.or(fragment).unwrap_or(0);
            at..at
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub section: usize,
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Place(Place),
    External(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub section: usize,
    pub range: Range<usize>,
    pub before: String,
    pub text: String,
    pub after: String,
}

type Job = Box<dyn FnOnce(Result<&mut Chapter>) + Send>;

#[derive(Clone)]
struct Worker {
    jobs: Sender<Job>,
    ready: Arc<AtomicBool>,
    used: u64,
}

struct Layout {
    screen: Screen,
    settings: Settings,
    fonts: FontContext,
    workers: HashMap<usize, Worker>,
    seats: HashMap<usize, Seat>,
    broken: HashSet<usize>,
    spoken: Option<Spoken>,
    clock: u64,
}

impl Layout {
    fn clear(&mut self) {
        self.workers.clear();
        self.seats.clear();
    }
}

pub struct Reader {
    book: Arc<Book>,
    seats: Vec<Seat>,
    axis: OnceLock<Option<Turn>>,
    layout: Mutex<Layout>,
    speech: Mutex<HashMap<usize, Arc<Vec<Part>>>>,
    note: Option<(usize, Range<usize>)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        mutex.clear_poison();
        poisoned.into_inner()
    })
}

fn large_stack() -> thread::Builder {
    thread::Builder::new().stack_size(STACK_SIZE)
}

fn system_fonts() -> FontContext {
    let mut fonts = FontContext::new();
    let collection = &mut fonts.collection;
    if collection.generic_families(GenericFamily::Monospace).next().is_none() {
        let family = ["Droid Sans Mono", "Roboto Mono", "Cutive Mono"]
            .into_iter()
            .find_map(|name| collection.family_id(name));
        collection.set_generic_families(GenericFamily::Monospace, family.into_iter());
    }
    fonts
}

impl Reader {
    pub fn new(book: Arc<Book>, screen: Screen, settings: Settings) -> Self {
        Self::with(book, screen, settings, system_fonts(), None)
    }

    fn with(
        book: Arc<Book>,
        screen: Screen,
        settings: Settings,
        fonts: FontContext,
        note: Option<(usize, Range<usize>)>,
    ) -> Self {
        Self {
            seats: spreads::plan(&book.package),
            axis: OnceLock::new(),
            speech: Mutex::default(),
            note,
            book,
            layout: Mutex::new(Layout {
                screen,
                settings,
                fonts,
                workers: HashMap::new(),
                seats: HashMap::new(),
                broken: HashSet::new(),
                spoken: None,
                clock: 0,
            }),
        }
    }

    pub fn book(&self) -> &Arc<Book> {
        &self.book
    }

    pub fn set_screen(&self, screen: Screen) {
        let mut layout = lock(&self.layout);
        if layout.screen != screen {
            layout.screen = screen;
            layout.clear();
        }
    }

    pub fn set_settings(&self, mut settings: Settings) {
        if self.note.is_some() {
            settings.scroll = Some(true);
        }
        let mut layout = lock(&self.layout);
        if layout.settings != settings {
            layout.settings = settings;
            layout.clear();
        }
    }

    pub fn add_font(&self, bytes: Vec<u8>) -> Vec<String> {
        let bytes = blitz_dom::decode_font_bytes(&bytes).into_owned();
        let mut layout = lock(&self.layout);
        let families = layout
            .fonts
            .collection
            .register_fonts(peniko::Blob::new(Arc::new(bytes)), None);
        layout.workers.clear();
        families
            .iter()
            .filter_map(|(id, _)| layout.fonts.collection.family_name(*id).map(str::to_string))
            .collect()
    }

    fn seat(&self, section: usize) -> Seat {
        let planned = self.seats.get(section).copied().unwrap_or(Seat::Whole);
        if planned == Seat::Whole {
            return planned;
        }
        let (screen, settings) = {
            let layout = lock(&self.layout);
            if let Some(seat) = layout.seats.get(&section) {
                return *seat;
            }
            (layout.screen, layout.settings.clone())
        };
        let sections = &self.book.package.sections;
        if settings.scrolling(&sections[section]) != Scrolling::No {
            return Seat::Whole;
        }
        let fits = |section: usize| {
            spreads::fits(sections[section].spreads, screen, || {
                let book = self.book.clone();
                let read = move || chapter::read_size(&book, section, screen);
                large_stack().spawn(read).ok()?.join().ok()?.ok()
            })
        };
        let fits = match planned {
            Seat::Columns { .. } => spreads::fits_text(sections[section].spreads, screen, &settings),
            Seat::Half { partner, .. } => fits(section) && partner.is_none_or(fits),
            _ => false,
        };
        let seat = match planned {
            _ if !fits => Seat::Whole,
            Seat::Columns { .. } if sections[section].centered => Seat::Middle,
            _ => planned,
        };
        let mut layout = lock(&self.layout);
        if layout.screen == screen && layout.settings == settings {
            layout.seats.insert(section, seat);
        }
        seat
    }

    fn is_right(&self, page: Page) -> Option<bool> {
        match self.seat(page.section) {
            Seat::Whole | Seat::Middle => None,
            Seat::Half { right, .. } => Some(right),
            Seat::Columns { right } => Some(right ^ (page.index % 2 == 1)),
        }
    }

    fn left(&self, page: Page) -> u32 {
        let screen = lock(&self.layout).screen;
        match self.is_right(page) {
            Some(true) => screen.width - spreads::half(screen).width,
            _ => 0,
        }
    }

    pub fn spread(&self, page: Page) -> Result<Vec<Page>> {
        let Some(right) = self.is_right(page) else {
            return Ok(vec![page]);
        };
        let is_first = right == self.book.package.right_to_left();
        let other = match self.seat(page.section) {
            Seat::Half { partner, .. } => partner.map(|section| (section, 0)),
            _ if is_first => Some((page.section, page.index + 1)).filter(|(_, index)| *index < page.count),
            _ => page.index.checked_sub(1).map(|index| (page.section, index)),
        };
        let other = other.map(|(section, index)| self.page(section, index)).transpose()?;
        let (first, second) = if is_first {
            (Some(page), other)
        } else {
            (other, Some(page))
        };
        Ok(first.into_iter().chain(second).collect())
    }

    pub fn page_under(&self, page: Page, x: f32) -> Result<Page> {
        let middle = lock(&self.layout).screen.width as f32 / 2.0;
        let pages = self.spread(page)?;
        let under = pages.iter().find(|page| (self.left(**page) > 0) == (x >= middle));
        Ok(*under.unwrap_or(&page))
    }

    pub fn axis(&self) -> Option<Turn> {
        if let Some((section, _)) = self.note {
            return self.with_chapter(section, |chapter| chapter.turn()).ok()?;
        }
        if self.scrolling() == Scrolling::No {
            return None;
        }
        *self.axis.get_or_init(|| {
            let sections = self.book.package.sections.iter().enumerate();
            let texts = sections.filter(|(_, section)| section.linear && !section.fixed);
            let (longest, _) = texts.max_by_key(|(_, section)| section.size)?;
            let book = self.book.clone();
            let read = move || chapter::read_turn(&book, longest);
            large_stack().spawn(read).ok()?.join().ok()?
        })
    }

    fn worker(&self, section: usize) -> Result<Worker> {
        let seat = self.seat(section);
        let note = self.note.as_ref().filter(|(noted, _)| *noted == section);
        let note = note.map(|(_, range)| (range.start, range.end));
        let axis = if note.is_some() { None } else { self.axis() };
        let mut layout = lock(&self.layout);
        layout.clock += 1;
        let clock = layout.clock;
        if let Some(worker) = layout.workers.get_mut(&section) {
            worker.used = clock;
            return Ok(worker.clone());
        }
        let (jobs, queue) = mpsc::channel::<Job>();
        let ready = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            jobs,
            ready: ready.clone(),
            used: clock,
        };
        let book = self.book.clone();
        let (screen, settings, fonts) = (layout.screen, layout.settings.clone(), layout.fonts.clone());
        let (broken, playing) = (layout.broken.contains(&section), layout.spoken.is_some());
        let (screen, align) = match seat {
            Seat::Whole | Seat::Middle => (screen, 0.5),
            Seat::Half { right, .. } => (spreads::half(screen), if right { 0.0 } else { 1.0 }),
            Seat::Columns { .. } => (spreads::half(screen), 0.5),
        };
        let frame = Frame {
            screen,
            align,
            narrow: seat == Seat::Middle,
            axis,
            broken,
            playing,
            note,
        };
        large_stack().spawn(move || {
            let mut chapter = None;
            for job in queue {
                if chapter.is_none() {
                    match Chapter::load(&book, section, frame, &settings, fonts.clone()) {
                        Ok(loaded) => chapter = Some(loaded),
                        Err(error) => {
                            job(Err(error));
                            continue;
                        }
                    }
                    ready.store(true, Ordering::Release);
                }
                if let Some(chapter) = &mut chapter {
                    job(Ok(chapter));
                }
            }
        })?;
        layout.workers.insert(section, worker.clone());
        while layout.workers.len() > CACHED_CHAPTERS {
            let oldest = layout.workers.iter().min_by_key(|(_, worker)| worker.used);
            if let Some(oldest) = oldest.map(|(section, _)| *section) {
                layout.workers.remove(&oldest);
            }
        }
        Ok(worker)
    }

    fn with_chapter<T: Send + 'static>(
        &self,
        section: usize,
        work: impl Fn(&mut Chapter) -> T + Send + Sync + 'static,
    ) -> Result<T> {
        if section >= self.book.package.sections.len() {
            return Err(Error::NoSection(section));
        }
        let work = Arc::new(work);
        for _ in 0..2 {
            let worker = self.worker(section)?;
            let (reply, result) = mpsc::channel();
            let work = work.clone();
            let job: Job = Box::new(move |chapter| {
                let _ = reply.send(chapter.map(|chapter| work(chapter)));
            });
            if worker.jobs.send(job).is_ok()
                && let Ok(result) = result.recv()
            {
                return result;
            }
            let mut layout = lock(&self.layout);
            layout.workers.remove(&section);
            layout.broken.insert(section);
        }
        Err(Error::Broken(section))
    }

    fn with_text<T: Send + 'static>(
        &self,
        section: usize,
        work: impl Fn(&BaseDocument, &ChapterText) -> T + Send + Sync + 'static,
    ) -> Result<T> {
        if section >= self.book.package.sections.len() {
            return Err(Error::NoSection(section));
        }
        let ready = lock(&self.layout)
            .workers
            .get(&section)
            .is_some_and(|worker| worker.ready.load(Ordering::Acquire));
        if ready {
            return self.with_chapter(section, move |chapter| work(chapter.document(), &chapter.text));
        }
        let book = self.book.clone();
        large_stack()
            .spawn(move || chapter::read_text(&book, section).map(|(doc, text)| work(&doc, &text)))?
            .join()
            .unwrap_or(Err(Error::Broken(section)))
    }

    pub fn prepare(&self, section: usize) -> Result<()> {
        self.with_chapter(section, move |_| ())
    }

    pub fn page(&self, section: usize, index: usize) -> Result<Page> {
        let screen = lock(&self.layout).screen;
        self.with_chapter(section, move |chapter| describe(section, chapter, index, screen))
    }

    pub fn page_of(&self, place: Place) -> Result<Page> {
        let screen = lock(&self.layout).screen;
        if let Some((section, range)) = &self.note
            && (place.section != *section || !range.contains(&place.offset))
        {
            return Ok(Page {
                section: place.section,
                index: 0,
                count: 1,
                start: place.offset,
                end: place.offset,
                width: screen.width,
                height: screen.height,
                at: 0,
            });
        }
        self.with_chapter(place.section, move |chapter| {
            let index = page_at(&chapter.pages, place.offset);
            Page {
                at: chapter.line_at(index, place.offset),
                ..describe(place.section, chapter, index, screen)
            }
        })
    }

    pub fn scrolling(&self) -> Scrolling {
        let layout = lock(&self.layout);
        let sections = self.book.package.sections.iter().filter(|section| section.linear);
        let ways: Vec<Scrolling> = sections.map(|section| layout.settings.scrolling(section)).collect();
        [Scrolling::Book, Scrolling::Chapter]
            .into_iter()
            .find(|way| ways.contains(way))
            .unwrap_or_default()
    }

    pub fn next(&self, page: Page) -> Result<Option<Page>> {
        let page = self.spread(page)?.pop().unwrap_or(page);
        if page.index + 1 < page.count {
            return self.page(page.section, page.index + 1).map(Some);
        }
        if self.note.is_some() {
            return Ok(None);
        }
        let sections = &self.book.package.sections;
        let next = (page.section + 1..sections.len()).find(|index| sections[*index].linear);
        next.map(|section| self.page(section, 0)).transpose()
    }

    pub fn previous(&self, page: Page) -> Result<Option<Page>> {
        let page = self.spread(page)?[0];
        let sections = &self.book.package.sections;
        let previous = match page.index.checked_sub(1) {
            Some(index) => Some((page.section, index)),
            None if self.note.is_some() => None,
            None => (0..page.section)
                .rev()
                .find(|index| sections[*index].linear)
                .map(|section| (section, usize::MAX)),
        };
        previous
            .map(|(section, index)| Ok(self.spread(self.page(section, index)?)?[0]))
            .transpose()
    }

    pub fn first_page(&self) -> Result<Page> {
        if let Some((section, _)) = self.note {
            return self.page(section, 0);
        }
        let sections = &self.book.package.sections;
        self.page(sections.iter().position(|s| s.linear).unwrap_or(0), 0)
    }

    pub fn render(&self, page: Page, marks: &[Mark]) -> Result<Vec<u8>> {
        let draw = |page: Page| {
            let marks: Vec<Mark> = marks.iter().filter(|m| m.section == page.section).cloned().collect();
            let spoken = lock(&self.layout).spoken.clone();
            let spoken = spoken.filter(|spoken| spoken.section == page.section);
            self.with_chapter(page.section, move |chapter| {
                chapter.speak(spoken.clone());
                let background = chapter.background().to_rgba8().to_u8_array();
                (chapter.render(last(chapter, page), &marks), background)
            })
        };
        if self.is_right(page).is_none() {
            return Ok(draw(page)?.0);
        }
        let screen = lock(&self.layout).screen;
        let row = screen.width as usize * 4;
        let half = spreads::half(screen).width as usize * 4;
        let mut spread = Vec::new();
        for page in self.spread(page)? {
            let (pixels, background) = draw(page)?;
            if spread.is_empty() {
                spread = background.repeat(screen.width as usize * screen.height as usize);
            }
            let left = self.left(page) as usize * 4;
            for (to, from) in spread.chunks_exact_mut(row).zip(pixels.chunks_exact(half)) {
                to[left..left + half].copy_from_slice(from);
            }
        }
        Ok(spread)
    }

    pub fn preview(&self, page: Page, marks: &[Mark], width: u32) -> Result<Vec<u8>> {
        let pixels = self.render(page, marks)?;
        Ok(pictures::shrink(pixels, page.width as usize, width.max(1) as usize))
    }

    fn moved(&self, page: Page, mut areas: Vec<Area>) -> Vec<Area> {
        let left = self.left(page) as f32;
        areas.iter_mut().for_each(|area| area.x += left);
        areas
    }

    pub fn hit(&self, page: Page, x: f32, y: f32) -> Result<Option<Hit>> {
        let x = x - self.left(page) as f32;
        self.with_chapter(page.section, move |chapter| chapter.hit(last(chapter, page), x, y))
    }

    pub fn links(&self, page: Page) -> Result<Vec<Area>> {
        let links = self.with_chapter(page.section, move |chapter| chapter.links(last(chapter, page)))?;
        Ok(self.moved(page, links))
    }

    pub fn follow(&self, section: usize, href: &str) -> Option<Target> {
        let from = self.book.package.sections.get(section)?;
        let url = container::resolve(&from.href, href)?;
        match container::path(&url) {
            Some(path) => {
                let fragment = url.fragment().map(str::to_string);
                self.place_of(&path, fragment.as_deref()).map(Target::Place)
            }
            None => external(&url).map(Target::External),
        }
    }

    pub fn open(&self, href: &str) -> Option<Place> {
        let (path, fragment) = match href.split_once('#') {
            Some((path, fragment)) => (path, Some(fragment)),
            None => (href, None),
        };
        self.place_of(path, fragment)
    }

    fn place_of(&self, path: &str, fragment: Option<&str>) -> Option<Place> {
        if let Some(cfi) = fragment.filter(|f| f.starts_with("epubcfi(")) {
            return self.locate(&Locator {
                cfi: Some(cfi.to_string()),
                ..Default::default()
            });
        }
        let path = self.book.container.find(path)?;
        let section = self.book.package.section_of(path)?;
        let offset = match fragment.filter(|f| !f.is_empty()) {
            None => 0,
            Some(fragment) => self
                .with_text(section, {
                    let fragment = fragment.to_string();
                    move |doc, text| chapter::fragment(doc, text, &fragment)
                })
                .ok()
                .flatten()
                .unwrap_or(0),
        };
        Some(Place { section, offset })
    }

    pub fn note(&self, section: usize, href: &str, offset: usize) -> Option<Note> {
        let package = &self.book.package;
        let resolve = |from: usize, href: &str| {
            let url = container::resolve(&package.sections.get(from)?.href, href)?;
            let section = package.section_of(self.book.container.find(&container::path(&url)?)?)?;
            Some((section, url.fragment()?.to_string()))
        };
        let (home, id) = resolve(section, href)?;
        let href = href.to_string();
        let sign = self.with_text(section, move |doc, text| Sign::at(doc, text, offset, &href));
        let sign = sign.ok()??;
        let found = self.with_text(home, move |doc, text| {
            let found = notes::find(doc, text, &id, &sign, home != section)?;
            let written = text.plain(found.range.clone());
            Some((found, written))
        });
        let (found, text) = found.ok()??;
        if !found.certain {
            let back = found.links.iter().filter_map(|href| resolve(home, href));
            let back: Vec<_> = back.filter(|(to, _)| *to == section).map(|(_, id)| id).collect();
            let is_back = move |doc: &BaseDocument, text: &ChapterText| {
                back.iter().any(|id| notes::is_near(doc, text, id, offset))
            };
            if !self.with_text(section, is_back).ok()? {
                return None;
            }
        }
        Some(Note {
            section: home,
            range: found.range,
            text,
        })
    }

    pub fn another(&self, screen: Screen, settings: Settings) -> Self {
        let fonts = lock(&self.layout).fonts.clone();
        Self::with(self.book.clone(), screen, settings, fonts, None)
    }

    pub fn open_note(&self, section: usize, range: Range<usize>, screen: Screen, settings: Settings) -> Option<Self> {
        if self.book.package.sections.get(section)?.fixed || range.is_empty() {
            return None;
        }
        let settings = Settings {
            scroll: Some(true),
            ..settings
        };
        let fonts = lock(&self.layout).fonts.clone();
        let note = Some((section, range));
        Some(Self::with(self.book.clone(), screen, settings, fonts, note))
    }

    pub fn word(&self, page: Page, x: f32, y: f32) -> Result<Option<Range<usize>>> {
        let x = x - self.left(page) as f32;
        self.with_chapter(page.section, move |chapter| {
            let index = last(chapter, page);
            match chapter.hit(index, x, y) {
                Some(Hit::Text { offset } | Hit::Link { offset, .. }) => {
                    let offset = chapter.offset_near(index, x, y).unwrap_or(offset);
                    chapter.text.word(offset)
                }
                _ => None,
            }
        })
    }

    pub fn offset_near(&self, page: Page, x: f32, y: f32) -> Result<Option<usize>> {
        let x = x - self.left(page) as f32;
        self.with_chapter(page.section, move |chapter| {
            chapter.offset_near(last(chapter, page), x, y)
        })
    }

    pub fn areas(&self, page: Page, range: Range<usize>) -> Result<Vec<Area>> {
        let areas = self.with_chapter(page.section, move |chapter| chapter.areas(last(chapter, page), &range))?;
        Ok(self.moved(page, areas))
    }

    pub fn extend(&self, page: Page, x: f32, y: f32, section: usize, range: Range<usize>) -> Result<Range<usize>> {
        let offset = match page.section.cmp(&section) {
            CompareOrdering::Less => 0,
            CompareOrdering::Equal => self.offset_near(page, x, y)?.unwrap_or(range.start),
            CompareOrdering::Greater => self.with_text(section, |_, text| text.len())?,
        };
        Ok(range.start.min(offset)..range.end.max(offset))
    }

    pub fn shade(&self, page: Page, range: Range<usize>) -> Result<Shade> {
        let shade = self.with_chapter(page.section, move |chapter| chapter.shade(last(chapter, page), &range))?;
        let edge = |area: Option<Area>| self.moved(page, area.into_iter().collect()).pop();
        Ok(Shade {
            areas: self.moved(page, shade.areas),
            start: edge(shade.start),
            end: edge(shade.end),
        })
    }

    pub fn text(&self, section: usize, range: Range<usize>) -> Result<String> {
        self.with_text(section, move |_, text| text.plain(range.clone()))
    }

    pub fn page_blocks(&self, page: Page) -> Result<Vec<(Area, String)>> {
        let left = self.left(page) as f32;
        let mut blocks = self.with_chapter(page.section, move |chapter| chapter.blocks(last(chapter, page)))?;
        blocks.iter_mut().for_each(|(area, _)| area.x += left);
        Ok(blocks)
    }

    pub fn position(&self, section: usize, range: Range<usize>) -> Result<Position> {
        let book = self.book.clone();
        self.with_text(section, move |doc, text| {
            let progress = range.start as f64 / text.len().max(1) as f64;
            let (before, after) = text.around(&range, 40, 40);
            let (text_quote, text_after) = if range.end > range.start {
                (text.plain(range.clone()), after)
            } else {
                (text.quote(range.start, 0, 80).1, String::new())
            };
            let package = &book.package;
            let title = book
                .contents()
                .into_iter()
                .filter(|(_, link)| match (link.section, link.href.as_deref()) {
                    (Some(at), Some(href)) if at == section => href
                        .split_once('#')
                        .and_then(|(_, id)| chapter::fragment(doc, text, id))
                        .is_none_or(|offset| offset <= range.start),
                    (Some(at), _) => at < section,
                    _ => false,
                })
                .max_by_key(|(_, link)| link.section)
                .map(|(_, link)| link.title.clone());
            Position {
                href: package.sections[section].href.clone(),
                title,
                progress,
                total_progress: book.progress(section, progress),
                cfi: cfi::write(package, section, text, &range).unwrap_or_default(),
                text_before: before,
                text: text_quote,
                text_after,
            }
        })
    }

    pub fn measure_contents(&self) -> Vec<Option<f64>> {
        let links = self.book.contents();
        let mut starts: Vec<Option<f64>> = links.iter().map(|(_, link)| self.book.start_of(link)).collect();
        let mut ids: BTreeMap<usize, Vec<(usize, String)>> = BTreeMap::new();
        for (index, (_, link)) in links.iter().enumerate() {
            let id = link.href.as_deref().and_then(|href| href.split_once('#'));
            if let (Some(section), Some((_, id))) = (link.section, id) {
                ids.entry(section).or_default().push((index, id.to_string()));
            }
        }
        for (section, ids) in ids {
            let found = self.with_text(section, move |doc, text| {
                let progress = |id: &str| Some(chapter::fragment(doc, text, id)? as f64 / text.len().max(1) as f64);
                ids.iter()
                    .filter_map(|(index, id)| Some((*index, progress(id)?)))
                    .collect::<Vec<_>>()
            });
            for (index, progress) in found.into_iter().flatten() {
                starts[index] = Some(self.book.progress(section, progress));
            }
        }
        starts
    }

    pub fn locate(&self, locator: &Locator) -> Option<Place> {
        let range = self.locate_range(locator)?;
        Some(Place {
            section: range.0,
            offset: range.1.start,
        })
    }

    pub fn locate_range(&self, locator: &Locator) -> Option<(usize, Range<usize>)> {
        let package = &self.book.package;
        let path = locator.cfi.as_deref().and_then(cfi::parse);
        let section = path.as_ref().and_then(|(start, _)| start.section(package)).or_else(|| {
            let href = locator.href.as_deref()?.split('#').next()?;
            let path = container::path(&container::resolve("", href)?)?;
            package
                .section_of(self.book.container.find(&path)?)
                .or_else(|| package.sections.iter().position(|s| s.href.ends_with(&path)))
        });
        let Some(section) = section else {
            return self.at_total(locator.total_progress?);
        };
        let locator = locator.clone();
        self.with_text(section, move |doc, text| locator.resolve(path.as_ref(), doc, text))
            .ok()
            .map(|range| (section, range))
    }

    pub fn speech(&self, section: usize) -> Result<Arc<Vec<Part>>> {
        if let Some(parts) = lock(&self.speech).get(&section) {
            return Ok(parts.clone());
        }
        let parts = Arc::new(self.with_chapter(section, move |chapter| chapter.parts(section))?);
        lock(&self.speech).insert(section, parts.clone());
        Ok(parts)
    }

    pub fn part_on(&self, page: Page, skip: Skip) -> Result<Option<Part>> {
        let pages = self.spread(page)?;
        let (start, end) = (pages[0], pages[pages.len() - 1]);
        let limit = if end.section == start.section {
            end.end
        } else {
            start.end
        };
        let parts = self.speech(start.section)?;
        let mut left = parts
            .iter()
            .filter(|part| part.range.end > start.start && !skip.covers(part));
        let begins = left
            .clone()
            .find(|part| (start.start..limit).contains(&part.range.start));
        if let Some(part) = begins.or_else(|| left.next()) {
            return Ok(Some(part.clone()));
        }
        self.part_from(start.section, skip)
    }

    pub fn part_at(&self, place: Place, skip: Skip) -> Result<Option<Part>> {
        let parts = self.speech(place.section)?;
        let part = parts
            .iter()
            .find(|part| part.range.end > place.offset && !skip.covers(part));
        match part {
            Some(part) => Ok(Some(part.clone())),
            None => self.part_from(place.section, skip),
        }
    }

    fn part_from(&self, section: usize, skip: Skip) -> Result<Option<Part>> {
        let sections = &self.book.package.sections;
        for next in (section + 1..sections.len()).filter(|index| sections[*index].linear) {
            if let Some(part) = self.speech(next)?.iter().find(|part| !skip.covers(part)) {
                return Ok(Some(part.clone()));
            }
        }
        Ok(None)
    }

    pub fn part_after(&self, part: &Part, skip: Skip) -> Result<Option<Part>> {
        let parts = self.speech(part.section)?;
        match parts.iter().skip(part.index + 1).find(|part| !skip.covers(part)) {
            Some(part) => Ok(Some(part.clone())),
            None => self.part_from(part.section, skip),
        }
    }

    pub fn part_before(&self, part: &Part, skip: Skip) -> Result<Option<Part>> {
        let sections = &self.book.package.sections;
        let parts = self.speech(part.section)?;
        let mut before = parts.iter().take(part.index).rev();
        if let Some(part) = before.find(|part| !skip.covers(part)) {
            return Ok(Some(part.clone()));
        }
        for section in (0..part.section).rev().filter(|index| sections[*index].linear) {
            if let Some(part) = self.speech(section)?.iter().rev().find(|part| !skip.covers(part)) {
                return Ok(Some(part.clone()));
            }
        }
        Ok(None)
    }

    pub fn part_outside(&self, part: &Part, skip: Skip) -> Result<Option<Part>> {
        let Some(end) = part.group_end else {
            return Ok(None);
        };
        let parts = self.speech(part.section)?;
        parts.get(end).map_or(Ok(None), |last| self.part_after(last, skip))
    }

    pub fn speak(&self, part: Option<&Part>, color: u32) -> bool {
        let mut layout = lock(&self.layout);
        let changes = layout.spoken.is_some() != part.is_some() && self.book.package.playing_class.is_some();
        layout.spoken = part.map(|part| Spoken {
            section: part.section,
            range: part.range.clone(),
            element: part.element.clone(),
            color,
        });
        if changes {
            layout.workers.clear();
        }
        changes
    }

    fn at_total(&self, total: f64) -> Option<(usize, Range<usize>)> {
        let sections = &self.book.package.sections;
        let size: u64 = sections.iter().filter(|s| s.linear).map(|s| s.size).sum();
        let mut left = total.clamp(0.0, 1.0) * size as f64;
        let mut last = None;
        for (index, section) in sections.iter().enumerate().filter(|(_, s)| s.linear) {
            last = Some((index, (left / section.size as f64).min(1.0)));
            if left < section.size as f64 {
                break;
            }
            left -= section.size as f64;
        }
        let (section, progress) = last?;
        let offset = self
            .with_text(section, move |_, text| text.at_progress(progress))
            .ok()?;
        Some((section, offset..offset))
    }

    pub fn search(&self, section: usize, query: &str) -> Result<Vec<Match>> {
        let query = query.to_string();
        self.with_text(section, move |_, text| {
            text.find(&query)
                .into_iter()
                .map(|range| {
                    let (before, after) = text.around(&range, 80, 160);
                    Match {
                        section,
                        before,
                        text: text.plain(range.clone()),
                        after,
                        range,
                    }
                })
                .collect()
        })
    }
}

fn last(chapter: &Chapter, page: Page) -> usize {
    page.index.min(chapter.pages.len() - 1)
}

fn external(url: &Url) -> Option<String> {
    matches!(url.scheme(), "http" | "https" | "mailto" | "tel").then(|| url.to_string())
}

fn describe(section: usize, chapter: &Chapter, index: usize, screen: Screen) -> Page {
    let index = index.min(chapter.pages.len() - 1);
    let page = &chapter.pages[index];
    let (width, height) = match chapter.scrolls() {
        true => chapter.size(index),
        false => (screen.width, screen.height),
    };
    Page {
        section,
        index,
        count: chapter.pages.len(),
        start: page.start,
        end: page.end,
        width,
        height,
        at: 0,
    }
}
