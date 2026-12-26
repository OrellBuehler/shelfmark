use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyrender::{AntiAliasing, Glyph, GlyphPixelSnap, ImageRenderer, NormalizedCoord, PaintScene};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::node::{TextBrush, TextLayout};
use blitz_dom::{
    BaseDocument, CopyStyleGetters, DocumentConfig, FontContext, LocalName, Node, NodeId, UserAgentStylesheet,
};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use kurbo::{Affine, BezPath, Point, Rect};
use parley::{BreakReason, GlyphRun, PositionedLayoutItem};
use parley_web::Affinity;
use peniko::{BlendMode, Color, Compose, Fill, Mix};
use style::properties::ComputedValues;
use style::values::specified::box_::Display;
use style::values::specified::text::WordBreak;

use crate::book::Book;
use crate::boxes;
use crate::container;
use crate::css::{self, Changes, PROPERTIES, Uses};
use crate::drawings::{self, Drawings};
use crate::embeds;
use crate::error::{Error, Result};
use crate::fixes::{self, custom};
use crate::generated;
use crate::letters::{self, FirstLines};
use crate::lines;
use crate::math;
use crate::notes;
use crate::package::{self, Scrolling, SectionKind};
use crate::pages::{Atom, Flow, Head, Page, Strip};
use crate::painter::Painter;
use crate::pictures::{self, Pictures};
use crate::settings::{self, Screen, Settings};
use crate::shapes;
use crate::signs::{self, Emphasis};
use crate::speech::{self, Part};
use crate::text::{ChapterText, Segment};
use crate::turn::{self, Turn};
use crate::upright::{self, Upright};
use crate::xml;

const MAX_DEPTH: usize = 256;
const MAX_FRAMES: usize = 50;
const MAX_HIDDEN: usize = 8;
const ROUNDED: f32 = 1.5;
const LONGEST_LINE: f32 = 45.0;
const MIN_SAMPLE: usize = 150;
const MAX_SAMPLE: usize = 3000;
const LANGUAGES: [(&str, &str); 29] = [
    ("eng", "en"),
    ("deu", "de"),
    ("fra", "fr"),
    ("ita", "it"),
    ("spa", "es"),
    ("por", "pt"),
    ("nld", "nl"),
    ("cat", "ca"),
    ("lat", "la"),
    ("dan", "da"),
    ("nob", "nb"),
    ("swe", "sv"),
    ("fin", "fi"),
    ("est", "et"),
    ("lit", "lt"),
    ("pol", "pl"),
    ("ces", "cs"),
    ("slk", "sk"),
    ("slv", "sl"),
    ("hrv", "hr"),
    ("hun", "hu"),
    ("tur", "tr"),
    ("ell", "el"),
    ("rus", "ru"),
    ("ukr", "uk"),
    ("bel", "be"),
    ("bul", "bg"),
    ("afr", "af"),
    ("kat", "ka"),
];
const DTBOOK_TYPE: &str = "application/x-dtbook+xml";

#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub screen: Screen,
    pub align: f32,
    pub narrow: bool,
    pub axis: Option<Turn>,
    pub broken: bool,
    pub playing: bool,
    pub note: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spoken {
    pub section: usize,
    pub range: Range<usize>,
    pub element: Option<String>,
    pub color: u32,
}

pub struct Chapter {
    doc: HtmlDocument,
    pub text: ChapterText,
    pub pages: Vec<Page>,
    screen: Screen,
    upright: Upright,
    has_signs: bool,
    settings: Settings,
    scale: f32,
    origin: (f32, f32),
    fixed: bool,
    scrolls: bool,
    book: Arc<Book>,
    pictures: Pictures,
    drawings: Drawings,
    spoken: Option<Spoken>,
    spoken_mark: Option<Mark>,
    spoken_node: Option<(NodeId, Option<String>)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shade {
    pub areas: Vec<Area>,
    pub start: Option<Area>,
    pub end: Option<Area>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub section: usize,
    pub range: Range<usize>,
    pub color: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    Link { href: String, note: bool, offset: usize },
    Image { path: String, alt: String },
    Sound { path: String, range: Range<usize> },
    Text { offset: usize },
}

struct Files {
    book: Arc<Book>,
    changes: Changes,
    requests: AtomicUsize,
    frames: AtomicUsize,
    uses: Mutex<Uses>,
    sheets: Mutex<String>,
    drawn: Mutex<HashSet<String>>,
    waiting: Mutex<Vec<(Request, Box<dyn NetHandler>)>>,
}

impl Files {
    fn of(book: &Arc<Book>, changes: Changes) -> Arc<Self> {
        Arc::new(Self {
            book: book.clone(),
            changes,
            requests: AtomicUsize::new(0),
            frames: AtomicUsize::new(0),
            uses: Mutex::default(),
            sheets: Mutex::default(),
            drawn: Mutex::default(),
            waiting: Mutex::default(),
        })
    }

    fn deliver(&self, skip: &HashSet<String>) {
        loop {
            let waiting = std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner));
            if waiting.is_empty() {
                break;
            }
            for (request, handler) in waiting {
                let url = request.url.to_string();
                if skip.contains(&url) {
                    continue;
                }
                match self.load(&request) {
                    Some(bytes) => handler.bytes(url, Bytes::from(bytes)),
                    None => handler.error(url, "not in the book".into()),
                }
            }
        }
    }

    fn turned(&self, request: &Request, bytes: Vec<u8>) -> Vec<u8> {
        let drawn = || {
            let drawn = self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
            drawn.contains(request.url.as_str())
        };
        match self.changes.turn {
            Some(turn) if !drawn() => turn::picture(bytes, turn),
            _ => bytes,
        }
    }

    fn load(&self, request: &Request) -> Option<Vec<u8>> {
        if request.url.scheme() == "data" {
            let url = data_url::DataUrl::process(request.url.as_str()).ok()?;
            return url.decode_to_vec().ok().map(|(bytes, _)| self.turned(request, bytes));
        }
        let path = self.book.package.replacement(container::path(&request.url)?);
        let media_type = self.book.package.types.get(&path).map_or("", String::as_str);
        let bytes = self.book.container.read(&path).ok()?;
        let has_frames = package::kind(media_type) != SectionKind::Image && bytes.windows(6).any(|w| w == b"iframe");
        if has_frames && self.frames.fetch_add(1, Ordering::Relaxed) >= MAX_FRAMES {
            return None;
        }
        let is_css =
            path.to_ascii_lowercase().ends_with(".css") || matches!(media_type, "text/css" | "text/x-oeb1-css");
        if !is_css {
            return Some(match package::kind(media_type) {
                SectionKind::Html => bytes,
                _ => self.turned(request, bytes),
            });
        }
        let text = xml::decode(&bytes).replacen("@charset", "@decoded", 1);
        let mut uses = self.uses.lock().unwrap_or_else(PoisonError::into_inner);
        let css = css::rewrite(&text, self.changes, &mut uses).into_owned();
        self.sheets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_str(&css);
        Some(css.into_bytes())
    }
}

impl NetProvider for Files {
    fn fetch(&self, _doc: usize, request: Request, handler: Box<dyn NetHandler>) {
        self.requests.fetch_add(1, Ordering::Relaxed);
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.push((request, handler));
    }
}

const UNSUPPORTED: &str = "<p>This part of the book can't be shown.</p>";

fn wrap(head: &str, body: &str) -> String {
    format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title></title>{head}</head>\
         <body style=\"margin:0\">{body}</body></html>"
    )
}

fn dtbook(text: &str) -> String {
    [
        ("<dtbook", "<html"),
        ("</dtbook", "</html"),
        ("<book", "<body"),
        ("</book", "</body"),
        ("<noteref", "<a role=\"doc-noteref\""),
        ("</noteref", "</a"),
        (" idref=", " href="),
        (
            "http://www.daisy.org/z3986/2005/dtbook/",
            "http://www.w3.org/1999/xhtml",
        ),
    ]
    .iter()
    .fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

fn markup(book: &Book, index: usize) -> Result<(String, bool)> {
    let section = &book.package.sections[index];
    Ok(match section.kind {
        SectionKind::Html => {
            let mut text = book.container.read_text(&section.href)?;
            if section.media_type == DTBOOK_TYPE {
                text = dtbook(&text);
            }
            match xml::prepare(&text) {
                Some(text) => (text.into_owned(), true),
                None => (text, false),
            }
        }
        SectionKind::Svg => {
            let text = book.container.read_text(&section.href)?;
            let start = text
                .find("<svg")
                .or_else(|| text.find(":svg").and_then(|at| text[..at].rfind('<')));
            let (before, drawing) = text.split_at(start.unwrap_or(text.len()));
            let sheets = before
                .split_inclusive("?>")
                .filter_map(|part| part.find("<?xml-stylesheet").map(|at| &part[at..]));
            (sheets.collect::<String>() + &wrap("", drawing), true)
        }
        SectionKind::Image => {
            let url = container::url(&section.href);
            let size = book
                .container
                .read(&section.href)
                .ok()
                .and_then(|bytes| pictures::size(&bytes))
                .map_or(String::new(), |(width, height)| {
                    format!("<meta name=\"viewport\" content=\"width={width}, height={height}\"/>")
                });
            let body = format!("<img src=\"{url}\" alt=\"\" style=\"display:block;width:100%;height:100%\"/>");
            (wrap(&size, &body), true)
        }
        SectionKind::Unsupported => (wrap("", UNSUPPORTED), true),
    })
}

fn parse(
    book: &Arc<Book>,
    index: usize,
    config: DocumentConfig,
    changes: Changes,
    broken: bool,
) -> Result<(HtmlDocument, Uses)> {
    let (text, is_xml) = match markup(book, index) {
        Err(Error::Missing(_)) => (wrap("", UNSUPPORTED), true),
        _ if broken => (wrap("", UNSUPPORTED), true),
        markup => markup?,
    };
    let mut uses = Uses::default();
    let text = css::rewrite_markup(&text, changes, &mut uses);
    let config = DocumentConfig {
        base_url: Some(container::url(&book.package.sections[index].href).to_string()),
        ..config
    };
    let mut doc = if is_xml {
        HtmlDocument::from_xml(&text, config)
    } else {
        HtmlDocument::from_html(&text, config)
    };
    limit_depth(&mut doc);
    embeds::apply(&mut doc, book);
    Ok((doc, uses))
}

fn limit_depth(doc: &mut BaseDocument) {
    let mut deep = Vec::new();
    let mut nodes = vec![(doc.root_node().id, 0)];
    while let Some((id, depth)) = nodes.pop() {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        if depth >= MAX_DEPTH {
            deep.extend(node.children.iter().copied());
        } else {
            nodes.extend(node.children.iter().map(|child| (*child, depth + 1)));
        }
    }
    if !deep.is_empty() {
        let mut mutator = doc.mutate();
        for id in deep {
            mutator.remove_node(id);
        }
    }
}

pub fn read_text(book: &Arc<Book>, index: usize) -> Result<(HtmlDocument, ChapterText)> {
    let (doc, _) = parse(book, index, DocumentConfig::default(), Changes::default(), false)?;
    let text = ChapterText::read(&doc);
    Ok((doc, text))
}

pub fn read_size(book: &Arc<Book>, index: usize, screen: Screen) -> Result<(f32, f32)> {
    let (doc, _) = parse(book, index, DocumentConfig::default(), Changes::default(), false)?;
    Ok(page_size(&doc, book.package.viewport.as_deref()).unwrap_or(screen.size()))
}

pub fn read_turn(book: &Arc<Book>, index: usize) -> Option<Turn> {
    let files = Files::of(book, Changes::default());
    let config = DocumentConfig {
        ua_stylesheets: vec![UserAgentStylesheet::parse(PROPERTIES)],
        net_provider: Some(files.clone()),
        ..Default::default()
    };
    let (mut doc, uses) = parse(book, index, config, Changes::default(), false).ok()?;
    let (_, skip) = Pictures::find(&mut doc, book, None);
    files.deliver(&skip);
    doc.handle_messages();
    let from_files = files.uses.lock().unwrap_or_else(PoisonError::into_inner).vertical;
    if !uses.vertical && !from_files {
        return None;
    }
    doc.resolve_stylist(0.0);
    Turn::find(&doc)
}

impl Chapter {
    pub fn load(book: &Arc<Book>, index: usize, frame: Frame, settings: &Settings, fonts: FontContext) -> Result<Self> {
        match Self::lay_out(book, index, frame, settings, fonts.clone(), None)? {
            Ok(chapter) => Ok(chapter),
            Err(turn) => {
                Self::lay_out(book, index, frame, settings, fonts, Some(turn))?.map_err(|_| Error::Broken(index))
            }
        }
    }

    fn lay_out(
        book: &Arc<Book>,
        index: usize,
        frame: Frame,
        settings: &Settings,
        fonts: FontContext,
        turn: Option<Turn>,
    ) -> Result<std::result::Result<Self, Turn>> {
        let Frame { screen, align, .. } = frame;
        let screen = turn.map_or(screen, |turn| turn.screen(screen));
        let (across, down) = match turn {
            None => (align, 0.5),
            Some(Turn::RightToLeft) => (0.5, 1.0 - align),
            Some(Turn::LeftToRight) => (0.5, align),
        };
        let section = &book.package.sections[index];
        let fixed = section.fixed || section.kind == SectionKind::Image;
        let align_text = settings.align().filter(|_| !fixed);
        let files = Files::of(
            book,
            Changes {
                align: align_text,
                turn,
            },
        );
        let density = screen.density.max(0.1);
        let mut margins = settings.margins;
        if frame.narrow {
            let side = frame.screen.width as f32 / density / 4.0;
            margins.left += side;
            margins.right += side;
        }
        let margins = turn.map_or(margins, |turn| turn.margins(margins));
        let scale = density * (settings.font_size / 16.0).clamp(0.25, 8.0);
        let scrolling = settings.scrolling(section);
        let scrolls = scrolling != Scrolling::No && (fixed || frame.note.is_some() || turn == frame.axis);
        let space = (screen.width as f32 - (margins.left + margins.right) * density).max(16.0);
        let width = match scrolls {
            true => space.min(LONGEST_LINE * settings.font_size * density).max(16.0),
            false => space,
        };
        let height = (screen.height as f32 - (margins.top + margins.bottom) * density).max(16.0);
        let scheme = if settings.theme.is_dark() && !fixed {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        };
        let viewport = Viewport::new(width as u32, height as u32, scale, scheme);
        let mut sheet = if fixed {
            Settings::fixed_stylesheet()
        } else {
            settings.stylesheet()
        };
        if section.media_type == DTBOOK_TYPE {
            sheet.push_str(settings::DTBOOK);
        }
        let config = DocumentConfig {
            viewport: Some(viewport),
            ua_stylesheets: vec![UserAgentStylesheet::default_sheet(), UserAgentStylesheet::parse(&sheet)],
            net_provider: Some(files.clone()),
            font_ctx: Some(fonts),
            html_parser_provider: Some(Arc::new(HtmlProvider)),
            ..Default::default()
        };
        stylo_static_prefs::set_pref!("layout.css.has-selector.enabled", true);
        let (mut doc, uses) = parse(book, index, config, files.changes, frame.broken)?;
        if let Some(class) = book.package.playing_class.as_deref().filter(|_| frame.playing) {
            let drawing = fixes::all(&doc, "body > svg").first().copied();
            let drawing = drawing.filter(|_| section.kind == SectionKind::Svg);
            let root = drawing.unwrap_or(doc.root_element().id);
            add_class(&mut doc, root, class);
        }
        *files.uses.lock().unwrap_or_else(PoisonError::into_inner) = uses;
        let mut chapter_scale = scale;
        let mut origin = match scrolls {
            true => ((margins.left * density + (space - width) / 2.0).floor(), 0.0),
            false => (margins.left * density, margins.top * density),
        };
        let size = page_size(&doc, book.package.viewport.as_deref()).filter(|_| fixed);
        let size = size.map(|(width, height)| {
            if turn.is_some() {
                (height, width)
            } else {
                (width, height)
            }
        });
        if fixed {
            let (width, height) = size.unwrap_or(screen.size());
            let wide = screen.width as f32 / width;
            let fit = if scrolls {
                wide
            } else {
                wide.min(screen.height as f32 / height)
            };
            chapter_scale = fit;
            origin = (
                ((screen.width as f32 - width * fit) * across).max(0.0).floor(),
                ((screen.height as f32 - height * fit) * down).max(0.0).floor(),
            );
            if scrolls {
                origin.1 = 0.0;
            }
            doc.set_viewport(Viewport::new(
                (width * fit).round() as u32,
                (height * fit).round() as u32,
                fit,
                scheme,
            ));
        }

        let mut text = ChapterText::read(&doc);
        if let Some(turn) = turn {
            turn::attributes(&mut doc);
            turn::drawings(&mut doc, turn);
            *files.drawn.lock().unwrap_or_else(PoisonError::into_inner) = pictures::drawn(&doc);
        }
        let (pictures, skip) = Pictures::find(&mut doc, book, turn);
        fixes::apply(&mut doc);
        drawings::prepare(&mut doc);
        files.deliver(&skip);
        doc.handle_messages();
        let uses = files.uses.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if uses.languages {
            mark_languages(&mut doc);
        }
        let sheets = std::mem::take(&mut *files.sheets.lock().unwrap_or_else(PoisonError::into_inner));
        fixes::style_drawings(&mut doc, sheets);
        doc.resolve_stylist(0.0);
        if turn.is_none()
            && uses.vertical
            && let Some(turn) = Turn::find(&doc)
        {
            return Ok(Err(turn));
        }
        generated::apply(&mut doc, book);
        boxes::apply(&mut doc, &text);
        fixes::scale_shifts(&mut doc);
        if let Some((start, end)) = frame.note {
            notes::isolate(&mut doc, &text, &(start..end));
            doc.resolve_stylist(0.0);
        }
        if uses.asian || turn.is_some() {
            signs::apply(&mut doc, &mut text, turn);
        }
        letters::override_directions(&mut doc);
        letters::expand_tabs(&mut doc, &mut text);
        if !fixed {
            if uses.vertical && turn.is_none() {
                fixes::mark_vertical(&mut doc);
            }
            if turn.is_none() {
                lines::tighten(&mut doc);
            }
            if settings.paragraph_spacing.is_some() {
                lines::space_paragraphs(&mut doc);
            }
            if settings.hyphenate {
                hyphenate(&mut doc, &mut text, settings.language.as_deref());
            }
        }
        if !uses.first_letters.is_empty() {
            letters::wrap_first_letters(&mut doc, &mut text, &uses.first_letters);
        }
        settle(&mut doc, &files, &skip);
        let mut changed = fixes::describe_missing_pictures(&mut doc);
        changed |= !fixed && fixes::shrink_wide_tables(&mut doc);
        if changed {
            settle(&mut doc, &files, &skip);
        }
        let shapes = match turn {
            None => shapes::find(&mut doc),
            Some(_) => Vec::new(),
        };
        if !shapes.is_empty() {
            settle(&mut doc, &files, &skip);
            shapes::apply(&mut doc, book, screen, shapes);
            settle(&mut doc, &files, &skip);
        }
        let mut lines = FirstLines::find(&mut doc, &mut text, &uses.first_lines);
        if !lines.is_empty() {
            settle(&mut doc, &files, &skip);
        }
        if letters::shrink_small_capitals(&mut doc, &mut text) {
            settle(&mut doc, &files, &skip);
        }
        for _ in 0..4 {
            if !lines.shorten(&mut doc, &text) {
                break;
            }
            settle(&mut doc, &files, &skip);
            if letters::restore_small_capitals(&mut doc) {
                settle(&mut doc, &files, &skip);
            }
        }

        if math::stretch(&mut doc) {
            settle(&mut doc, &files, &skip);
        }
        if drawings::place_overlays(&mut doc) {
            settle(&mut doc, &files, &skip);
        }

        if !fixed && turn.is_none() {
            lines::even_out(&mut doc, &text);
        }

        let whole = doc.viewport().window_size.1 as f32 / chapter_scale;
        let mut pages = if fixed && !scrolls {
            vec![Page {
                top: 0.0,
                bottom: whole,
                start: 0,
                end: text.len(),
                head: None,
                above: 0.0,
                height: 0,
            }]
        } else {
            let mut walk = Walk {
                doc: &doc,
                text: &text,
                page: height / chapter_scale,
                flow: Flow::default(),
                keep_from: None,
                placed: Vec::new(),
            };
            let root = doc.root_element();
            walk.flow.height = root.final_layout().size.height;
            walk.visit(root, 0.0);
            walk.add_placed();
            if size.is_some() {
                walk.flow.height = whole;
                walk.flow.atoms.retain(|atom| atom.top < whole);
                walk.flow
                    .atoms
                    .iter_mut()
                    .for_each(|atom| atom.bottom = atom.bottom.min(whole));
            }
            if scrolls {
                let margin = |size: f32| if fixed { 0 } else { (size * density).round() as u32 };
                let strip = Strip {
                    scale: chapter_scale,
                    height: screen.height,
                    above: margin(margins.top),
                    below: margin(margins.bottom),
                    fill: scrolling == Scrolling::Chapter && frame.note.is_none(),
                    crop: frame.note.is_some(),
                };
                walk.flow.cut_strip(strip, text.len())
            } else {
                let centered = section.centered && turn.is_some();
                walk.flow.paginate(height / chapter_scale, text.len(), centered)
            }
        };
        if !scrolls {
            for page in &mut pages {
                page.above = (page.above * chapter_scale).round();
                page.height = screen.height;
            }
        }
        pictures.hide_all(&mut doc);
        let drawings = Drawings::find(&doc, &text);
        let upright = Upright::read(&doc, turn);
        Ok(Ok(Self {
            doc,
            text,
            pages,
            screen,
            upright,
            has_signs: uses.asian,
            settings: settings.clone(),
            scale: chapter_scale,
            origin,
            fixed,
            scrolls,
            book: book.clone(),
            pictures,
            drawings,
            spoken: None,
            spoken_mark: None,
            spoken_node: None,
        }))
    }

    pub fn scrolls(&self) -> bool {
        self.scrolls
    }

    pub fn turn(&self) -> Option<Turn> {
        self.upright.turn
    }

    pub fn size(&self, page: usize) -> (u32, u32) {
        let (width, height) = (self.screen.width, self.pages[page].height);
        match self.upright.turn {
            Some(_) => (height, width),
            None => (width, height),
        }
    }

    fn turned(&self, page: usize, areas: Vec<Area>) -> Vec<Area> {
        let Some(turn) = self.upright.turn else {
            return areas;
        };
        let height = self.pages[page].height as f32;
        areas.into_iter().map(|area| turn.area(area, height)).collect()
    }

    fn inside(&self, page: usize, x: f32, y: f32) -> (f32, f32) {
        self.upright
            .turn
            .map_or((x, y), |turn| turn.point(x, y, self.pages[page].height as f32))
    }

    pub fn parts(&self, section: usize) -> Vec<Part> {
        let shown = |segment: &Segment| {
            segment.drawn
                || InlineBox::around(&self.doc, segment.node).is_some_and(|line_box| {
                    let start = segment.to_layout(segment.start);
                    let map = &line_box.text.offset_map;
                    map.layout_offset(segment.node.as_u64(), start).is_some()
                })
        };
        speech::read(&self.book, section, &self.doc, &self.text, &shown)
    }

    pub fn speak(&mut self, spoken: Option<Spoken>) {
        if self.spoken == spoken {
            return;
        }
        if let Some((node, class)) = self.spoken_node.take() {
            let name = fixes::name("class");
            match class {
                Some(class) => self.doc.mutate().set_attribute(node, name, &class),
                None => self.doc.mutate().clear_attribute(node, name),
            }
            self.doc.resolve_stylist(0.0);
        }
        self.spoken_mark = spoken.as_ref().map(|spoken| Mark {
            section: spoken.section,
            range: spoken.range.clone(),
            color: spoken.color,
        });
        let element = spoken.as_ref().and_then(|spoken| spoken.element.as_deref());
        let node = element.and_then(|id| target(&self.doc, id));
        if let (Some(node), Some(class)) = (node, self.book.package.spoken_class.clone()) {
            let before = look(&self.doc, node);
            self.spoken_node = Some((node, add_class(&mut self.doc, node, &class)));
            self.doc.resolve_stylist(0.0);
            let after = look(&self.doc, node);
            let drawn = self.text.segments_in(&self.text.element(node).unwrap_or_default());
            if drawn.iter().any(|segment| segment.drawn) {
                if let (Some(mark), Some([_, [r, g, b, 255]])) = (&mut self.spoken_mark, after) {
                    mark.color = u32::from_be_bytes([0, r, g, b]);
                }
            } else if before != after {
                self.spoken_mark = None;
            }
        }
        self.spoken = spoken;
    }

    pub fn document(&self) -> &BaseDocument {
        &self.doc
    }

    fn top(&self, page: &Page) -> f32 {
        self.origin.1 + page.above + (page.head_height() * self.scale).round()
    }

    fn to_screen(&self, page: &Page, x: f32, y: f32) -> (f32, f32) {
        (
            self.origin.0 + x * self.scale,
            self.top(page) + (y - page.top) * self.scale,
        )
    }

    fn on_page(&self, page: &Page, x: f32, y: f32) -> Option<(f32, f32)> {
        let x = (x - self.origin.0) / self.scale;
        let below = (y - self.top(page)) / self.scale;
        let y = match page.head {
            Some((_, bottom)) if below < 0.0 => bottom + below,
            _ => page.top + below,
        };
        let inside = |top, bottom| y >= top && y < bottom;
        let on_page = inside(page.top, page.bottom) || page.head.is_some_and(|(top, bottom)| inside(top, bottom));
        on_page.then_some((x, y))
    }

    fn area(&self, page: &Page, place: Rect) -> Area {
        let (x, y) = self.to_screen(page, place.x0 as f32, place.y0 as f32);
        Area {
            x,
            y,
            width: place.width() as f32 * self.scale,
            height: place.height() as f32 * self.scale,
        }
    }

    fn drawn_areas(&self, page: &Page, places: impl Iterator<Item = Rect>) -> Vec<Area> {
        places
            .filter(|place| (page.top..page.bottom).contains(&(place.center().y as f32)))
            .map(|place| self.area(page, place))
            .collect()
    }

    pub fn areas(&self, page: usize, range: &Range<usize>) -> Vec<Area> {
        self.turned(page, self.places(page, range))
    }

    pub fn shade(&self, page: usize, range: &Range<usize>) -> Shade {
        let slice = &self.pages[page];
        let letters = self.text.raw.get(range.clone()).unwrap_or_default();
        let letter = |(at, c): (usize, char)| {
            let from = range.start + at;
            from..from + c.len_utf8()
        };
        let edge = |letter: Range<usize>, is_end: bool| {
            let mut found = None;
            self.letters(&self.pages[page], &letter, |area, is_rtl| {
                if area.width > 0.5 {
                    let x = if is_rtl == is_end { area.x } else { area.x + area.width };
                    found = Some(Area { x, width: 0.0, ..area });
                }
            });
            found
        };
        let start = letters
            .char_indices()
            .take(MAX_HIDDEN)
            .filter(|_| (slice.start..slice.end).contains(&range.start))
            .find_map(|found| edge(letter(found), false));
        let end = letters
            .char_indices()
            .rev()
            .take(MAX_HIDDEN)
            .filter(|_| range.end > slice.start && range.end <= slice.end)
            .find_map(|found| edge(letter(found), true));
        let turned = |area: Option<Area>| self.turned(page, area.into_iter().collect()).pop();
        let sharp = |area: Area| {
            let (x, y) = (area.x.round(), area.y.round());
            Area {
                x,
                y,
                width: (area.x + area.width).round() - x,
                height: (area.y + area.height).round() - y,
            }
        };
        Shade {
            areas: self.areas(page, range).into_iter().map(sharp).collect(),
            start: turned(start).map(sharp),
            end: turned(end).map(sharp),
        }
    }

    fn places(&self, page: usize, range: &Range<usize>) -> Vec<Area> {
        let page = &self.pages[page];
        let mut areas: Vec<Area> = Vec::new();
        self.letters(page, range, |area, _| join(&mut areas, area));
        for (_, node) in self.text.objects.iter().filter(|(start, _)| range.contains(start)) {
            let node = self.doc.get_node(*node);
            if let Some(control) = node.filter(|node| node.attr(LocalName::from(embeds::MEDIA)).is_some()) {
                let (position, size) = (control.absolute_position(0.0, 0.0), control.final_layout().size);
                let corner = Point::new(position.x as f64, position.y as f64);
                let place = Rect::from_origin_size(corner, (size.width as f64, size.height as f64));
                areas.extend(self.drawn_areas(page, std::iter::once(place)));
            }
        }
        areas.retain(|area| area.width > 0.5);
        let top = self.top(page);
        close_gaps(&mut areas, top, top + (page.bottom - page.top) * self.scale);
        areas
    }

    fn letters(&self, page: &Page, range: &Range<usize>, mut found: impl FnMut(Area, bool)) {
        for segment in self.text.segments_in(range) {
            if segment.drawn {
                let part = segment.start.max(range.start)..(segment.start + segment.len).min(range.end);
                for area in self.drawn_areas(page, self.drawings.areas(&part)) {
                    found(area, false);
                }
                continue;
            }
            let Some(line_box) = InlineBox::around(&self.doc, segment.node) else {
                continue;
            };
            if signs::is_combined(&self.doc, line_box.node)
                && let Some(node) = self.doc.get_node(line_box.node)
            {
                let size = node.final_layout().size;
                let whole = Rect::new(0.0, 0.0, size.width as f64, size.height as f64);
                let whole = place(&self.doc, node).transform_rect_bbox(whole);
                for area in self.drawn_areas(page, std::iter::once(whole)) {
                    found(area, false);
                }
                continue;
            }
            let layout = &line_box.text.layout;
            let position = |offset: usize| {
                line_box
                    .text
                    .offset_map
                    .layout_offset(segment.node.as_u64(), segment.to_layout(offset))
            };
            let (Some(start), Some(end)) = (position(range.start), position(range.end)) else {
                continue;
            };
            if start >= end {
                continue;
            }
            let scale = layout.scale();
            for line in layout.lines() {
                let text = line.text_range();
                if text.end <= start || text.start >= end {
                    continue;
                }
                let metrics = line.metrics();
                let mut advance = metrics.offset + metrics.inline_min_coord;
                let (left, right) = match layout.is_rtl() {
                    true => (metrics.hanging_advance, 0.0),
                    false => (0.0, metrics.hanging_advance),
                };
                let first = metrics.inline_min_coord.min(advance + left);
                let last = metrics.inline_max_coord.max(advance + metrics.advance - right);
                let edge = |x: f32| x.max(first).min(last);
                let top = metrics.block_min_coord.min(metrics.content_block_min_coord);
                let bottom = metrics.block_max_coord.max(metrics.content_block_max_coord);
                let (top, bottom) = (top / scale, bottom / scale);
                let middle = line_box.rect(0.0, top, 0.0, bottom).center().y as f32;
                if middle < page.top || middle > page.bottom {
                    continue;
                }
                for cluster in line.runs().flat_map(|run| run.visual_clusters()) {
                    let left = edge(advance);
                    advance += cluster.advance();
                    if !(start..end).contains(&cluster.text_range().start) {
                        continue;
                    }
                    let place = line_box.rect(left / scale, top, edge(advance) / scale, bottom);
                    found(self.area(page, place), cluster.is_rtl());
                }
            }
        }
    }

    pub fn hit(&self, page: usize, x: f32, y: f32) -> Option<Hit> {
        let (x, y) = self.inside(page, x, y);
        let (x, y) = self.on_page(&self.pages[page], x, y)?;
        let hit = self.doc.hit(x, y);
        let mut node = hit.as_ref().and_then(|hit| self.doc.get_node(hit.node_id));
        if node.is_some_and(|node| fixes::tag(node) == "svg") {
            let link = self.drawings.link_at(Point::new(x as f64, y as f64));
            node = link.and_then(|link| self.doc.get_node(link)).or(node);
        }
        while let Some(current) = node {
            if let Some(element) = current.element_data() {
                if element.is_link() || fixes::tag(current) == "a" && element.svg_href().is_some() {
                    let href = element.svg_href().unwrap_or_default();
                    let note = element.attrs().iter().any(|attribute| {
                        (&*attribute.name.local == "type"
                            && attribute.value.split_ascii_whitespace().any(|v| v == "noteref"))
                            || (&*attribute.name.local == "role" && attribute.value.as_str() == "doc-noteref")
                    });
                    return Some(Hit::Link {
                        href: href.to_string(),
                        note,
                        offset: self.text.element(current.id).map_or(0, |range| range.start),
                    });
                }
                if let Some(path) = element.attr(LocalName::from(embeds::MEDIA)) {
                    return Some(Hit::Sound {
                        path: path.to_string(),
                        range: self.text.element(current.id).unwrap_or_default(),
                    });
                }
                if element.name.local == blitz_dom::local_name!("img") {
                    let source = element.attr(blitz_dom::local_name!("src")).unwrap_or_default();
                    let base = container::path(self.doc.base_url()).unwrap_or_default();
                    if let Some(path) = container::resolve(&base, source).as_ref().and_then(container::path) {
                        return Some(Hit::Image {
                            path,
                            alt: element
                                .attr(blitz_dom::local_name!("alt"))
                                .unwrap_or_default()
                                .to_string(),
                        });
                    }
                }
            }
            node = current.parent.and_then(|id| self.doc.get_node(id));
        }
        self.offset_at(page, x, y).map(|offset| Hit::Text { offset })
    }

    pub fn line_at(&self, page: usize, offset: usize) -> u32 {
        if !self.scrolls || offset == 0 {
            return 0;
        }
        let areas = self.places(page, &(offset..offset + 1));
        areas.first().map_or(0, |area| area.y.max(0.0) as u32)
    }

    pub fn links(&self, page: usize) -> Vec<Area> {
        let slice = &self.pages[page];
        let find = |selector: &str| {
            let found = self.doc.query_selector_all(selector);
            found.map(|found| found.to_vec()).unwrap_or_default()
        };
        let ranges = find("a[href]")
            .into_iter()
            .filter_map(|id| self.text.element(id))
            .filter(|range| range.start < slice.end && range.end > slice.start);
        let mut areas: Vec<Area> = ranges.flat_map(|range| self.places(page, &range)).collect();
        for node in ["a[href] img", "a[href] svg", "img[data-media]"]
            .into_iter()
            .flat_map(find)
            .filter_map(|id| self.doc.get_node(id))
        {
            let (position, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
            if position.y < slice.bottom && position.y + size.height > slice.top {
                let (x, y) = self.to_screen(slice, position.x, position.y);
                areas.push(Area {
                    x,
                    y,
                    width: size.width * self.scale,
                    height: size.height * self.scale,
                });
            }
        }
        areas.extend(self.drawn_areas(slice, self.drawings.links()));
        self.turned(page, areas)
    }

    pub fn offset_near(&self, page: usize, x: f32, y: f32) -> Option<usize> {
        let slice = &self.pages[page];
        let (x, y) = self.inside(page, x, y);
        let top = self.top(slice);
        let y = y.clamp(top, top + (slice.bottom - slice.top) * self.scale - 1.0);
        let (x, y) = self.on_page(slice, x, y)?;
        self.offset_at(page, x, y).or_else(|| {
            let mut closest: Option<(f32, NodeId, f32)> = None;
            for segment in self.text.segments_in(&(slice.start..slice.end)) {
                let Some(line_box) = InlineBox::around(&self.doc, segment.node) else {
                    continue;
                };
                for line in line_box.text.layout.lines() {
                    let metrics = line.metrics();
                    let scale = line_box.text.layout.scale();
                    let (top, bottom) = (metrics.block_min_coord / scale, metrics.block_max_coord / scale);
                    let place = line_box.rect(0.0, top, 0.0, bottom);
                    let (top, bottom) = (place.y0 as f32, place.y1 as f32);
                    if top < slice.top - 0.5 || bottom > slice.bottom + 0.5 {
                        continue;
                    }
                    let distance = (top - y).max(y - bottom).max(0.0);
                    if closest.as_ref().is_none_or(|(best, ..)| distance < *best) {
                        closest = Some((distance, line_box.node, (top + bottom) / 2.0));
                    }
                }
            }
            let (_, node, y) = closest?;
            self.offset_in(self.doc.get_node(node)?, x, y)
        })
    }

    fn offset_at(&self, _page: usize, x: f32, y: f32) -> Option<usize> {
        let node = self.doc.get_node(self.doc.hit(x, y)?.node_id)?;
        if fixes::tag(node) == "svg"
            && let Some(offset) = self.drawings.offset_at(Point::new(x as f64, y as f64))
        {
            return Some(offset);
        }
        self.offset_in(node.inline_root_ancestor()?, x, y)
    }

    fn offset_in(&self, root: &Node, x: f32, y: f32) -> Option<usize> {
        let line_box = InlineBox::new(&self.doc, root)?;
        let point = line_box.place.inverse() * Point::new(x as f64, y as f64);
        let at = root.text_offset_at_point(point.x as f32, point.y as f32 + line_box.text.block_offset)?;
        let (node, source) = line_box.text.offset_map.source_position(at, Affinity::Downstream)?;
        self.text.offset(NodeId::from_u64(node), source)
    }

    pub fn blocks(&self, page: usize) -> Vec<(Area, String)> {
        let slice = &self.pages[page];
        let range = slice.start..slice.end;
        let mut blocks: Vec<(NodeId, Range<usize>)> = Vec::new();
        for segment in self.text.segments_in(&range) {
            if self.text.reading_at(segment.start).is_some() {
                continue;
            }
            let root = match segment.drawn {
                true => self.doc.get_node(segment.node).and_then(|node| node.parent),
                false => {
                    let mut above = std::iter::successors(self.doc.get_node(segment.node), |node| node.parent_node());
                    let ruby = above.find(|node| fixes::tag(node) == "ruby");
                    InlineBox::around(&self.doc, ruby.map_or(segment.node, |ruby| ruby.id))
                        .map(|line_box| line_box.node)
                }
            };
            let Some(root) = root else {
                continue;
            };
            let part = segment.start.max(range.start)..(segment.start + segment.len).min(range.end);
            match blocks.last_mut() {
                Some((node, range)) if *node == root => range.end = part.end,
                _ => blocks.push((root, part)),
            }
        }
        blocks
            .into_iter()
            .filter_map(|(_, range)| {
                let text = self.text.plain(range.clone());
                let area = self.areas(page, &range).into_iter().reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Area {
                        x,
                        y,
                        width: (a.x + a.width).max(b.x + b.width) - x,
                        height: (a.y + a.height).max(b.y + b.height) - y,
                    }
                })?;
                (!text.is_empty()).then_some((area, text))
            })
            .collect()
    }

    pub fn render(&mut self, page: usize, marks: &[Mark]) -> Vec<u8> {
        let slice = self.pages[page].clone();
        let areas: Vec<(Vec<Area>, u32)> = marks
            .iter()
            .chain(&self.spoken_mark)
            .filter(|mark| mark.range.start < slice.end && mark.range.end > slice.start)
            .map(|mark| (self.places(page, &mark.range), mark.color))
            .collect();
        let size = self.size(page);
        let (width, height) = (self.screen.width, slice.height);
        let origin = (self.origin.0, self.top(&slice));
        let space = height as f32 - origin.1.min(height as f32);
        let content = if self.scrolls || page + 1 == self.pages.len() && !self.fixed {
            space
        } else {
            ((slice.bottom - slice.top) * self.scale).floor().min(space)
        };
        let background = self.background();
        let dark = {
            let [r, g, b, _] = background.to_rgba8().to_u8_array().map(u32::from);
            r * 299 + g * 587 + b * 114 < 128_000
        };
        let scale = self.scale;
        let mut drawn = match self.settings.hyphenate {
            true => self.hyphens(&slice),
            false => Vec::new(),
        };
        let mut marks = Vec::new();
        if self.has_signs {
            drawn.extend(self.combined(&slice));
            marks = self.emphasis(&slice);
        }
        self.doc.set_viewport_scroll(blitz_dom::Point {
            x: 0.0,
            y: slice.top as f64,
        });
        let content_width = if self.fixed {
            self.doc.viewport().window_size.0
        } else {
            width - origin.0 as u32
        };
        let doc: &mut BaseDocument = &mut self.doc;
        let mut shown = self
            .pictures
            .show(doc, &self.book, self.screen, slice.top, slice.bottom);
        if let Some((top, bottom)) = slice.head {
            shown.extend(self.pictures.show(doc, &self.book, self.screen, top, bottom));
        }
        let head_origin = self.origin.1;
        let mut buffer = vec![0; width as usize * height as usize * 4];
        let upright = &self.upright;
        VelloCpuImageRenderer::new(size.0, size.1).render(
            |scene| {
                let scene = &mut Painter::new(scene, upright, height);
                let screen = Rect::new(0.0, 0.0, width as f64, height as f64);
                let aa = AntiAliasing::Enabled;
                scene.fill(Fill::NonZero, Affine::IDENTITY, background, None, &screen, aa);
                if let Some((from, _)) = slice.head {
                    let (from_y, to_y) = (head_origin as f64, origin.1 as f64);
                    let clip = Rect::new(0.0, from_y, width as f64, to_y);
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip);
                    let scroll = blitz_dom::Point { x: 0.0, y: from as f64 };
                    let back = blitz_dom::Point {
                        x: 0.0,
                        y: slice.top as f64,
                    };
                    doc.set_viewport_scroll(scroll);
                    blitz_paint::paint_scene(
                        scene,
                        doc,
                        1.0,
                        content_width,
                        (to_y - from_y) as u32,
                        origin.0 as u32,
                        head_origin as u32,
                    );
                    doc.set_viewport_scroll(back);
                    scene.pop_layer();
                }
                let top = origin.1 as f64;
                let clip = if self.fixed {
                    let left = origin.0 as f64;
                    Rect::new(left, top, left + content_width as f64, top + content as f64)
                } else {
                    Rect::new(0.0, top, width as f64, top + content as f64)
                };
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip);
                if self.fixed {
                    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::WHITE, None, &clip, aa);
                }
                blitz_paint::paint_scene(
                    scene,
                    doc,
                    1.0,
                    content_width,
                    content as u32,
                    origin.0 as u32,
                    origin.1 as u32,
                );
                let place = Affine::translate(((origin.0 as u32) as f64, (origin.1 as u32) as f64))
                    * Affine::scale(scale as f64)
                    * Affine::translate((0.0, -slice.top as f64));
                for (path, color) in &marks {
                    scene.fill(Fill::NonZero, place, *color, None, path, aa);
                }
                for found in &drawn {
                    let [a, b, c, d, x, y] = found.place.as_coeffs();
                    let transform = Affine::new([
                        a,
                        b,
                        c,
                        d,
                        (origin.0 as u32) as f64 + x * scale as f64,
                        (origin.1 as u32) as f64 + (y - slice.top as f64) * scale as f64,
                    ]);
                    scene.draw_glyphs(
                        &found.font,
                        found.size,
                        GlyphPixelSnap::None,
                        &found.coords,
                        kurbo::Vec2::ZERO,
                        Fill::NonZero,
                        found.color,
                        1.0,
                        transform,
                        found.skew,
                        found.glyphs.iter().copied(),
                        aa,
                    );
                }
                let mix = if dark { Mix::Screen } else { Mix::Multiply };
                for (areas, color) in &areas {
                    let [_, r, g, b] = color.to_be_bytes();
                    scene.push_layer(
                        Fill::NonZero,
                        BlendMode::new(mix, Compose::SrcOver),
                        if dark { 0.45 } else { 1.0 },
                        Affine::IDENTITY,
                        &screen,
                        None,
                        None,
                    );
                    for area in areas {
                        let area = Rect::new(
                            area.x as f64,
                            area.y as f64,
                            (area.x + area.width) as f64,
                            (area.y + area.height) as f64,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgb8(r, g, b),
                            None,
                            &area,
                            aa,
                        );
                    }
                    scene.pop_layer();
                }
                scene.pop_layer();
            },
            &mut buffer,
        );
        self.doc.set_viewport_scroll(blitz_dom::Point::ZERO);
        Pictures::hide(&mut self.doc, shown);
        buffer
    }

    pub fn background(&self) -> Color {
        if self.fixed {
            return color(self.settings.theme.background);
        }
        let root = self.doc.root_element();
        std::iter::once(root)
            .chain(self.doc.find_body_node())
            .filter_map(|node| {
                let styles = node.primary_styles()?;
                let color = styles
                    .get_background_color()
                    .resolve_to_absolute(&styles.clone_color())
                    .into_srgb_legacy();
                let [r, g, b, a] = color
                    .raw_components()
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                (a == 255).then(|| Color::from_rgb8(r, g, b))
            })
            .next()
            .unwrap_or_else(|| color(self.settings.theme.background))
    }

    fn emphasis(&self, slice: &Page) -> Vec<(BezPath, Color)> {
        let mut marks = Vec::new();
        let mut known: HashMap<NodeId, Option<Emphasis>> = HashMap::new();
        for segment in self.text.segments_in(&(slice.start..slice.end)) {
            let Some(parent) = self.doc.get_node(segment.node).and_then(Node::parent_node) else {
                continue;
            };
            let emphasis = known
                .entry(parent.id)
                .or_insert_with(|| Emphasis::of(parent, self.upright.turn));
            let (Some(emphasis), Some(line_box)) = (emphasis, InlineBox::around(&self.doc, segment.node)) else {
                continue;
            };
            let map = &line_box.text.offset_map;
            let position = |offset| map.layout_offset(segment.node.as_u64(), segment.to_layout(offset));
            let ends = position(segment.start).zip(position(segment.start + segment.len));
            let Some((start, end)) = ends else {
                continue;
            };
            let scale = line_box.text.layout.scale();
            for line in line_box.text.layout.lines() {
                let text = line.text_range();
                let metrics = line.metrics();
                let baseline = metrics.baseline / scale;
                let y = line_box.rect(0.0, baseline, 0.0, baseline).y0 as f32;
                if text.end <= start || text.start >= end || !(slice.top..slice.bottom).contains(&y) {
                    continue;
                }
                let mut advance = metrics.offset + metrics.inline_min_coord;
                for item in line.runs() {
                    let size = (item.font_size() / scale) as f64;
                    for cluster in item.visual_clusters() {
                        let middle = advance + cluster.advance() / 2.0;
                        advance += cluster.advance();
                        let range = cluster.text_range();
                        let c = line_box.text.text[range.clone()].chars().next();
                        if !(start..end).contains(&range.start) || !c.is_some_and(Emphasis::marks) {
                            continue;
                        }
                        let place = Affine::translate(((middle / scale) as f64, baseline as f64));
                        let path = emphasis.path(item.font(), size, self.upright.turn);
                        marks.push((line_box.place * place * path, emphasis.color));
                    }
                }
            }
        }
        marks
    }

    fn combined(&self, slice: &Page) -> Vec<Drawn> {
        let mut drawn = Vec::new();
        let mut last = None;
        for segment in self.text.segments_in(&(slice.start..slice.end)) {
            let Some(line_box) = InlineBox::around(&self.doc, segment.node) else {
                continue;
            };
            if last.replace(line_box.node) == Some(line_box.node) || !signs::is_combined(&self.doc, line_box.node) {
                continue;
            }
            let (Some(line), Some(node)) = (line_box.text.layout.lines().next(), self.doc.get_node(line_box.node))
            else {
                continue;
            };
            let runs = line.items().filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(run),
                _ => None,
            });
            let runs: Vec<_> = runs.collect();
            let (Some(first), Some(end)) = (runs.first(), runs.last()) else {
                continue;
            };
            let scale = line_box.text.layout.scale();
            let start = first.offset();
            let width = (end.offset() + end.advance() - start) / scale;
            let size = node.final_layout().size;
            let center =
                place(&self.doc, node) * Affine::translate((size.width as f64 / 2.0, size.height as f64 / 2.0));
            let squeeze = (size.width / width.max(0.1)).min(1.0) as f64;
            for run in &runs {
                let Some(color) = self.doc.get_node(run.style().brush.id).and_then(text_color) else {
                    continue;
                };
                let size = run.run().font_size();
                let middle = upright::CENTER * (size / scale) as f64;
                let left = ((run.offset() - start) / scale - width / 2.0) as f64;
                let turned = upright::counter(self.upright.turn) * Affine::scale_non_uniform(squeeze, 1.0);
                let from = match self.upright.turn {
                    Some(Turn::LeftToRight) => Affine::new([1.0, 0.0, 0.0, -1.0, left, -middle]),
                    _ => Affine::translate((left, middle)),
                };
                let mut found = Drawn::of(run, center * turned * from);
                found.color = color.with_alpha(upright::SIDEWAYS);
                let (x, y) = (run.offset(), run.baseline());
                found.glyphs.extend(run.positioned_glyphs().map(|glyph| Glyph {
                    id: glyph.id,
                    x: glyph.x - x,
                    y: glyph.y - y,
                }));
                drawn.push(found);
            }
        }
        drawn
    }

    fn hyphens(&self, slice: &Page) -> Vec<Drawn> {
        let mut hyphens = Vec::new();
        let mut last = None;
        for segment in self.text.segments_in(&(slice.start..slice.end)) {
            let Some(line_box) = InlineBox::around(&self.doc, segment.node) else {
                continue;
            };
            if last.replace(line_box.node) == Some(line_box.node) {
                continue;
            }
            let layout = &line_box.text.layout;
            let scale = layout.scale();
            for line in layout.lines() {
                let metrics = line.metrics();
                let (top, bottom) = (metrics.block_min_coord / scale, metrics.block_max_coord / scale);
                let middle = line_box.rect(0.0, top, 0.0, bottom).center().y as f32;
                if middle < slice.top || middle > slice.bottom || line.break_reason() == BreakReason::None {
                    continue;
                }
                if !line_box.text.text[..line.text_range().end].ends_with('\u{ad}') {
                    continue;
                }
                let runs = line.items().filter_map(|item| match item {
                    PositionedLayoutItem::GlyphRun(run) => Some(run),
                    _ => None,
                });
                let runs: Vec<_> = runs.collect();
                let Some(end) = runs.last().map(|run| run.offset() + run.advance()) else {
                    continue;
                };
                let found = runs
                    .iter()
                    .rev()
                    .find_map(|run| Some((run, hyphen_glyph(run.run().font())?)));
                let Some((run, glyph)) = found else {
                    continue;
                };
                let id = run.style().brush.id;
                let Some(color) = self.doc.get_node(id).and_then(text_color) else {
                    continue;
                };
                let end = Affine::translate(((end / scale) as f64, (run.baseline() / scale) as f64));
                let mut hyphen = Drawn::of(run, line_box.place * end);
                hyphen.color = color;
                hyphen.glyphs.push(Glyph {
                    id: glyph,
                    x: 0.0,
                    y: 0.0,
                });
                hyphens.push(hyphen);
            }
        }
        hyphens
    }
}

struct Drawn {
    place: Affine,
    size: f32,
    coords: Vec<NormalizedCoord>,
    skew: Option<Affine>,
    font: peniko::FontData,
    glyphs: Vec<Glyph>,
    color: Color,
}

impl Drawn {
    fn of(run: &GlyphRun<'_, TextBrush>, place: Affine) -> Self {
        let skew = run.run().synthesis().skew();
        Self {
            place,
            size: run.run().font_size(),
            coords: run.run().normalized_coords().iter().map(|c| c.to_bits()).collect(),
            skew: skew.map(|angle| Affine::skew(-angle.to_radians().tan() as f64, 0.0)),
            font: run.run().font().clone(),
            glyphs: Vec::new(),
            color: Color::BLACK,
        }
    }
}

fn hyphen_glyph(font: &peniko::FontData) -> Option<u32> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let map = font.charmap();
    map.map('\u{2010}').or_else(|| map.map('-')).map(|glyph| glyph.to_u32())
}

pub fn text_color(node: &Node) -> Option<Color> {
    let node = match node.is_text_node() {
        true => node.parent_node()?,
        false => node,
    };
    let color = node.primary_styles()?.clone_color().into_srgb_legacy();
    Some(Color::new(*color.raw_components()))
}

fn look(doc: &BaseDocument, node: NodeId) -> Option<[[u8; 4]; 2]> {
    let node = doc.get_node(node)?;
    let styles = node.primary_styles()?;
    let text = styles.clone_color();
    let background = styles.get_background_color().resolve_to_absolute(&text);
    Some([text, background].map(|color| {
        let color = color.into_srgb_legacy();
        color
            .raw_components()
            .map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8)
    }))
}

fn add_class(doc: &mut BaseDocument, node: NodeId, class: &str) -> Option<String> {
    let before = doc
        .get_node(node)
        .and_then(|node| node.attr(blitz_dom::local_name!("class")))
        .map(str::to_string);
    let classes = format!("{} {class}", before.as_deref().unwrap_or_default());
    doc.mutate().set_attribute(node, fixes::name("class"), classes.trim());
    before
}

fn color(rgb: u32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

pub fn target(doc: &BaseDocument, id: &str) -> Option<NodeId> {
    doc.get_fragment_target(id).or_else(|| {
        let id = percent_encoding::percent_decode_str(id).decode_utf8().ok()?;
        doc.get_fragment_target(&id)
    })
}

pub fn fragment(doc: &BaseDocument, text: &ChapterText, id: &str) -> Option<usize> {
    text.element(target(doc, id)?).map(|range| range.start)
}

fn join(areas: &mut Vec<Area>, area: Area) {
    match areas.last_mut() {
        Some(last)
            if (last.y - area.y).abs() < 1.0
                && (last.height - area.height).abs() < 1.0
                && (last.x + last.width - area.x).abs() < 1.0 =>
        {
            last.width = area.x + area.width - last.x;
        }
        _ => areas.push(area),
    }
}

fn close_gaps(areas: &mut [Area], top: f32, bottom: f32) {
    for area in areas.iter_mut().filter(|area| (area.y - top).abs() < ROUNDED) {
        area.height += area.y - top;
        area.y = top;
    }
    for index in 0..areas.len() {
        let Area { y, height, .. } = areas[index];
        let mut below = areas[index + 1..].iter().map(|area| area.y).chain([bottom]);
        if let Some(end) = below.find(|end| (end - y - height).abs() < ROUNDED) {
            areas[index].height = end - y;
        }
    }
}

pub fn place(doc: &BaseDocument, node: &Node) -> Affine {
    let scale = doc.viewport().scale() as f64;
    let mut transform = Affine::IDENTITY;
    let mut current = Some(node);
    while let Some(node) = current {
        let location = node.final_layout().location;
        let scroll = node.scroll_offset();
        let own = node.transform().as_deref().map_or(Affine::IDENTITY, |own| {
            let [a, b, c, d, x, y] = own.as_coeffs();
            Affine::new([a, b, c, d, x / scale, y / scale])
        });
        transform = Affine::translate((location.x as f64, location.y as f64))
            * own
            * Affine::translate((-scroll.x, -scroll.y))
            * transform;
        current = node.containing_block().and_then(|id| doc.get_node(id));
    }
    transform
}

pub struct InlineBox<'a> {
    pub node: NodeId,
    pub text: &'a TextLayout,
    place: Affine,
}

impl<'a> InlineBox<'a> {
    fn new(doc: &BaseDocument, root: &'a Node) -> Option<Self> {
        let text = root.element_data()?.inline_layout_data.as_deref()?;
        let layout = root.final_layout();
        let x = layout.border.left + layout.padding.left + text.content_box_subpixel_offset.x;
        let y = layout.border.top + layout.padding.top + text.content_box_subpixel_offset.y + text.block_offset;
        Some(Self {
            node: root.id,
            text,
            place: place(doc, root) * Affine::translate((x as f64, y as f64)),
        })
    }

    pub fn rect(&self, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        let rect = Rect::new(left as f64, top as f64, right as f64, bottom as f64);
        self.place.transform_rect_bbox(rect)
    }

    pub fn around(doc: &'a BaseDocument, node: NodeId) -> Option<Self> {
        let mut node = doc.get_node(node)?;
        if node.is_text_node() && node.layout_parent.get().is_none() {
            node = node.parent_node()?;
        }
        Self::new(doc, node.inline_root_ancestor()?)
    }
}

fn edge(styles: &ComputedValues, border: f32, padding: f32) -> f32 {
    let color = styles.clone_color();
    let background = styles.get_background_color().resolve_to_absolute(&color);
    match border > 0.0 || background.alpha > 0.0 {
        true => border + padding,
        false => 0.0,
    }
}

struct Walk<'a> {
    doc: &'a BaseDocument,
    text: &'a ChapterText,
    page: f32,
    flow: Flow,
    keep_from: Option<f32>,
    placed: Vec<NodeId>,
}

impl Walk<'_> {
    fn atom(&mut self, top: f32, bottom: f32, offset: usize) {
        if let Some(from) = self.keep_from.take() {
            self.flow.keep.push((from, bottom));
        }
        self.flow.atoms.push(Atom { top, bottom, offset });
    }

    fn visit(&mut self, node: &Node, parent: f32) {
        let layout = *node.final_layout();
        let top = parent + layout.location.y;
        let bottom = top + layout.size.height;
        let Some(element) = node.element_data() else {
            return;
        };
        let styles = node.primary_styles();
        let value = |name: &str| {
            styles
                .as_deref()
                .filter(|_| !node.is_anonymous())
                .and_then(|styles| custom(styles, name))
                .map(|value| value.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let forced = |value: &str| {
            matches!(
                value,
                "always" | "page" | "left" | "right" | "recto" | "verso" | "column" | "all"
            )
        };
        let break_before = value("break-before");
        if forced(&break_before) {
            let previous = self.flow.atoms.iter().rev().take(64).map(|atom| atom.bottom);
            let previous = previous.fold(0.0, f32::max);
            self.flow.breaks.push((top - layout.margin.top.max(0.0)).max(previous));
            self.keep_from = None;
        } else if break_before.starts_with("avoid")
            && let Some(last) = self.flow.atoms.last()
        {
            self.keep_from = Some(last.top);
        }
        if value("break-inside").starts_with("avoid") && bottom - top <= self.page {
            self.flow.keep.push((top, bottom));
        }

        let first_atom = self.flow.atoms.len();
        let (above, below) = match styles.as_deref().filter(|_| !node.is_anonymous()) {
            Some(styles) => (
                edge(styles, layout.border.top, layout.padding.top),
                edge(styles, layout.border.bottom, layout.padding.bottom),
            ),
            None => (0.0, 0.0),
        };
        if above > 0.0 {
            let offset = self.text.element(node.id).map_or(0, |range| range.start);
            self.flow.atoms.push(Atom {
                top,
                bottom: top + above,
                offset,
            });
            self.keep_from.get_or_insert(top);
        }
        let children = node.layout_children.borrow().clone().unwrap_or_default();
        if node.flags.is_inline_root() {
            self.lines(node, top + layout.border.top + layout.padding.top, &value);
        } else if children.is_empty() && layout.size.height > 0.0 {
            let is_object = matches!(
                element.name.local.as_ref(),
                "img" | "svg" | "canvas" | "video" | "iframe" | "input" | "button" | "textarea" | "hr"
            );
            if is_object {
                let offset = self.text.element(node.id).map_or(0, |range| range.start);
                self.atom(top, bottom, offset);
            }
        } else {
            let mut rows: HashMap<NodeId, (f32, f32)> = HashMap::new();
            let mut head: Option<(f32, f32)> = None;
            for child in children.iter().filter_map(|id| self.doc.get_node(*id)) {
                if child.is_out_of_flow() {
                    self.placed.push(child.id);
                    continue;
                }
                self.visit(child, top - node.scroll_offset().y as f32);
                if node.flags.is_table_root()
                    && let Some(row) = child.parent
                {
                    let cell = child.final_layout();
                    let (from, to) = (top + cell.location.y, top + cell.location.y + cell.size.height);
                    let row = rows.entry(row).or_insert((from, to));
                    *row = (row.0.min(from), row.1.max(to));
                }
            }
            for (row, (_, to)) in &rows {
                let group = self.doc.get_node(*row).and_then(Node::parent_node);
                if group.is_some_and(|group| group.display_style() == Some(Display::TableHeaderGroup)) {
                    head = Some((top, head.map_or(*to, |(_, last)| last.max(*to))));
                }
            }
            if let Some((top, end_of_head)) = head {
                let next = rows.values().map(|(from, _)| *from);
                let next = next.filter(|from| *from > end_of_head - 1.0).fold(bottom, f32::min);
                self.flow.heads.push(Head {
                    top,
                    bottom: next,
                    end: bottom,
                });
            }
            self.flow
                .keep
                .extend(rows.into_values().filter(|(from, to)| to - from <= self.page));
        }

        if below > 0.0
            && let Some(last) = self.flow.atoms.last().copied()
        {
            self.flow.keep.push((last.top, bottom));
            self.flow.atoms.push(Atom {
                top: bottom - below,
                bottom,
                offset: last.offset,
            });
        }
        let break_after = value("break-after");
        if forced(&break_after) {
            self.flow.breaks.push(bottom);
            self.keep_from = None;
        } else if break_after.starts_with("avoid")
            && let Some(atom) = self.flow.atoms.get(first_atom..).and_then(<[Atom]>::last)
        {
            self.keep_from = Some(atom.top);
        }
    }

    fn add_placed(&mut self) {
        let end = self
            .flow
            .atoms
            .iter()
            .fold(self.flow.height, |end, atom| end.max(atom.bottom));
        for node in std::mem::take(&mut self.placed) {
            let Some(node) = self.doc.get_node(node).filter(|node| !drawings::is_overlay(node)) else {
                continue;
            };
            let top = node.absolute_position(0.0, 0.0).y;
            let bottom = top + node.final_layout().size.height;
            if bottom > end + 1.0 && bottom < end + 20.0 * self.page {
                let offset = self.text.element(node.id).map_or(0, |range| range.start);
                self.flow.atoms.push(Atom {
                    top: top.max(0.0),
                    bottom,
                    offset,
                });
            }
        }
    }

    fn lines(&mut self, node: &Node, top: f32, value: &dyn Fn(&str) -> String) {
        let Some(text) = node.element_data().and_then(|e| e.inline_layout_data.as_deref()) else {
            return;
        };
        let scale = text.layout.scale();
        let top = top + text.block_offset + text.content_box_subpixel_offset.y;
        let first = self.flow.atoms.len();
        let mut tall = false;
        for line in text.layout.lines() {
            let metrics = line.metrics();
            let from = top + metrics.block_min_coord / scale;
            let to = top + metrics.block_max_coord / scale;
            if to - from > self.page {
                tall = true;
                continue;
            }
            let range = line.text_range();
            let offset = text
                .offset_map
                .source_position(range.start, Affinity::Downstream)
                .and_then(|(node, source)| self.text.offset(NodeId::from_u64(node), source));
            if to > from {
                let offset = offset.unwrap_or_else(|| self.flow.atoms.last().map_or(0, |atom| atom.offset));
                self.atom(from, to, offset);
            }
        }
        for (index, child) in text.boxes_in_document_order() {
            let Some(child) = self.doc.get_node(child) else {
                continue;
            };
            if child.is_out_of_flow() {
                self.placed.push(child.id);
            } else if tall || !text.is_inline_box_char(index) {
                let layout = node.final_layout();
                self.visit(child, top - text.block_offset - layout.border.top - layout.padding.top);
            }
        }
        let count = self.flow.atoms.len() - first;
        let number = |name: &str| value(name).parse::<usize>().unwrap_or(2).clamp(1, 10);
        let lines = &self.flow.atoms[first..];
        if count > 1 {
            let orphans = number("orphans").min(count);
            let widows = number("widows").min(count);
            self.flow.keep.push((lines[0].top, lines[orphans - 1].bottom));
            self.flow
                .keep
                .push((lines[count - widows].top, lines[count - 1].bottom));
        }
    }
}

fn settle(doc: &mut HtmlDocument, files: &Files, skip: &HashSet<String>) {
    for _ in 0..8 {
        files.deliver(skip);
        let before = files.requests.load(Ordering::Relaxed);
        doc.resolve_at_time_origin();
        if files.requests.load(Ordering::Relaxed) == before && !doc.has_pending_critical_resources() {
            break;
        }
    }
}

pub fn language(doc: &BaseDocument, node: NodeId, known: &mut HashMap<NodeId, Option<String>>) -> Option<String> {
    let mut path = Vec::new();
    let mut current = Some(node);
    let mut found = None;
    while let Some(id) = current {
        if let Some(language) = known.get(&id) {
            found = language.clone();
            break;
        }
        path.push(id);
        let node = doc.get_node(id)?;
        if let Some(language) = node.attr(blitz_dom::local_name!("lang")) {
            found = Some(language.to_ascii_lowercase());
            break;
        }
        current = node.parent;
    }
    for id in path {
        known.insert(id, found.clone());
    }
    found
}

fn mark_languages(doc: &mut BaseDocument) {
    let mut known = HashMap::new();
    let elements = doc.query_selector_all("*").map(|found| found.to_vec());
    for id in elements.unwrap_or_default() {
        if let Some(language) = language(doc, id, &mut known) {
            doc.mutate().set_attribute(id, fixes::name("data-lang"), &language);
        }
    }
}

fn guess_language(text: &str) -> Option<&'static str> {
    let is_kept = |c: &char| c.is_alphabetic() || c.is_whitespace() || *c == '\'';
    let before = text.chars().count().saturating_sub(MAX_SAMPLE) / 4;
    let sample: String = text.chars().skip(before).filter(is_kept).take(MAX_SAMPLE).collect();
    if sample.chars().filter(|c| c.is_alphabetic()).count() < MIN_SAMPLE {
        return None;
    }
    let found = whatlang::detect(&sample).filter(|found| found.is_reliable())?;
    let known = LANGUAGES.iter().find(|(code, _)| *code == found.lang().code());
    known.map(|(_, language)| *language)
}

fn hyphenate(doc: &mut HtmlDocument, text: &mut ChapterText, fallback: Option<&str>) {
    let mut languages = HashMap::new();
    let guess = guess_language(&text.raw);
    let stated = text.body.and_then(|body| language(doc, body, &mut languages));
    let is_wrong = |stated: &str| {
        let is_english = stated.starts_with("en") || stated.starts_with("und") || stated.trim().is_empty();
        guess.is_some_and(|guess| is_english || guess == "en")
    };
    let main = match stated.as_deref() {
        Some(stated) if !is_wrong(stated) => Some(stated),
        _ => guess.or(fallback),
    };
    let mut manual = HashMap::new();
    let mut changes = Vec::new();
    for index in 0..text.segments.len() {
        let id = text.segments[index].node;
        let Some(parent) = doc.get_node(id).and_then(|node| node.parent) else {
            continue;
        };
        let skip = *manual.entry(parent).or_insert_with(|| {
            let Some(styles) = doc.get_node(parent).and_then(Node::primary_styles) else {
                return false;
            };
            let hyphens = custom(&styles, "hyphens").map(|value| value.to_ascii_lowercase());
            styles.get_inherited_text().word_break != WordBreak::Normal
                || hyphens.is_some_and(|value| !value.starts_with("auto"))
        });
        if skip {
            continue;
        }
        let own = language(doc, parent, &mut languages).filter(|own| Some(own) != stated.as_ref());
        let Some(language) = own.as_deref().or(main).and_then(|l| l.get(..2)) else {
            continue;
        };
        let bytes = language.as_bytes();
        let Some(lang) = hypher::Lang::from_iso([bytes[0], bytes[1]]) else {
            continue;
        };
        if let Some(content) = text.hyphenate(index, lang, language != "en") {
            changes.push((id, content));
        }
    }
    let mut mutator = doc.mutate();
    for (id, content) in changes {
        mutator.set_node_text(id, &content);
    }
}

fn page_size(doc: &BaseDocument, fallback: Option<&str>) -> Option<(f32, f32)> {
    let read = |content: &str| {
        let mut size = (None, None);
        for part in content.split([',', ';', ' ']) {
            let Some((name, value)) = part.split_once('=') else {
                continue;
            };
            let slot = match name.trim().to_ascii_lowercase().as_str() {
                "width" => &mut size.0,
                "height" => &mut size.1,
                _ => continue,
            };
            let number: String = value
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let number = number.parse::<f32>().ok().filter(|n| (1.0..=100_000.0).contains(n));
            if slot.is_none() {
                *slot = number;
            }
        }
        size.0.zip(size.1)
    };
    let meta = doc.query_selector("meta[name=viewport]").ok().flatten().and_then(|id| {
        doc.get_node(id)?
            .attr(blitz_dom::local_name!("content"))
            .map(str::to_string)
    });
    let from_picture = || {
        let id = doc.query_selector("body > svg").ok().flatten()?;
        let node = doc.get_node(id)?;
        let element = node.element_data()?;
        let attribute = |name: &str| {
            element
                .attrs()
                .iter()
                .find(|a| str::eq_ignore_ascii_case(&a.name.local, name))
                .map(|a| a.value.to_string())
        };
        let number = |value: String| {
            value
                .trim_end_matches("px")
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|n| *n >= 1.0)
        };
        let view_box: Vec<f32> = attribute("viewBox")
            .unwrap_or_default()
            .split([' ', ','])
            .filter_map(|n| n.parse().ok())
            .collect();
        match view_box[..] {
            [_, _, width, height] if width >= 1.0 && height >= 1.0 => Some((width, height)),
            _ => attribute("width")
                .and_then(number)
                .zip(attribute("height").and_then(number)),
        }
    };
    meta.as_deref()
        .and_then(read)
        .or_else(from_picture)
        .or_else(|| fallback.and_then(read))
}
