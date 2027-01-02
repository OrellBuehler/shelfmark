use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use crate::dom::{self, Elem, Node};
use crate::epub::{Epub, TocNode, is_xhtml};
use crate::error::Result;

const SPLIT: usize = 8192;
const QUOTE: usize = 100;
const SOUGHT: usize = 40;
const DISTINCT: usize = 20;
const AROUND: usize = 40;
const HIDDEN: usize = 3;
const INLINE: &[&str] = &[
    "a", "abbr", "acronym", "audio", "b", "bdi", "bdo", "big", "br", "button", "cite", "code",
    "data", "del", "dfn", "em", "font", "i", "img", "image", "input", "ins", "kbd", "label",
    "mark", "math", "meter", "object", "output", "picture", "progress", "q", "ruby", "rb", "rp",
    "rt", "rtc", "s", "samp", "script", "select", "small", "source", "span", "strike", "strong",
    "style", "sub", "sup", "svg", "time", "track", "tt", "u", "var", "video", "wbr",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    section: usize,
    path: Vec<usize>,
    offset: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub cfi: String,
    pub xpointer: String,
    pub text: String,
    pub href: String,
    pub media_type: String,
    pub progression: f64,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub href: String,
    pub media_type: String,
    pub ink: usize,
    pub blocks: Vec<(usize, String)>,
    pub chapters: Vec<(usize, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub depth: usize,
    pub title: String,
    pub section: usize,
    pub at: usize,
}

pub struct Places {
    epub: Epub,
    loaded: Option<(usize, Elem)>,
    words: HashMap<usize, Rc<Words>>,
}

fn is_empty(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\r' | '\n' | '\t'))
}

fn is_block(e: &Elem) -> bool {
    !INLINE.contains(&e.lname().as_str())
}

fn is_pre(e: &Elem) -> bool {
    e.is("pre") || e.is("textarea")
}

fn at_edge(e: &Elem, mut siblings: impl Iterator<Item = usize>) -> bool {
    siblings
        .find_map(|i| match &e.children[i] {
            Node::Text(t) if is_empty(t) => None,
            Node::Text(_) => Some(false),
            Node::Elem(c) => Some(is_block(c)),
        })
        .unwrap_or(true)
}

fn pieces(e: &Elem, pre: bool) -> Vec<(usize, Range<usize>)> {
    let block = is_block(e);
    let mixed = block && e.elements().any(is_block);
    let mut kept = Vec::new();
    let mut started = false;
    for (i, node) in e.children.iter().enumerate() {
        let Node::Text(text) = node else {
            started = true;
            continue;
        };
        if text.is_empty() {
            continue;
        }
        if is_empty(text) && !pre && block {
            let edge = mixed && (at_edge(e, (0..i).rev()) || at_edge(e, i + 1..e.children.len()));
            if !started || edge {
                continue;
            }
        }
        started = true;
        let chars: Vec<char> = text.chars().collect();
        let mut from = 0;
        while chars.len() - from >= SPLIT {
            let cut = chars[from..from + SPLIT]
                .iter()
                .rposition(|c| matches!(c, ' ' | '\n'))
                .map_or(SPLIT, |at| at + 1);
            kept.push((i, from..from + cut));
            from += cut;
        }
        if from < chars.len() {
            kept.push((i, from..chars.len()));
        }
    }
    kept
}

fn widths<'a>(
    text: &'a str,
    piece: &Range<usize>,
    pre: bool,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let chars = text.chars().enumerate();
    let mut column = 0;
    let mut space = false;
    chars
        .skip(piece.start)
        .take(piece.len())
        .map(move |(i, c)| {
            let blank = matches!(c, ' ' | '\n' | '\t');
            let width = match c {
                '\t' if pre => 8 - column % 8,
                _ if blank && space && !pre => 0,
                _ => 1,
            };
            column = if c == '\n' { 1 } else { column + width };
            space = blank;
            (i, width)
        })
}

fn collapsed(text: &str, piece: &Range<usize>, pre: bool, upto: usize) -> usize {
    widths(text, piece, pre)
        .take_while(|(i, _)| *i < upto)
        .map(|(_, width)| width)
        .sum()
}

fn expanded(text: &str, piece: &Range<usize>, pre: bool, offset: usize) -> usize {
    let mut count = 0;
    widths(text, piece, pre)
        .find(|(_, width)| {
            count += width;
            count > offset
        })
        .map_or(piece.end, |(i, _)| i)
}

fn is_ink(c: &char) -> bool {
    !c.is_whitespace()
        && !matches!(
            c,
            '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'
        )
}

fn is_within(ink: &[char], all: &[char]) -> bool {
    let mut rest = all.iter();
    ink.iter().all(|c| rest.any(|there| there == c))
}

#[derive(Default)]
struct Words {
    ink: Vec<char>,
    at: Vec<(usize, usize)>,
    apart: Vec<bool>,
    nodes: Vec<Vec<usize>>,
    blocks: Vec<usize>,
    gap: bool,
    fresh: bool,
}

impl Words {
    fn of(root: &Elem, body: usize) -> Words {
        let mut words = Words::default();
        if let Some(e) = child_elem(root, body) {
            words.collect(e, &mut vec![body]);
        }
        words
    }

    fn collect(&mut self, e: &Elem, path: &mut Vec<usize>) {
        if e.is("script") || e.is("style") {
            return;
        }
        self.gap |= is_block(e) || e.is("br");
        self.fresh |= is_block(e);
        for (i, node) in e.children.iter().enumerate() {
            path.push(i);
            match node {
                Node::Elem(c) => self.collect(c, path),
                Node::Text(t) => {
                    let node = self.nodes.len();
                    self.nodes.push(path.clone());
                    for (offset, c) in t.chars().enumerate() {
                        if is_ink(&c) {
                            if std::mem::take(&mut self.fresh) {
                                self.blocks.push(self.ink.len());
                            }
                            self.ink.push(c);
                            self.at.push((node, offset));
                            self.apart.push(std::mem::take(&mut self.gap));
                        }
                        self.gap |= c.is_whitespace();
                    }
                }
            }
            path.pop();
        }
        self.gap |= is_block(e);
        self.fresh |= is_block(e);
    }

    fn index(&self, place: &Place) -> usize {
        let wanted = (&place.path, place.offset.unwrap_or(0));
        self.at
            .partition_point(|&(node, offset)| (&self.nodes[node], offset) < wanted)
    }

    fn excerpt(&self, range: Range<usize>) -> String {
        let start = range.start;
        let mut text = String::new();
        for at in range {
            if self.apart[at] && at > start {
                text.push(' ');
            }
            text.push(self.ink[at]);
        }
        text
    }

    fn characters(&self) -> usize {
        self.ink.len() + self.apart.iter().filter(|apart| **apart).count()
    }

    fn agrees(&self, at: usize, ink: &[char]) -> bool {
        let there = &self.ink[at..];
        let shared = there.len().min(ink.len());
        shared > 0 && there[..shared] == ink[..shared]
    }

    fn nearest(&self, ink: &[char], to: usize) -> Option<usize> {
        self.ink
            .windows(ink.len())
            .enumerate()
            .filter(|(_, there)| *there == ink)
            .map(|(at, _)| at)
            .min_by_key(|at| at.abs_diff(to))
    }

    fn place(&self, section: usize, at: usize) -> Place {
        let (node, offset) = self.at[at];
        Place {
            section,
            path: self.nodes[node].clone(),
            offset: Some(offset),
        }
    }
}

fn encoded(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn child_elem(e: &Elem, at: usize) -> Option<&Elem> {
    match e.children.get(at) {
        Some(Node::Elem(c)) => Some(c),
        _ => None,
    }
}

fn nth_elem(e: &Elem, n: usize) -> Option<usize> {
    e.children
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, Node::Elem(_)))
        .nth(n)
        .map(|(i, _)| i)
}

fn find_id(e: &Elem, id: &str, path: &mut Vec<usize>) -> bool {
    for (i, node) in e.children.iter().enumerate() {
        if let Node::Elem(c) = node {
            path.push(i);
            if c.attr("id") == Some(id) || find_id(c, id, path) {
                return true;
            }
            path.pop();
        }
    }
    false
}

fn titles_in(toc: &[TocNode], href: &str, out: &mut Vec<(String, String)>) {
    for node in toc {
        if let Some((_, id)) = node.target.as_ref().filter(|(path, _)| path == href) {
            out.push((node.title.clone(), id.clone()));
        }
        titles_in(&node.children, href, out);
    }
}

fn targets(toc: &[TocNode], depth: usize, out: &mut Vec<(usize, String, String, String)>) {
    for node in toc {
        if let Some((path, id)) = &node.target {
            out.push((depth, node.title.clone(), path.clone(), id.clone()));
        }
        targets(&node.children, depth + 1, out);
    }
}

fn body_of(root: &Elem) -> Option<usize> {
    root.children
        .iter()
        .position(|n| matches!(n, Node::Elem(e) if e.is("body")))
}

struct XPath<'a> {
    section: usize,
    steps: Vec<(&'a str, usize)>,
    offset: Option<usize>,
}

fn parse_xpointer(text: &str) -> Option<XPath<'_>> {
    let rest = text.strip_prefix("/body/")?;
    let (path, offset) = match rest.rsplit_once('.') {
        Some((path, digits))
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (path, Some(digits.parse().ok()?))
        }
        _ => (rest, None),
    };
    let mut steps = Vec::new();
    for step in path.split('/') {
        let (name, index) = match step.strip_suffix(']').and_then(|s| s.rsplit_once('[')) {
            Some((name, index)) => (name, index.parse::<usize>().ok()?.checked_sub(1)?),
            None => (step, 0),
        };
        if name.is_empty() {
            return None;
        }
        steps.push((name, index));
    }
    let (first, section) = steps.remove(0);
    (first == "DocFragment").then_some(XPath {
        section,
        steps,
        offset,
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Step {
    index: usize,
    id: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Cfi {
    package: Vec<Step>,
    local: Vec<Step>,
    offset: Option<usize>,
}

fn parse_cfi(text: &str, end: bool) -> Option<Cfi> {
    let inner = text.strip_prefix("epubcfi(")?.strip_suffix(')')?;
    let mut parts = vec![String::new()];
    let mut quoted = false;
    let mut escaped = false;
    for c in inner.chars() {
        match c {
            _ if escaped => escaped = false,
            '^' => escaped = true,
            '[' => quoted = true,
            ']' => quoted = false,
            ',' if !quoted => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut()?.push(c);
    }
    if end && parts.len() == 3 {
        parts.remove(1);
    }
    let side: String = parts.into_iter().take(2).collect();
    let mut cfi = Cfi::default();
    let mut indirect = false;
    let mut chars = side.chars().peekable();
    let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
        let mut digits = String::new();
        while let Some(c) = chars.next_if(char::is_ascii_digit) {
            digits.push(c);
        }
        digits.parse::<usize>().ok()
    };
    while let Some(c) = chars.next() {
        match c {
            '/' => {
                let step = Step {
                    index: number(&mut chars)?,
                    id: None,
                };
                cfi.offset = None;
                if indirect {
                    cfi.local.push(step);
                } else {
                    cfi.package.push(step);
                }
            }
            ':' => cfi.offset = Some(number(&mut chars)?),
            '!' if indirect => return None,
            '!' => indirect = true,
            '[' => {
                let mut value = String::new();
                loop {
                    match chars.next()? {
                        '^' => value.push(chars.next()?),
                        ']' => break,
                        c => value.push(c),
                    }
                }
                let last = if indirect {
                    cfi.local.last_mut()
                } else {
                    cfi.package.last_mut()
                };
                if cfi.offset.is_none()
                    && let Some(step) = last
                {
                    let id = value.split(';').next().unwrap_or("");
                    step.id = (!id.is_empty()).then(|| id.to_string());
                }
            }
            '~' | '@' => {
                while chars
                    .next_if(|c| c.is_ascii_digit() || matches!(c, '.' | ':'))
                    .is_some()
                {}
            }
            _ => return None,
        }
    }
    (cfi.package.len() == 2).then_some(cfi)
}

fn assertion(id: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(id) = id.filter(|id| !id.is_empty()) {
        out.push('[');
        for c in id.chars() {
            if matches!(c, '^' | '[' | ']' | '(' | ')' | ',' | ';' | '=') {
                out.push('^');
            }
            out.push(c);
        }
        out.push(']');
    }
    out
}

impl Places {
    pub fn open(path: &Path) -> Result<Places> {
        Ok(Places {
            epub: Epub::open(path)?,
            loaded: None,
            words: HashMap::new(),
        })
    }

    pub fn find_cfi(&mut self, cfi: &str) -> Option<Spot> {
        let place = self.at_cfi(cfi, false)?;
        self.spot(&place)
    }

    pub fn find_xpointer(&mut self, xpointer: &str, text: &str) -> Option<Spot> {
        let place = self.at_xpointer(xpointer);
        let ink: Vec<char> = text.chars().filter(is_ink).collect();
        let start = &ink[..ink.len().min(SOUGHT)];
        if ink.is_empty() {
            return self.spot(&place?);
        }
        if let Some(place) = &place
            && let words = self.words(place.section)?
            && words.agrees(words.index(place), start)
        {
            return self.spot(place);
        }
        if ink.len() < DISTINCT {
            return None;
        }
        let near = parse_xpointer(xpointer).map_or(0, |x| x.section);
        let mut sections: Vec<usize> = (0..self.epub.refs.len()).collect();
        sections.sort_by_key(|s| s.abs_diff(near));
        let mut begins = None;
        for section in sections {
            let Some(words) = self.words(section) else {
                continue;
            };
            let to = place
                .as_ref()
                .filter(|p| p.section == section)
                .map_or(0, |p| words.index(p));
            if let Some(at) = words.nearest(&ink, to) {
                return self.spot(&words.place(section, at));
            }
            if begins.is_none() {
                begins = words.nearest(start, to).map(|at| words.place(section, at));
            }
        }
        self.spot(&begins?)
    }

    pub fn find_locator(&mut self, href: &str, progression: f64, text: &str) -> Option<Spot> {
        let href = href.split(['#', '?']).next()?.trim_start_matches('/');
        let named = |item: &str| {
            let item = encoded(item);
            item == href || item == encoded(href) || item.ends_with(&format!("/{href}"))
        };
        let refs = &self.epub.refs;
        let section = refs
            .iter()
            .position(|r| named(&self.epub.items[r.item].href))?;
        let words = self.words(section)?;
        let last = words.ink.len().saturating_sub(1);
        let to = (progression.clamp(0.0, 1.0) * words.ink.len() as f64) as usize;
        let ink: Vec<char> = text.chars().filter(is_ink).collect();
        let found = (!ink.is_empty()).then(|| words.nearest(&ink, to)).flatten();
        let place = if words.ink.is_empty() {
            Place {
                section,
                path: vec![body_of(self.load(section)?)?],
                offset: None,
            }
        } else {
            words.place(section, found.unwrap_or(to.min(last)))
        };
        self.spot(&place)
    }

    pub fn sections(&self) -> usize {
        self.epub.refs.len()
    }

    pub fn size(&mut self, section: usize) -> u64 {
        let linear = self.epub.refs.get(section).filter(|r| r.linear);
        let path = linear.map(|r| self.epub.items[r.item].href.clone());
        path.map_or(0, |path| self.epub.size(&path))
    }

    pub fn section(&mut self, section: usize) -> Option<Section> {
        let item = self.epub.items[self.epub.refs.get(section)?.item].clone();
        let mut titles = Vec::new();
        titles_in(&self.epub.toc, &item.href, &mut titles);
        let root = self.load(section)?;
        let body = body_of(root)?;
        let words = Words::of(root, body);
        let mut chapters: Vec<(usize, String)> = Vec::new();
        for (title, id) in titles {
            let mut path = Vec::new();
            let offset = None;
            let at = match !id.is_empty() && find_id(root, &id, &mut path) {
                true => words.index(&Place { section, path, offset }),
                false => 0,
            };
            chapters.push((at, title));
        }
        chapters.sort_by_key(|(at, _)| *at);
        let ends = words.blocks.iter().skip(1).copied();
        let ends = ends.chain([words.ink.len()]);
        let blocks = words.blocks.iter().zip(ends);
        Some(Section {
            href: encoded(&item.href),
            media_type: item.media_type,
            ink: words.ink.len(),
            blocks: blocks.map(|(&at, end)| (at, words.excerpt(at..end))).collect(),
            chapters,
        })
    }

    pub fn contents(&mut self) -> Vec<Mark> {
        let mut found = Vec::new();
        targets(&self.epub.toc, 0, &mut found);
        let marks = found.into_iter().filter_map(|(depth, title, href, id)| {
            let mut refs = self.epub.refs.iter();
            let section = refs.position(|r| self.epub.items[r.item].href == href)?;
            let mut path = Vec::new();
            let named = !id.is_empty() && find_id(self.load(section)?, &id, &mut path);
            let offset = None;
            let at = match named {
                true => self.words(section)?.index(&Place { section, path, offset }),
                false => 0,
            };
            Some(Mark {
                depth,
                title,
                section,
                at,
            })
        });
        marks.collect()
    }

    pub fn characters(&mut self) -> usize {
        (0..self.epub.refs.len())
            .map(|section| self.characters_in(section))
            .sum()
    }

    fn characters_in(&mut self, section: usize) -> usize {
        self.words(section).map_or(0, |words| words.characters())
    }

    pub fn fraction(&mut self, spot: &Spot) -> Option<f64> {
        let section = self.at_cfi(&spot.cfi, false)?.section;
        let before: usize = (0..section).map(|s| self.characters_in(s)).sum();
        let here = spot.progression * self.characters_in(section) as f64;
        Some((before as f64 + here) / self.characters().max(1) as f64)
    }

    pub fn range(&mut self, spot: &Spot, text: &str) -> Option<String> {
        let start = self.at_cfi(&spot.cfi, false)?;
        let words = self.words(start.section)?;
        let at = words.index(&start);
        let ink: Vec<char> = text.chars().filter(is_ink).collect();
        words.ink[at..]
            .starts_with(&ink)
            .then(|| self.write_range(start.section, at..at + ink.len()))?
    }

    pub fn between(&mut self, from: &str, to: &str, text: &str) -> Option<String> {
        let (start, end) = (self.at_xpointer(from), self.at_xpointer(to));
        if let (Some(start), Some(end)) = (start, end)
            && start.section == end.section
        {
            let words = self.words(start.section)?;
            let range = words.index(&start)..words.index(&end);
            let ink: Vec<char> = text.chars().filter(is_ink).collect();
            if words
                .ink
                .get(range.clone())
                .is_some_and(|all| all.len() <= HIDDEN * ink.len() && is_within(&ink, all))
            {
                return self.write_range(start.section, range);
            }
        }
        let spot = self.find_xpointer(from, text)?;
        self.range(&spot, text)
    }

    pub fn end(&mut self, cfi: &str) -> Option<String> {
        let place = self.at_cfi(cfi, true)?;
        self.write_xpointer(place)
    }

    fn write_range(&mut self, section: usize, range: Range<usize>) -> Option<String> {
        let words = self.words(section)?;
        let last = range.clone().next_back()?;
        let mut end = words.place(section, last);
        end.offset = end.offset.map(|offset| offset + 1);
        let from = self.write_cfi(&words.place(section, range.start))?;
        let to = self.write_cfi(&end)?;
        let (item, from) = from.strip_suffix(')')?.split_once('!')?;
        let (_, to) = to.strip_suffix(')')?.split_once('!')?;
        Some(format!("{item}!,{from},{to})"))
    }

    fn words(&mut self, section: usize) -> Option<Rc<Words>> {
        if !self.words.contains_key(&section) {
            let root = self.load(section)?;
            let words = Rc::new(Words::of(root, body_of(root)?));
            self.words.insert(section, words);
        }
        self.words.get(&section).cloned()
    }

    fn spot(&mut self, place: &Place) -> Option<Spot> {
        let words = self.words(place.section)?;
        let (at, all) = (words.index(place), words.ink.len());
        let shown = (at < all).then(|| words.place(place.section, at));
        let shown = shown.filter(|p| place.offset.is_some() && p.path == place.path);
        let place = shown.as_ref().unwrap_or(place);
        let item = &self.epub.items[self.epub.refs[place.section].item];
        Some(Spot {
            href: encoded(&item.href),
            media_type: item.media_type.clone(),
            progression: at as f64 / all.max(1) as f64,
            before: words.excerpt(at.saturating_sub(AROUND)..at),
            after: words.excerpt(at..all.min(at + AROUND)),
            cfi: self.write_cfi(place)?,
            text: self.quote(place).unwrap_or_default(),
            xpointer: self.write_xpointer(place.clone())?,
        })
    }

    fn quote(&mut self, place: &Place) -> Option<String> {
        let words = self.words(place.section)?;
        let at = words.index(place);
        let (node, from) = *words.at.get(at)?;
        let mut e = self.load(place.section)?;
        for &at in &words.nodes[node] {
            match &e.children[at] {
                Node::Elem(c) => e = c,
                Node::Text(t) => {
                    let text: String = t.chars().skip(from).take(4 * QUOTE).collect();
                    let text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
                    return Some(text.chars().take(QUOTE).collect());
                }
            }
        }
        None
    }

    fn load(&mut self, section: usize) -> Option<&Elem> {
        if self.loaded.as_ref().is_none_or(|(at, _)| *at != section) {
            let item = &self.epub.items[self.epub.refs.get(section)?.item];
            if !is_xhtml(&item.media_type) {
                return None;
            }
            let href = item.href.clone();
            let root = dom::parse_chunks(&self.epub.read(&href).ok()?);
            self.loaded = Some((section, root));
        }
        self.loaded.as_ref().map(|(_, root)| root)
    }

    fn at_xpointer(&mut self, text: &str) -> Option<Place> {
        let XPath {
            section,
            steps,
            offset,
        } = parse_xpointer(text)?;
        let root = self.load(section)?;
        let mut path = vec![body_of(root)?];
        let mut e = child_elem(root, path[0])?;
        let mut pre = false;
        let steps = match steps.split_first() {
            Some((&("body", 0), rest)) => rest,
            Some(_) => return None,
            None => &[],
        };
        for (n, &(name, index)) in steps.iter().enumerate() {
            if name == "text()" {
                if n + 1 != steps.len() {
                    return None;
                }
                let (child, piece) = pieces(e, pre).into_iter().nth(index)?;
                let Node::Text(t) = &e.children[child] else {
                    return None;
                };
                path.push(child);
                return Some(Place {
                    section,
                    path,
                    offset: Some(expanded(t, &piece, pre, offset.unwrap_or(0))),
                });
            }
            let child = e
                .children
                .iter()
                .enumerate()
                .filter(|(_, c)| matches!(c, Node::Elem(c) if c.is(name)))
                .nth(index)?
                .0;
            path.push(child);
            e = child_elem(e, child)?;
            pre |= is_pre(e);
        }
        Some(Place {
            section,
            path,
            offset: None,
        })
    }

    fn write_xpointer(&mut self, place: Place) -> Option<String> {
        let section = place.section;
        let root = self.load(section)?;
        let body = child_elem(root, *place.path.first()?).filter(|e| e.is("body"))?;
        let mut out = format!("/body/DocFragment[{}]/body", section + 1);
        let mut e = body;
        let mut pre = false;
        for &at in &place.path[1..] {
            match e.children.get(at)? {
                Node::Elem(c) => {
                    let index = e.children[..at]
                        .iter()
                        .filter(|n| matches!(n, Node::Elem(s) if s.lname() == c.lname()))
                        .count();
                    out.push_str(&format!("/{}[{}]", c.lname(), index + 1));
                    e = c;
                    pre |= is_pre(e);
                }
                Node::Text(text) => {
                    let offset = place.offset.unwrap_or(0);
                    let kept = pieces(e, pre);
                    let found = kept
                        .iter()
                        .position(|(child, piece)| *child == at && offset <= piece.end);
                    if let Some(index) = found {
                        let offset = collapsed(text, &kept[index].1, pre, offset);
                        out.push_str(&format!("/text()[{}].{offset}", index + 1));
                        return Some(out);
                    }
                    let next = e.children[at..]
                        .iter()
                        .position(|n| matches!(n, Node::Elem(_)));
                    let Some(next) = next else {
                        return Some(out);
                    };
                    let mut path = place.path.clone();
                    path.truncate(path.len() - 1);
                    path.push(at + next);
                    return self.write_xpointer(Place {
                        section,
                        path,
                        offset: None,
                    });
                }
            }
        }
        Some(out)
    }

    fn at_cfi(&mut self, text: &str, end: bool) -> Option<Place> {
        let cfi = parse_cfi(text, end)?;
        let target = &cfi.package[1];
        let refs = &self.epub.refs;
        let section = refs
            .iter()
            .position(|r| target.id.is_some() && r.id == target.id)
            .or_else(|| refs.iter().position(|r| r.step == target.index))?;
        let root = self.load(section)?;
        let mut path = vec![body_of(root)?];
        let mut e = child_elem(root, path[0])?;
        let last = cfi.local.len().saturating_sub(1);
        if let Some(id) = cfi.local.last().and_then(|s| s.id.as_deref()) {
            let mut found = Vec::new();
            if find_id(root, id, &mut found) && found.first() == path.first() {
                return Some(Place {
                    section,
                    path: found,
                    offset: None,
                });
            }
        }
        for (n, step) in cfi.local.iter().enumerate().skip(1) {
            if step.index % 2 == 0 {
                let count = e.elements().count();
                if count == 0 || step.index == 0 {
                    break;
                }
                path.push(nth_elem(e, (step.index / 2).min(count) - 1)?);
                e = child_elem(e, *path.last()?)?;
                continue;
            }
            if n != last {
                return None;
            }
            let from = match step.index / 2 {
                0 => 0,
                before => nth_elem(e, before - 1)? + 1,
            };
            let mut left = cfi.offset.unwrap_or(0);
            let mut end = None;
            for (i, node) in e.children.iter().enumerate().skip(from) {
                let Node::Text(t) = node else {
                    end = end.or(Some((i, None)));
                    break;
                };
                let units = t.encode_utf16().count();
                if left < units
                    || (left == units && !matches!(e.children.get(i + 1), Some(Node::Text(_))))
                {
                    let mut passed = 0;
                    let offset = t
                        .chars()
                        .take_while(|c| {
                            passed += c.len_utf16();
                            passed <= left
                        })
                        .count();
                    end = Some((i, Some(offset)));
                    break;
                }
                left -= units.min(left);
                end = Some((i, Some(t.chars().count())));
            }
            if let Some((i, offset)) = end {
                path.push(i);
                return Some(Place {
                    section,
                    path,
                    offset,
                });
            }
        }
        Some(Place {
            section,
            path,
            offset: None,
        })
    }

    fn write_cfi(&mut self, place: &Place) -> Option<String> {
        let spine = self.epub.spine_step;
        let target = self.epub.refs.get(place.section)?.clone();
        let mut out = format!(
            "epubcfi(/{spine}/{}{}!/4",
            target.step,
            assertion(target.id.as_deref())
        );
        let root = self.load(place.section)?;
        let mut e = child_elem(root, *place.path.first()?)?;
        out.push_str(&assertion(e.attr("id")));
        for &at in &place.path[1..] {
            let before = e.children[..at]
                .iter()
                .filter(|n| matches!(n, Node::Elem(_)))
                .count();
            match e.children.get(at)? {
                Node::Elem(c) => {
                    out.push_str(&format!("/{}{}", 2 * before + 2, assertion(c.attr("id"))));
                    e = c;
                }
                Node::Text(t) => {
                    let earlier: usize = e.children[..at]
                        .iter()
                        .rev()
                        .map_while(|n| match n {
                            Node::Text(t) => Some(t.encode_utf16().count()),
                            Node::Elem(_) => None,
                        })
                        .sum();
                    let within: usize = t
                        .chars()
                        .take(place.offset.unwrap_or(0))
                        .map(char::len_utf16)
                        .sum();
                    out.push_str(&format!("/{}:{}", 2 * before + 1, earlier + within));
                }
            }
        }
        out.push(')');
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head>
<body>
  <h1 id="top">One</h1>
  <p>A plain
     sentence   with spaces.</p>
  <p>
    <i>Leading</i> then <b>bold</b> and
    more 😀 text<!-- note --> after.
  </p>
  <div>Loose text
    <p>Inner</p>
    <p>Other</p>
    tail &amp; end
  </div>
  <pre>  keep
   this
		code	tab</pre>
  <div class="a.b"><img src="a.png"/></div>
</body></html>"#;

    fn places(chapter: &str) -> (tempfile::TempDir, Places) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "book.opf",
                r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest>
                <item id="cover" href="cover.svg" media-type="image/svg+xml"/>
                <item id="one" href="one.xhtml" media-type="application/xhtml+xml"/>
                <item id="two" href="two.xhtml" media-type="application/xhtml+xml"/>
                </manifest><spine><itemref idref="cover"/><itemref idref="gone"/><itemref idref="one" id="r[1]"/><itemref idref="two"/></spine></package>"#,
            ),
            ("cover.svg", "<svg/>"),
            ("one.xhtml", chapter),
            ("two.xhtml", "<html><body><p>Two</p></body></html>"),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let places = Places::open(&path).unwrap();
        (dir, places)
    }

    fn cfi_of(places: &mut Places, xpointer: &str) -> Option<String> {
        places.find_xpointer(xpointer, "").map(|spot| spot.cfi)
    }

    fn xpointer_of(places: &mut Places, cfi: &str) -> Option<String> {
        places.find_cfi(cfi).map(|spot| spot.xpointer)
    }

    fn text_at(places: &mut Places, place: &Place) -> String {
        let mut e = places.load(place.section).unwrap();
        for &at in &place.path {
            match &e.children[at] {
                Node::Elem(c) => e = c,
                Node::Text(t) => {
                    return t.chars().skip(place.offset.unwrap()).take(6).collect();
                }
            }
        }
        format!("<{}>", e.name)
    }

    #[test]
    fn both_notations_name_the_same_words() {
        let (_dir, mut places) = places(CHAPTER);
        for (xpointer, cfi, text) in [
            ("/p[1]/text().0", "/4/1:0", "A plai"),
            ("/p[1]/text().8", "/4/1:13", "senten"),
            ("/p[1]/text()[1].17", "/4/1:24", "with s"),
            ("/p[2]/i[1]/text()[1].3", "/6/2/1:3", "ding"),
            ("/p[2]/text()[1].1", "/6/3:1", "then "),
            ("/p[2]/text()[2].5", "/6/5:9", "more \u{1f600}"),
            ("/p[2]/text()[2].12", "/6/5:17", "text"),
            ("/p[2]/text()[3].1", "/6/5:22", "after."),
            ("/div[1]/text()[1].6", "/8/1:6", "text\n "),
            ("/div[1]/p[2]/text()[1].0", "/8/4/1:0", "Other"),
            ("/div[1]/text()[2].6", "/8/5:10", "& end\n"),
            ("/pre[1]/text()[1].7", "/10/1:7", "   thi"),
            ("/pre[1]/text()[1].30", "/10/1:17", "code\tt"),
            ("/pre[1]/text()[1].38", "/10/1:22", "tab"),
            ("/div[2]/img[1]", "/12/2", "<img>"),
            ("/h1[1]", "/2[top]", "<h1>"),
            ("", "", "<body>"),
        ] {
            let full = format!("/body/DocFragment[2]/body{xpointer}");
            let whole = format!("epubcfi(/6/6[r^[1^]]!/4{cfi})");
            let place = places.at_xpointer(&full).unwrap();
            assert_eq!(text_at(&mut places, &place), text, "{xpointer}");
            assert_eq!(places.write_cfi(&place).unwrap(), whole, "{xpointer}");
            assert_eq!(places.at_cfi(&whole, false).unwrap(), place, "{cfi}");
            let back = places.write_xpointer(place.clone()).unwrap();
            assert_eq!(back, full.replace("text().", "text()[1]."), "{cfi}");
            assert_eq!(places.at_xpointer(&back).unwrap(), place);
        }
    }

    #[test]
    fn a_place_between_words_is_the_next_word() {
        let (_dir, mut places) = places(CHAPTER);
        for (cfi, xpointer, found) in [
            ("/6/3:0", "/p[2]/text()[1].1", "/6/3:1"),
            ("/4/1:21", "/p[1]/text()[1].17", "/4/1:24"),
            ("/8/1:10", "/div[1]/text()[1].10", "/8/1:10"),
        ] {
            let spot = places.find_cfi(&format!("epubcfi(/6/6!/4{cfi})")).unwrap();
            assert_eq!(
                spot.xpointer,
                format!("/body/DocFragment[2]/body{xpointer}")
            );
            assert_eq!(spot.cfi, format!("epubcfi(/6/6[r^[1^]]!/4{found})"));
        }
    }

    #[test]
    fn positions_of_other_readers_are_understood() {
        let (_dir, mut places) = places(CHAPTER);
        let at = "/body/DocFragment[2]/body/p[2]/text()[2].5";
        for cfi in [
            "epubcfi(/6/6!/4/6/5:9)",
            "epubcfi(/6/6!/4/6,/5:9,/5:12)",
            "epubcfi(/6/6[r^[1^]]!/4/6/5:9[more;s=a])",
        ] {
            assert_eq!(xpointer_of(&mut places, cfi).as_deref(), Some(at), "{cfi}");
        }
        for (cfi, xpointer) in [
            ("epubcfi(/6/6!)", ""),
            ("epubcfi(/6/6!/4/7:1)", "/div[1]"),
            ("epubcfi(/6/6!/4/12/1:0)", "/div[2]/img[1]"),
            ("epubcfi(/6/6!/4/6/1:2)", "/p[2]/i[1]"),
        ] {
            let full = format!("/body/DocFragment[2]/body{xpointer}");
            assert_eq!(
                xpointer_of(&mut places, cfi).as_deref(),
                Some(full.as_str()),
                "{cfi}"
            );
        }
        assert_eq!(
            cfi_of(&mut places, "/body/DocFragment[2]/body/div[2]/img.0").as_deref(),
            Some("epubcfi(/6/6[r^[1^]]!/4/12/2)")
        );
        assert_eq!(
            cfi_of(&mut places, "/body/DocFragment[3]/body/p/text().1").as_deref(),
            Some("epubcfi(/6/8!/4/2/1:1)")
        );
    }

    #[test]
    fn what_is_not_in_the_book_has_no_position() {
        let (_dir, mut places) = places(CHAPTER);
        for xpointer in [
            "",
            "12",
            "/body/DocFragment[1]/body/p",
            "/body/DocFragment[9]/body/p",
            "/body/DocFragment[0]/body/p",
            "/body/DocFragment[2]/body/p[9]/text().0",
            "/body/DocFragment[2]/body/p[1]/text()[2].0",
            "/body/DocFragment[2]/body/text()/p",
        ] {
            assert_eq!(cfi_of(&mut places, xpointer), None, "{xpointer}");
        }
        for cfi in [
            "",
            "epubcfi()",
            "epubcfi(/6)",
            "epubcfi(/6/2!/4)",
            "epubcfi(/6/40!/4)",
            "epubcfi(/6/6!/x)",
        ] {
            assert_eq!(xpointer_of(&mut places, cfi), None, "{cfi}");
        }
    }

    #[test]
    fn a_place_that_does_not_fit_is_found_by_its_text() {
        let (_dir, mut places) = places(CHAPTER);
        let at = |places: &mut Places, xpointer: &str, text: &str| {
            places.find_xpointer(xpointer, text).map(|spot| {
                (
                    spot.xpointer.replace("/body/DocFragment[2]/body", ""),
                    spot.text,
                )
            })
        };
        let sentence = "sentence with\nspaces. Lea\u{ad}ding then bold";
        let found = Some((
            "/p[1]/text()[1].8".to_string(),
            "sentence with spaces.".to_string(),
        ));
        for wrong in [
            "/body/DocFragment[2]/body/p[1]/text().8",
            "/body/DocFragment[2]/body/p[2]/text()[1].1",
            "/body/DocFragment[2]/body/section/p[7]/text().8",
            "/body/DocFragment[3]/body/p/text().0",
            "/body/DocFragment[40]/body/p/text().0",
        ] {
            assert_eq!(at(&mut places, wrong, sentence), found, "{wrong}");
        }
        let two = "/body/DocFragment[2]/body/p[2]/text()[1].1";
        assert_eq!(at(&mut places, two, "sentence"), None);
        assert_eq!(
            at(&mut places, two, "words that are in no chapter at all"),
            None
        );
        assert_eq!(at(&mut places, two, "then"), at(&mut places, two, ""));
        assert_eq!(
            at(&mut places, "/body/DocFragment[2]/body/p[1]", ""),
            Some(("/p[1]".into(), "A plain sentence with spaces.".into()))
        );
    }

    #[test]
    fn repeated_text_is_found_where_it_is_closest() {
        let line = "<p>The same line stands in this chapter often.</p>";
        let chapter = format!("<html><body>{}</body></html>", line.repeat(9));
        let (_dir, mut places) = places(&chapter);
        let spot = places
            .find_xpointer(
                "/body/DocFragment[2]/body/p[6]/text().3",
                "The same line stands in this chapter often.",
            )
            .unwrap();
        assert_eq!(spot.xpointer, "/body/DocFragment[2]/body/p[6]/text()[1].0");
    }

    #[test]
    fn more_text_tells_repeated_places_apart() {
        let chapter = "<html><body><p>The same line stands in this chapter often, with one end.</p>\
            <p>The same line stands in this chapter often, with another end.</p></body></html>";
        let (_dir, mut places) = places(chapter);
        let mut find = |text: &str| {
            let spot = places.find_xpointer("/body/DocFragment[2]/body/div/p/text().0", text);
            spot.map(|s| s.xpointer.replace("/body/DocFragment[2]/body", ""))
        };
        let line = "The same line stands in this chapter often, with";
        assert_eq!(
            find(&format!("{line} another")).as_deref(),
            Some("/p[2]/text()[1].0")
        );
        assert_eq!(
            find(&format!("{line} one")).as_deref(),
            Some("/p[1]/text()[1].0")
        );
        assert_eq!(
            find(&format!("{line} a third")).as_deref(),
            Some("/p[1]/text()[1].0")
        );
    }

    #[test]
    fn a_locator_names_the_same_place() {
        let (_dir, mut places) = places(CHAPTER);
        let cfi = "epubcfi(/6/6[r^[1^]]!/4/6/3:1)";
        let spot = places.find_cfi(cfi).unwrap();
        assert_eq!(
            (spot.href.as_str(), spot.media_type.as_str()),
            ("one.xhtml", "application/xhtml+xml")
        );
        assert_eq!(spot.before, "One A plain sentence with spaces. Leading");
        assert_eq!(
            spot.after,
            "then bold and more \u{1f600} text after. Loose text Inner"
        );
        assert!(
            (0.2..0.5).contains(&spot.progression),
            "{}",
            spot.progression
        );
        for (href, progression, text) in [
            ("one.xhtml", spot.progression, spot.after.as_str()),
            ("/one.xhtml#top", 0.0, "then\nbold and"),
            ("one.xhtml", spot.progression, ""),
            ("one.xhtml", spot.progression, "words that are not in it"),
        ] {
            let found = places.find_locator(href, progression, text).unwrap();
            assert_eq!(found, spot, "{href} {progression} {text}");
        }
        let range = places.range(&spot, "then bold").unwrap();
        assert_eq!(range, "epubcfi(/6/6[r^[1^]]!,/4/6/3:1,/4/6/4/1:4)");
        let end = "/body/DocFragment[2]/body/p[2]/b[1]/text()[1].4";
        assert_eq!(places.end(&range).as_deref(), Some(end));
        assert_eq!(places.find_cfi(&range), Some(spot.clone()));
        assert_eq!(places.range(&spot, "bold"), None);
        assert_eq!(places.range(&spot, " "), None);
        let end = places.find_locator("one.xhtml", 1.0, "").unwrap();
        assert_eq!(end.after, "b");
        assert_eq!(places.find_locator("three.xhtml", 0.0, ""), None);
        assert_eq!(places.find_locator("cover.svg", 0.0, ""), None);
    }

    #[test]
    fn a_highlight_is_a_range_in_the_book() {
        let body = "<p>shown <b>hidden</b> again</p><p>and more words of the same book</p>";
        let (_dir, mut places) = places(&format!("<html><body>{body}</body></html>"));
        let at = |rest: &str| format!("/body/DocFragment[2]/body/{rest}");
        let range = |rest: &str| Some(format!("epubcfi(/6/6[r^[1^]]!,{rest})"));
        let (from, to) = (at("p[1]/text()[1].0"), at("p[1]/text()[2].6"));
        let whole = range("/4/2/1:0,/4/2/3:6");
        assert_eq!(places.between(&from, &to, "shown hidden again"), whole);
        assert_eq!(places.between(&from, &to, "shown again"), whole);
        assert_eq!(places.between(&from, &to, "other words"), None);
        let moved = "more words of the same book";
        let there = range("/4/4/1:4,/4/4/1:31");
        assert_eq!(places.between(&from, &to, moved), there);
        assert_eq!(places.between(&from, "", moved), there);
        assert_eq!(places.between(&to, &from, "shown again"), None);
        let end = places.end(&there.unwrap());
        assert_eq!(end, Some(at("p[2]/text()[1].31")));
        assert_eq!(
            places.end("epubcfi(/6/6!/4/2/1:3)"),
            Some(at("p[1]/text()[1].3"))
        );
    }

    #[test]
    fn a_chapter_without_words_is_a_place_too() {
        let (_dir, mut places) = places("<html><body><img src='a.png'/></body></html>");
        let spot = places.find_locator("one.xhtml", 0.5, "").unwrap();
        assert_eq!(spot.cfi, "epubcfi(/6/6[r^[1^]]!/4)");
        assert_eq!(
            (spot.progression, spot.before.as_str(), spot.after.as_str()),
            (0.0, "", "")
        );
    }

    #[test]
    fn a_section_is_read_in_the_paragraphs_of_the_book() {
        let body = "<h1>One</h1><div>Two <b>of</b>\n them<p>Three</p></div><p> </p><p>Fo\u{ad}ur<br/>five</p>";
        let (_dir, mut places) = places(&format!("<html><body>{body}</body></html>"));
        assert_eq!((places.sections(), places.section(0)), (3, None));
        let section = places.section(1).unwrap();
        let blocks = [(0, "One"), (3, "Two of them"), (12, "Three"), (17, "Four five")];
        let blocks = blocks.map(|(at, text)| (at, text.to_string()));
        assert_eq!(section.blocks, blocks);
        assert_eq!((section.href.as_str(), section.ink), ("one.xhtml", 25));
        let spot = places.find_locator("one.xhtml", 12.0 / 25.0, "").unwrap();
        assert!(spot.after.starts_with("Three"));
    }

    #[test]
    fn characters_are_counted_as_they_are_read() {
        let (_dir, mut places) = places("<html><body><p>Two \n words</p><p>and</p></body></html>");
        assert_eq!(places.characters(), " Two words and Two".len());
        let spot = places.find_locator("two.xhtml", 0.0, "").unwrap();
        assert_eq!(places.fraction(&spot), Some(14.0 / 18.0));
    }

    #[test]
    fn long_text_is_counted_in_the_pieces_of_the_reader() {
        let words = "word ".repeat(4000);
        let chapter = format!("<html><body><p>{words}</p></body></html>");
        let (_dir, mut places) = places(&chapter);
        let cfi = "epubcfi(/6/6[r^[1^]]!/4/2/1:10000)";
        let xpointer = xpointer_of(&mut places, cfi).unwrap();
        assert_eq!(xpointer, "/body/DocFragment[2]/body/p[1]/text()[2].1810");
        assert_eq!(cfi_of(&mut places, &xpointer).as_deref(), Some(cfi));
    }
}
