use std::collections::HashMap;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::{BfString, WritingMode};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, FillRule, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, Paint, SoftMask, interpret_page,
};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::{Array, Dict, Name, Object};
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, BezPath, Point, Rect as Bounds, Shape};
use hayro_font::{CharCode, FontCache, FontGlyph};
use image::RgbImage;

use crate::look::{Word, distance, paper_at};
use crate::style::Script;
use crate::text::{Line, Place, Rect};

const EM: f64 = 1000.0;
const TALL: f32 = 0.78;
const DEEP: f32 = 0.24;
const LEVEL: f32 = 0.12;
const APART: f32 = 0.8;
const SPACE: f32 = 0.12;
const TIGHT: f32 = 0.05;
const TRACKED: usize = 3;
const SMALL: f32 = 0.85;
const INITIAL: f32 = 1.8;
const VISIBLE: i32 = 30;
const MARK: usize = 8;
const LEADING: f32 = 1.7;
const UNKNOWN: char = '\u{fffd}';
const BOLD: [&str; 7] = ["bold", "black", "heavy", "demi", "extrabd", "-bd", "-blk"];
const ITALIC: [&str; 5] = ["italic", "oblique", "slanted", "kursiv", "ital"];
const BOLD_TEX: [&str; 4] = ["cmbx", "cmssbx", "sfbx", "sfsx"];
const ITALIC_TEX: [&str; 6] = ["cmti", "cmsl", "cmbxti", "cmssi", "sfti", "sfsl"];
const MONO: [&str; 9] = [
    "mono",
    "courier",
    "consol",
    "menlo",
    "typewriter",
    "cmtt",
    "sftt",
    "inconsolata",
    "sourcecode",
];
const SYMBOLS: [&str; 3] = ["dingbat", "wingding", "webding"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Face {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) script: Script,
    pub(crate) mono: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Font {
    face: Face,
    symbols: bool,
}

pub(crate) struct Fonts(HashMap<u128, Font>);

#[derive(Clone, Debug)]
pub(crate) struct Letter {
    pub(crate) text: String,
    pub(crate) x0: f32,
    pub(crate) x1: f32,
    pub(crate) base: f32,
    pub(crate) size: f32,
    pub(crate) face: Face,
    pub(crate) color: [u8; 3],
    pub(crate) ends: bool,
    pub(crate) turned: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Text {
    pub(crate) lines: Vec<Line>,
    pub(crate) missing: bool,
    pub(crate) turned: Vec<(f32, f32)>,
}

fn font(dict: &Dict) -> Font {
    let inner = dict.get::<Array>("DescendantFonts");
    let inner = inner.and_then(|fonts| fonts.iter::<Dict>().next());
    let dict = inner.as_ref().unwrap_or(dict);
    let about = dict.get::<Dict>("FontDescriptor").unwrap_or_default();
    let name = dict.get::<Name>("BaseFont");
    let name = name.map_or(String::new(), |name| name.as_str().to_string());
    let name = name.split_once('+').map_or(name.as_str(), |(_, name)| name);
    let small = name.to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| small.contains(part));
    let starts = |parts: &[&str]| parts.iter().any(|part| small.starts_with(part));
    let plain = small.replace("monotype", "");
    let flags = about.get::<u32>("Flags").unwrap_or(0);
    let weight = about.get::<f32>("FontWeight").unwrap_or(0.0);
    let end = name.rsplit(['-', ',']).next().unwrap_or_default();
    let nimbus = small.starts_with("nimbus") && end.starts_with("Medi");
    Font {
        face: Face {
            bold: has(&BOLD)
                || starts(&BOLD_TEX)
                || nimbus
                || weight >= 600.0
                || flags >> 18 & 1 == 1,
            italic: has(&ITALIC)
                || starts(&ITALIC_TEX)
                || end.ends_with("It")
                || flags >> 6 & 1 == 1,
            script: Script::Line,
            mono: flags & 1 == 1 || MONO.iter().any(|part| plain.contains(part)),
        },
        symbols: has(&SYMBOLS),
    }
}

impl Fonts {
    pub(crate) fn new(pdf: &Pdf) -> Self {
        let settings = InterpreterSettings::default();
        let cache = FontCache::new();
        let fonts = pdf.objects().into_iter().filter_map(|object| {
            let Object::Dict(dict) = object else {
                return None;
            };
            let kind = dict.get::<Name>("Type")?;
            let part = dict.get::<Name>("Subtype")?;
            if kind.as_str() != "Font" || part.as_str().starts_with("CIDFont") {
                return None;
            }
            let found = cache.font(&dict, &settings.font_resolver, &settings.cmap_resolver)?;
            let code = CharCode { value: 32, len: 1 };
            match found.glyph(found.map_code(code), code) {
                FontGlyph::Outline(glyph) => Some((glyph.identifier().font_key(), font(&dict))),
                FontGlyph::Type3(_) => None,
            }
        });
        Fonts(fonts.collect())
    }
}

struct Reader<'f> {
    fonts: &'f Fonts,
    letters: Vec<Letter>,
    clear: Vec<bool>,
    clips: Vec<Bounds>,
    hidden: bool,
}

impl Reader<'_> {
    fn cover(&mut self, bounds: Bounds, within: impl Fn(Point) -> bool) {
        if self.hidden || self.clear.contains(&true) {
            return;
        }
        let clips = &self.clips;
        self.letters.retain(|letter| {
            let middle = letter.middle();
            let covered = bounds.contains(middle)
                && clips.iter().all(|clip| clip.contains(middle))
                && within(middle);
            !covered
        });
    }
}

fn written(text: Option<BfString>, symbols: bool) -> String {
    let text = match text {
        Some(BfString::Char(c)) => c.to_string(),
        Some(BfString::String(text)) => text,
        None => return UNKNOWN.to_string(),
    };
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            '\u{ad}' | '\u{2010}' | '\u{2011}' => out.push('-'),
            '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' => {}
            '\u{f0fc}' | '\u{f0fe}' => out.push('✓'),
            'ü' | 'þ' if symbols => out.push('✓'),
            '!'..='ÿ' if symbols => out.push('•'),
            '\u{f021}'..='\u{f07e}' if !symbols => {
                out.extend(char::from_u32(u32::from(c) - 0xf000));
            }
            '\u{f021}'..='\u{f0ff}' => out.push('•'),
            '\u{e000}'..='\u{f8ff}' => out.push(UNKNOWN),
            c if c.is_whitespace() => out.push(' '),
            c if c.is_control() => out.push(UNKNOWN),
            c => out.push(c),
        }
    }
    out
}

impl<'a> Device<'a> for Reader<'_> {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        let unseen = matches!(mode, DrawMode::Invisible) && !self.hidden;
        if unseen || matches!(run.writing_mode(), WritingMode::Vertical) {
            return;
        }
        let [r, g, b, alpha] = match &props.paint {
            Paint::Color(color) => color.to_rgba().to_rgba8(),
            Paint::Pattern(_) => [0, 0, 0, 255],
        };
        if alpha == 0 && !self.hidden {
            return;
        }
        for glyph in run.glyphs() {
            let [a, slope, _, d, x, y] = (props.transform * glyph.transform()).as_coeffs();
            let turned = a <= 0.0 || d >= 0.0 || slope.abs() > a * 0.05;
            let (font, wide) = match &**glyph {
                Glyph::Outline(outline) => {
                    let font = self.fonts.0.get(&outline.identifier().font_key());
                    (font.copied(), outline.advance_width())
                }
                Glyph::Type3(glyph) => (None, glyph.advance_width()),
            };
            let font = font.unwrap_or_default();
            let wide = f64::from(wide.unwrap_or(0.0)) * a;
            let letter = Letter {
                text: written(glyph.as_unicode(), font.symbols),
                x0: x as f32,
                x1: (x + wide) as f32,
                base: y as f32,
                size: (-d * EM) as f32,
                face: font.face,
                color: [r, g, b],
                ends: false,
                turned,
            };
            let middle = letter.middle();
            if self.hidden || self.clips.iter().all(|clip| clip.contains(middle)) {
                self.letters.push(letter);
            }
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let Image::Raster(raster) = &image else {
            return;
        };
        let dict = raster.stream().dict().clone();
        let masked = ["SMask", "Mask", "SMaskInData"];
        if props.soft_mask.is_some() || masked.iter().any(|&key| dict.contains_key(key)) {
            return;
        }
        let whole = Bounds::new(
            0.0,
            0.0,
            f64::from(image.width()),
            f64::from(image.height()),
        );
        self.cover(props.transform.transform_rect_bbox(whole), |_| true);
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend_mode: BlendMode,
        _: bool,
        _: bool,
    ) {
        let solid = opacity >= 1.0 && mask.is_none() && matches!(blend_mode, BlendMode::Normal);
        self.clear.push(!solid);
    }

    fn pop_transparency_group(&mut self) {
        self.clear.pop();
    }

    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        let (DrawMode::Fill(rule) | DrawMode::FillAndStroke(rule, _)) = mode else {
            return;
        };
        let solid = match &props.paint {
            Paint::Color(color) => color.to_rgba().to_rgba8()[3] == 255,
            Paint::Pattern(_) => false,
        };
        let plain = props.soft_mask.is_none() && matches!(props.blend_mode, BlendMode::Normal);
        if solid && plain && props.transform.determinant() != 0.0 {
            let back = props.transform.inverse();
            let bounds = props.transform.transform_rect_bbox(path.bounding_box());
            self.cover(bounds, |point| {
                let turns = path.winding(back * point);
                match rule {
                    FillRule::NonZero => turns != 0,
                    FillRule::EvenOdd => turns % 2 != 0,
                }
            });
        }
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        self.clips.push(clip.path.bounding_box());
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }
}

pub(crate) fn letters(page: &Page, scale: f32, fonts: &Fonts) -> Vec<Letter> {
    read(page, scale, fonts, &InterpreterCache::new(), false)
}

fn read<'a>(
    page: &'a Page<'a>,
    scale: f32,
    fonts: &Fonts,
    cache: &InterpreterCache<'a>,
    hidden: bool,
) -> Vec<Letter> {
    let (width, height) = page.render_dimensions();
    let scale = f64::from(scale);
    let place = Affine::scale(scale) * Affine::new(page.initial_transform(true).as_coeffs());
    let bounds = Bounds::new(
        0.0,
        0.0,
        f64::from(width) * scale,
        f64::from(height) * scale,
    );
    let settings = InterpreterSettings::default();
    let mut context = Context::new(place, bounds, cache, page.xref(), settings);
    let mut reader = Reader {
        fonts,
        letters: Vec::new(),
        clear: Vec::new(),
        clips: Vec::new(),
        hidden,
    };
    interpret_page(page, &mut context, &mut reader);
    reader.letters
}

pub(crate) fn plain<'a>(page: &'a Page<'a>, cache: &InterpreterCache<'a>) -> String {
    let mut text = String::new();
    let mut line: Vec<Letter> = Vec::new();
    for letter in read(page, 1.0, &Fonts(HashMap::new()), cache, true) {
        if letter.turned || letter.text.contains(UNKNOWN) {
            continue;
        }
        let Some(last) = line.last() else {
            text.push_str(letter.text.trim_start());
            line.push(letter);
            continue;
        };
        let size = last.size.max(letter.size);
        let down = letter.base - last.base;
        if down.abs() > size * 0.5 {
            if !(0.0..size * LEADING).contains(&down) {
                text.push('\n');
            } else if text.trim_end().ends_with('-')
                && letter.text.starts_with(char::is_lowercase)
            {
                text.truncate(text.trim_end().len() - 1);
            } else {
                text.push(' ');
            }
            line.clear();
        } else if line.iter().any(|there| {
            there.text == letter.text
                && !letter.is_space()
                && (there.x0 - letter.x0).abs() < size * 0.1
        }) {
            continue;
        } else if !(-size * 0.5..size * SPACE).contains(&(letter.x0 - last.x1)) {
            text.push(' ');
        }
        text.push_str(&letter.text);
        line.push(letter);
    }
    text
}

impl Letter {
    fn middle(&self) -> Point {
        let across = f64::from(self.x0 + self.x1) / 2.0;
        Point::new(across, f64::from(self.base - self.size * 0.3))
    }

    fn is_space(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn is_seen(&self, image: &RgbImage) -> bool {
        let side = |at: f32, most: u32| (at.max(0.0) as u32).min(most);
        let across = side(self.x0, image.width())..side(self.x1 + 1.0, image.width());
        let top = side(self.base - self.size * TALL, image.height());
        let bottom = side(self.base + self.size * DEEP, image.height());
        let (mut low, mut high) = ([u8::MAX; 3], [0; 3]);
        for y in top..bottom {
            for x in across.clone() {
                let pixel = image.get_pixel(x, y).0;
                for at in 0..3 {
                    low[at] = low[at].min(pixel[at]);
                    high[at] = high[at].max(pixel[at]);
                }
            }
        }
        top < bottom && !across.is_empty() && distance(low, high) > VISIBLE
    }
}

fn middle(mut values: Vec<f32>, part: usize) -> f32 {
    let at = values.len() / part;
    match values.is_empty() {
        true => 0.0,
        false => *values.select_nth_unstable_by(at, f32::total_cmp).1,
    }
}

fn size(letters: &[Letter]) -> f32 {
    let seen = letters.iter().filter(|l| l.face.script == Script::Line);
    middle(seen.map(|letter| letter.size).collect(), 2)
}

fn level(mut letters: Vec<Letter>) -> Vec<Vec<Letter>> {
    letters.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut rows: Vec<Vec<Letter>> = Vec::new();
    for letter in letters {
        let home = rows.iter_mut().rev().take(12).find(|row| {
            let (small, large) = (row[0].size.min(letter.size), row[0].size.max(letter.size));
            letter.base - row[0].base < small * LEVEL && large < small * INITIAL
        });
        match home {
            Some(row) => row.push(letter),
            None => rows.push(vec![letter]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        row.dedup_by(|b, a| {
            let same = a.text == b.text && (b.x0 - a.x0).abs() < a.size * 0.1 && !a.is_space();
            a.face.bold |= same && a.color == b.color;
            same
        });
    }
    rows
}

fn tracking(gaps: &[f32]) -> f32 {
    let mut near = gaps[gaps.len().saturating_sub(TRACKED * 2)..].to_vec();
    near.sort_by(f32::total_cmp);
    match near.len() < 2 {
        true => 0.0,
        false => near[(near.len() - 1) / 4].max(0.0),
    }
}

fn split(row: Vec<Letter>, apart: f32) -> Vec<Vec<Letter>> {
    let mut parts: Vec<Vec<Letter>> = Vec::new();
    let mut end = f32::MIN;
    let mut gaps: Vec<f32> = Vec::new();
    for letter in row {
        let gap = letter.x0 - end;
        let near = gap < letter.size * apart + tracking(&gaps) * 2.0;
        if !letter.is_space() {
            end = end.max(letter.x1);
            match near {
                true => gaps.push(gap),
                false => gaps.clear(),
            }
        }
        match parts.last_mut() {
            Some(part) if near || letter.is_space() => part.push(letter),
            _ if letter.is_space() => {}
            _ => parts.push(vec![letter]),
        }
    }
    parts
}

fn scripts(lines: Vec<Vec<Letter>>) -> Vec<Vec<Letter>> {
    let mut sizes: Vec<f32> = lines.iter().map(|line| size(line)).collect();
    let mut lines: Vec<Vec<Letter>> = lines;
    for index in 0..lines.len() {
        let small = sizes[index];
        if !sizes.iter().any(|&other| small < other * SMALL) {
            continue;
        }
        let mut rest = Vec::new();
        for mut mark in split(std::mem::take(&mut lines[index]), 0.25) {
            let base = mark[0].base;
            let start = mark[0].x0;
            let end = mark.iter().map(|letter| letter.x1).fold(start, f32::max);
            let home = (0..lines.len()).find_map(|other| {
                let size = sizes[other];
                let up = (lines[other].first()?.base - base) / size;
                let script = match up {
                    0.15..0.7 => Script::Raised,
                    -0.4..-0.08 => Script::Lowered,
                    _ => return None,
                };
                let beside = |letter: &Letter| {
                    let reach = -size * 0.15..size * 0.3;
                    reach.contains(&(start - letter.x1)) || reach.contains(&(letter.x0 - end))
                };
                let seen = lines[other].iter().filter(|letter| !letter.is_space());
                let initial = seen.count() <= 2 && small * INITIAL <= size;
                let fits = small < size * SMALL
                    && !initial
                    && mark.len() <= MARK
                    && lines[other]
                        .iter()
                        .any(|letter| !letter.is_space() && beside(letter));
                fits.then_some((other, script))
            });
            match home {
                Some((home, script)) => {
                    mark.iter_mut()
                        .for_each(|letter| letter.face.script = script);
                    lines[home].append(&mut mark);
                    lines[home].sort_by(|a, b| a.x0.total_cmp(&b.x0));
                }
                None => rest.append(&mut mark),
            }
        }
        if rest.is_empty() {
            sizes[index] = 0.0;
        }
        lines[index] = rest;
    }
    lines.retain(|line| !line.is_empty());
    lines
}

fn mended(mut lines: Vec<Vec<Letter>>) -> Vec<Vec<Letter>> {
    let mut out: Vec<Vec<Letter>> = Vec::new();
    let end = |line: &[Letter]| {
        let seen = line.iter().filter(|letter| !letter.is_space());
        seen.map(|letter| letter.x1).fold(f32::MIN, f32::max)
    };
    lines.sort_by(|a, b| a[0].x0.total_cmp(&b[0].x0));
    for mut line in lines {
        let (large, base) = (size(&line), line[0].base);
        let home = out.iter_mut().find(|other| {
            (other[0].base - base).abs() < large * LEVEL
                && (size(other) / large - 1.0).abs() < 0.2
                && (-0.2..APART).contains(&((line[0].x0 - end(other)) / large))
        });
        match home {
            Some(other) => other.append(&mut line),
            None => out.push(line),
        }
    }
    out
}

fn initials(lines: &mut Vec<Vec<Letter>>) -> Vec<Option<f32>> {
    let mut edges = vec![None; lines.len()];
    let mut index = 0;
    while index < lines.len() {
        let seen: Vec<&Letter> = lines[index].iter().filter(|l| !l.is_space()).collect();
        let large = size(&lines[index]);
        let named = seen.len() <= 2 && seen.iter().any(|l| l.text.chars().all(char::is_alphabetic));
        let (x0, x1) = (seen[0].x0, seen[seen.len() - 1].x1);
        let base = seen[0].base;
        let mut beside: Vec<usize> = (0..lines.len())
            .filter(|&other| {
                let line = &lines[other];
                let small = size(line);
                other != index
                    && small * INITIAL <= large
                    && (-0.1..0.5).contains(&((line[0].x0 - x1) / large))
                    && (base - large * 0.9..base + small * 0.2).contains(&line[0].base)
            })
            .collect();
        beside.sort_by(|&a, &b| lines[a][0].base.total_cmp(&lines[b][0].base));
        let Some(&first) = beside.first().filter(|_| named) else {
            index += 1;
            continue;
        };
        beside.iter().for_each(|&other| edges[other] = Some(x0));
        let mut initial = lines[index].clone();
        let (size, level, start) = (
            size(&lines[first]),
            lines[first][0].base,
            lines[first][0].x0,
        );
        for letter in &mut initial {
            (letter.size, letter.base) = (size, level);
        }
        if let Some(last) = initial.iter_mut().rfind(|letter| !letter.is_space()) {
            last.x1 = start - if last.ends { size * 0.5 } else { 0.0 };
        }
        initial.append(&mut lines[first]);
        lines[first] = initial;
        lines.remove(index);
        edges.remove(index);
    }
    edges
}

fn tracked(letters: &[Letter], gaps: &[Option<f32>], index: usize) -> f32 {
    let named = |at: usize| letters[at].text.contains(char::is_alphanumeric);
    let before = || gaps[..index].iter().rev();
    let after = || gaps[index + 1..].iter();
    let within = before().take(TRACKED).map_while(|gap| *gap);
    let within = within.chain(after().take(TRACKED).map_while(|gap| *gap));
    let mut near: Vec<f32> = within.collect();
    if near.len() < 2 {
        let around = before().flatten().take(TRACKED);
        let around = around.chain(after().flatten().take(TRACKED));
        near = around.copied().collect();
    }
    match named(index) && named(index - 1) {
        true => tracking(&near),
        false => 0.0,
    }
}

fn words(letters: &[Letter], large: f32) -> Vec<Word> {
    let mut end = f32::MIN;
    let mut gaps = Vec::with_capacity(letters.len());
    for (index, letter) in letters.iter().enumerate() {
        let spaced = letter.is_space() || index == 0 || letters[index - 1].is_space();
        gaps.push((!spaced).then_some((letter.x0 - end) / large));
        end = if letter.is_space() { end } else { letter.x1 };
    }
    let named = |text: &str| text.contains(char::is_alphabetic);
    let mut words: Vec<Word> = Vec::new();
    for (index, letter) in letters.iter().enumerate() {
        if letter.is_space() {
            continue;
        }
        let starts = |last: &Word| match gaps[index] {
            None => (letter.x0 - last.x1) / large > TIGHT,
            Some(gap) => {
                let border = match last.text.chars().last() {
                    Some(c) if ".,:;!?”".contains(c) => named(&letter.text),
                    Some(c) => c.is_lowercase() && letter.text.starts_with(char::is_uppercase),
                    None => false,
                };
                let least = if border { TIGHT } else { SPACE };
                gap > least + tracked(letters, &gaps, index)
            }
        };
        let starts = words.last().is_none_or(starts);
        let turns = |last: &Word| {
            let face = last.face.unwrap_or_default();
            let differs = face != letter.face || last.color != letter.color;
            let sign = !letter
                .text
                .contains(|c: char| c.is_alphanumeric() || "-’'".contains(c));
            face.script != letter.face.script
                || differs && named(&last.text) && (sign || named(&letter.text))
        };
        match words.last_mut() {
            Some(last) if !starts && !turns(last) => {
                if !named(&last.text) && named(&letter.text) {
                    last.face = Some(letter.face);
                    last.color = letter.color;
                }
                last.text.push_str(&letter.text);
                last.x1 = last.x1.max(letter.x1);
            }
            _ => words.push(Word {
                text: letter.text.clone(),
                x0: letter.x0,
                x1: letter.x1,
                size: large,
                base: letter.base,
                color: letter.color,
                face: Some(letter.face),
                glued: !starts,
                ..Word::default()
            }),
        }
    }
    words
}

pub(crate) fn text(letters: Vec<Letter>, image: &RgbImage) -> Text {
    let (turned, mut letters): (Vec<_>, Vec<_>) =
        letters.into_iter().partition(|letter| letter.turned);
    for index in 1..letters.len() {
        letters[index - 1].ends = letters[index].is_space();
    }
    letters.retain(|letter| letter.is_space() || letter.is_seen(image));
    let rows = level(letters).into_iter();
    let rows = rows.flat_map(|row| split(row, APART)).collect();
    let mut lines = mended(scripts(rows));
    let edges = initials(&mut lines);
    let turned = turned.iter().filter(|letter| !letter.is_space());
    let mut out = Text {
        turned: turned.map(|letter| (letter.x0, letter.base)).collect(),
        ..Text::default()
    };
    for (letters, edge) in lines.iter().zip(edges) {
        let large = size(letters);
        let mut words = words(letters, large);
        let lone = |word: &Word| word.text.chars().eq([UNKNOWN]);
        if words.len() > 1 && lone(&words[0]) {
            words[0].text = "•".to_string();
        }
        words.retain(|word| !lone(word));
        if words.iter().any(|word| word.text.contains(UNKNOWN)) {
            out.missing = true;
            continue;
        }
        let (Some(first), Some(last)) = (words.first(), words.last()) else {
            continue;
        };
        let base = middle(words.iter().map(|word| word.base).collect(), 2);
        let rect = Rect {
            x0: edge.unwrap_or(first.x0),
            y0: base - large * TALL,
            x1: last.x1,
            y1: base + large * DEEP,
        };
        out.lines.push(Line {
            paper: paper_at(image, &rect),
            rect,
            words,
            confidence: 1.0,
            place: Place::Text,
        });
    }
    out
}
