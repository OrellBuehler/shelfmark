use std::collections::HashMap;
use std::ops::Range;

use blitz_dom::{BaseDocument, NodeId};
use icu_segmenter::SentenceSegmenter;
use icu_segmenter::options::SentenceBreakInvariantOptions;
use roxmltree::Node;

use crate::book::Book;
use crate::chapter;
use crate::container;
use crate::embeds::MEDIA;
use crate::fixes::{all, custom, tag};
use crate::text::{ChapterText, OBJECT, Segment};
use crate::xml;

const NOTES: &[&str] = &[
    "footnote",
    "footnotes",
    "endnote",
    "endnotes",
    "rearnote",
    "rearnotes",
    "note",
    "doc-footnote",
    "doc-endnote",
    "doc-endnotes",
];
const PAGE_NUMBERS: &[&str] = &["pagebreak", "doc-pagebreak"];
pub const NOTE_LINKS: &[&str] = &["noteref", "doc-noteref"];
const GROUPS: &[&str] = &["table", "list"];
const TITLES: &[&str] = &["prof", "gen", "rev", "vol", "fig", "ca", "etc"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Text,
    Note,
    PageNumber,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skip {
    pub notes: bool,
    pub page_numbers: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub path: String,
    pub start: f64,
    pub end: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub range: Range<usize>,
    pub ipa: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub section: usize,
    pub index: usize,
    pub range: Range<usize>,
    pub element: Option<String>,
    pub clip: Option<Clip>,
    pub text: String,
    pub language: Option<String>,
    pub sounds: Vec<Sound>,
    pub role: Role,
    pub group_end: Option<usize>,
}

impl Skip {
    pub fn covers(&self, part: &Part) -> bool {
        match part.role {
            Role::Text => false,
            Role::Note => self.notes,
            Role::PageNumber => self.page_numbers,
        }
    }
}

enum Say {
    Ipa(String),
    Words(String),
}

struct Lexeme {
    written: String,
    language: Option<String>,
    say: Say,
}

struct Speaker<'a> {
    book: &'a Book,
    doc: &'a BaseDocument,
    text: &'a ChapterText,
    silent: Vec<Range<usize>>,
    inline: Vec<Range<usize>>,
    notes: Vec<Range<usize>>,
    page_numbers: Vec<Range<usize>>,
    groups: Vec<Range<usize>>,
    phonemes: Vec<(Range<usize>, String)>,
    lexicon: Vec<Lexeme>,
}

struct Recording {
    target: Option<String>,
    clip: Option<Clip>,
    role: Role,
    group: Option<usize>,
}

pub fn clock(value: &str) -> Option<f64> {
    let value = value.trim();
    let value = value.strip_prefix("npt=").unwrap_or(value);
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
    if value.contains(':') {
        let mut parts = value.rsplit(':');
        let seconds = number(parts.next()?)?;
        let minutes = number(parts.next()?)?;
        let hours = parts.next().map_or(Some(0.0), number)?;
        return Some(hours * 3600.0 + minutes * 60.0 + seconds);
    }
    let units = [("ms", 0.001), ("min", 60.0), ("h", 3600.0), ("s", 1.0), ("", 1.0)];
    let (unit, seconds) = units.into_iter().find(|(unit, _)| value.ends_with(unit))?;
    number(&value[..value.len() - unit.len()]).map(|n| n * seconds)
}

fn role_of(names: &[&str]) -> Role {
    let any = |known: &[&str]| names.iter().any(|name| known.contains(name));
    match () {
        _ if any(PAGE_NUMBERS) => Role::PageNumber,
        _ if any(NOTES) => Role::Note,
        _ => Role::Text,
    }
}

fn recordings(book: &Book, section: usize) -> Vec<Recording> {
    let own = &book.package.sections[section];
    let Some(overlay) = &own.overlay else {
        return Vec::new();
    };
    let Some(text) = book.container.read_text(overlay).ok() else {
        return Vec::new();
    };
    let Some(text) = xml::prepare(&text) else {
        return Vec::new();
    };
    let Some(document) = xml::parse(&text) else {
        return Vec::new();
    };
    let file = |node: Node| {
        let url = container::resolve(overlay, node.attribute("src")?)?;
        let path = container::path(&url)?;
        let path = book.container.find(&path)?.to_string();
        Some((path, url.fragment().map(str::to_string)))
    };
    let mut found = Vec::new();
    for (at, par) in document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "par")
        .enumerate()
    {
        let target = xml::child(par, "text").and_then(&file);
        let is_here = target
            .as_ref()
            .is_some_and(|(path, _)| *path == own.href || own.replaces.contains(path));
        if !is_here || at >= 1 << 20 {
            continue;
        }
        let audio = xml::child(par, "audio");
        let time = |name: &str| audio.and_then(|audio| clock(audio.attribute(name)?));
        let clip = audio.and_then(file).map(|(path, _)| Clip {
            path,
            start: time("clipBegin").unwrap_or(0.0),
            end: time("clipEnd"),
        });
        let outside = || par.ancestors().filter(|node| node.is_element());
        let names: Vec<&str> = outside().flat_map(|node| xml::epub_types(node)).collect();
        let group = outside()
            .filter(|node| *node != par && xml::epub_types(*node).any(|name| GROUPS.contains(&name)))
            .last();
        found.push(Recording {
            target: target.and_then(|(_, fragment)| fragment).filter(|id| !id.is_empty()),
            clip: clip.filter(|clip| clip.end.is_none_or(|end| end > clip.start)),
            role: role_of(&names),
            group: group.map(|node| node.id().get_usize()),
        });
    }
    found
}

pub fn attributes<'a>(doc: &'a BaseDocument, node: NodeId, names: &[&str]) -> Vec<&'a str> {
    let element = doc.get_node(node).and_then(|node| node.element_data());
    element
        .into_iter()
        .flat_map(|element| element.attrs().iter())
        .filter(|attribute| names.contains(&&*attribute.name.local))
        .map(|attribute| attribute.value.as_str())
        .collect()
}

fn lexicon(book: &Book, doc: &BaseDocument) -> Vec<Lexeme> {
    let base = container::path(doc.base_url()).unwrap_or_default();
    let mut lexemes = Vec::new();
    for link in all(doc, "link[rel~=pronunciation]") {
        let href = attributes(doc, link, &["href"]).first().copied();
        let path = href
            .and_then(|href| container::resolve(&base, href))
            .and_then(|url| container::path(&url));
        let Some(text) = path.and_then(|path| book.container.read_text(&path).ok()) else {
            continue;
        };
        let Some(text) = xml::prepare(&text) else {
            continue;
        };
        if let Some(document) = xml::parse(&text) {
            read_lexicon(document.root_element(), &mut lexemes);
        }
    }
    lexemes.sort_by_key(|lexeme| std::cmp::Reverse(lexeme.written.len()));
    lexemes
}

fn read_lexicon(root: Node, lexemes: &mut Vec<Lexeme>) {
    let language = root
        .attributes()
        .find(|attribute| attribute.name() == "lang")
        .map(|attribute| attribute.value().to_ascii_lowercase());
    let alphabet = root.attribute("alphabet").unwrap_or("ipa");
    for lexeme in xml::children(root, "lexeme") {
        let phoneme = || {
            let preferred = xml::children(lexeme, "phoneme").find(|node| node.attribute("prefer") == Some("true"));
            let node = preferred.or_else(|| xml::child(lexeme, "phoneme"))?;
            let ipa = to_ipa(&xml::text(node), node.attribute("alphabet").unwrap_or(alphabet));
            Some(Say::Ipa(ipa)).filter(|say| matches!(say, Say::Ipa(ipa) if !ipa.is_empty()))
        };
        let alias = || xml::child(lexeme, "alias").map(|node| Say::Words(xml::text(node)));
        for written in xml::children(lexeme, "grapheme") {
            let written = xml::text(written);
            if let Some(say) = phoneme().or_else(alias).filter(|_| !written.is_empty()) {
                lexemes.push(Lexeme {
                    written,
                    language: language.clone(),
                    say,
                });
            }
        }
    }
}

const SAMPA: &[(&str, &str)] = &[
    ("_\"", "\u{308}"),
    ("_+", "\u{31f}"),
    ("_-", "\u{320}"),
    ("_/", "\u{30c}"),
    ("_0", "\u{325}"),
    ("_=", "\u{329}"),
    ("_>", "ʼ"),
    ("_?\\", "ˤ"),
    ("_\\", "\u{302}"),
    ("_^", "\u{32f}"),
    ("_}", "\u{31a}"),
    ("_`", "˞"),
    ("_~", "\u{303}"),
    ("_A", "\u{318}"),
    ("_a", "\u{33a}"),
    ("_B", "\u{30f}"),
    ("_c", "\u{31c}"),
    ("_d", "\u{32a}"),
    ("_e", "\u{334}"),
    ("_F", "\u{302}"),
    ("_G", "ˠ"),
    ("_H", "\u{301}"),
    ("_h", "ʰ"),
    ("_j", "ʲ"),
    ("_k", "\u{330}"),
    ("_L", "\u{300}"),
    ("_l", "ˡ"),
    ("_M", "\u{304}"),
    ("_m", "\u{33b}"),
    ("_N", "\u{33c}"),
    ("_n", "ⁿ"),
    ("_O", "\u{339}"),
    ("_o", "\u{31e}"),
    ("_q", "\u{319}"),
    ("_R", "\u{30c}"),
    ("_r", "\u{31d}"),
    ("_T", "\u{30b}"),
    ("_t", "\u{324}"),
    ("_v", "\u{32c}"),
    ("_w", "ʷ"),
    ("_X", "\u{306}"),
    ("_x", "\u{33d}"),
    ("b_<", "ɓ"),
    ("d_<", "ɗ"),
    ("g_<", "ɠ"),
    ("J\\_<", "ʄ"),
    ("G\\_<", "ʛ"),
    ("|\\|\\", "ǁ"),
    ("||", "‖"),
    ("<\\", "ʢ"),
    (">\\", "ʡ"),
    ("?\\", "ʕ"),
    ("!\\", "ǃ"),
    ("|\\", "ǀ"),
    ("=\\", "ǂ"),
    ("-\\", "‿"),
    (":\\", "ˑ"),
    ("3\\", "ɞ"),
    ("@\\", "ɘ"),
    ("@`", "ɚ"),
    ("B\\", "ʙ"),
    ("G\\", "ɢ"),
    ("H\\", "ʜ"),
    ("I\\", "ᵻ"),
    ("J\\", "ɟ"),
    ("K\\", "ɮ"),
    ("L\\", "ʟ"),
    ("M\\", "ɰ"),
    ("N\\", "ɴ"),
    ("O\\", "ʘ"),
    ("R\\", "ʀ"),
    ("U\\", "ᵿ"),
    ("X\\", "ħ"),
    ("h\\", "ɦ"),
    ("j\\", "ʝ"),
    ("l\\", "ɺ"),
    ("p\\", "ɸ"),
    ("r\\`", "ɻ"),
    ("r\\", "ɹ"),
    ("s\\", "ɕ"),
    ("v\\", "ʋ"),
    ("x\\", "ɧ"),
    ("z\\", "ʑ"),
    ("d`", "ɖ"),
    ("l`", "ɭ"),
    ("n`", "ɳ"),
    ("r`", "ɽ"),
    ("s`", "ʂ"),
    ("t`", "ʈ"),
    ("z`", "ʐ"),
    ("A", "ɑ"),
    ("B", "β"),
    ("C", "ç"),
    ("D", "ð"),
    ("E", "ɛ"),
    ("F", "ɱ"),
    ("G", "ɣ"),
    ("H", "ɥ"),
    ("I", "ɪ"),
    ("J", "ɲ"),
    ("K", "ɬ"),
    ("L", "ʎ"),
    ("M", "ɯ"),
    ("N", "ŋ"),
    ("O", "ɔ"),
    ("P", "ʋ"),
    ("Q", "ɒ"),
    ("R", "ʁ"),
    ("S", "ʃ"),
    ("T", "θ"),
    ("U", "ʊ"),
    ("V", "ʌ"),
    ("W", "ʍ"),
    ("X", "χ"),
    ("Y", "ʏ"),
    ("Z", "ʒ"),
    ("g", "ɡ"),
    ("1", "ɨ"),
    ("2", "ø"),
    ("3", "ɜ"),
    ("4", "ɾ"),
    ("5", "ɫ"),
    ("6", "ɐ"),
    ("7", "ɤ"),
    ("8", "ɵ"),
    ("9", "œ"),
    ("&", "ɶ"),
    ("@", "ə"),
    ("{", "æ"),
    ("}", "ʉ"),
    ("?", "ʔ"),
    (":", "ː"),
    ("\"", "ˈ"),
    ("%", "ˌ"),
    ("'", "ʲ"),
    ("=", "\u{329}"),
    ("~", "\u{303}"),
    ("`", "˞"),
    ("|", "|"),
    ("-", ""),
];

fn to_ipa(sounds: &str, alphabet: &str) -> String {
    let sounds = sounds.trim();
    if !alphabet.to_ascii_lowercase().contains("sampa") {
        return sounds.to_string();
    }
    let mut out = String::new();
    let mut rest = sounds;
    while let Some(next) = rest.chars().next() {
        let known = SAMPA.iter().find(|(sampa, _)| rest.starts_with(sampa));
        let (length, ipa) = known.map_or((next.len_utf8(), &rest[..next.len_utf8()]), |(sampa, ipa)| {
            (sampa.len(), *ipa)
        });
        out.push_str(ipa);
        rest = &rest[length..];
    }
    out
}

fn is_unfinished(sentence: &str) -> bool {
    let Some(before) = sentence.trim_end().strip_suffix('.') else {
        return false;
    };
    let word = before.rsplit([' ', '\u{a0}', '(', '“', '"', '„', '«']).next();
    let word = word.unwrap_or_default().to_lowercase();
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    let short = letters == word.chars().count() && word.is_ascii() && word.len() <= 3;
    letters > 0
        && (letters == 1
            || short && !word.contains(['a', 'e', 'i', 'o', 'u'])
            || word.contains('.')
            || TITLES.contains(&word.as_str()))
}

fn sentences(text: &str) -> Vec<Range<usize>> {
    let flat = text.replace(['\n', '\r', '\t', '\u{c}'], " ");
    let segmenter = SentenceSegmenter::new(SentenceBreakInvariantOptions::default());
    let ends: Vec<usize> = segmenter.segment_str(&flat).skip(1).collect();
    let mut found = Vec::new();
    let mut start = 0;
    for end in ends {
        if flat[end..].starts_with(char::is_lowercase) || end < flat.len() && is_unfinished(&flat[start..end]) {
            continue;
        }
        found.push(start..end);
        start = end;
    }
    found
}

impl Speaker<'_> {
    fn collect(&mut self, shown: &dyn Fn(&Segment) -> bool) {
        for id in all(self.doc, "*") {
            let (Some(node), Some(range)) = (self.doc.get_node(id), self.text.element(id)) else {
                continue;
            };
            let names: Vec<&str> = attributes(self.doc, id, &["type", "epub:type", "role"])
                .into_iter()
                .flat_map(str::split_ascii_whitespace)
                .collect();
            match role_of(&names) {
                Role::Note => self.notes.push(range.clone()),
                Role::PageNumber => {
                    self.page_numbers.push(range.clone());
                    self.inline.push(range.clone());
                }
                Role::Text => {}
            }
            let is_link = names.iter().any(|name| NOTE_LINKS.contains(name));
            if is_link && !self.text.plain(range.clone()).chars().any(char::is_alphabetic) {
                self.inline.push(range.clone());
            }
            if matches!(tag(node), "table" | "ul" | "ol" | "dl")
                && self.groups.last().is_none_or(|last| last.end <= range.start)
            {
                self.groups.push(range.clone());
            }
            let quiet = node
                .primary_styles()
                .and_then(|styles| custom(&styles, "speak"))
                .is_some_and(|speak| matches!(speak.as_str(), "none" | "never"));
            if quiet || matches!(tag(node), "rt" | "rp") || attributes(self.doc, id, &["aria-hidden"]).contains(&"true")
            {
                self.silent.push(range.clone());
            }
            if let Some(sounds) = attributes(self.doc, id, &["ph", "ssml:ph"]).first() {
                let ipa = to_ipa(sounds, self.alphabet(id));
                if !ipa.is_empty() && !range.is_empty() {
                    self.phonemes.push((range, ipa));
                }
            }
        }
        for segment in self.text.segments.iter().filter(|segment| !shown(segment)) {
            self.silent.push(segment.start..segment.start + segment.len);
        }
    }

    fn alphabet(&self, node: NodeId) -> &str {
        let mut current = Some(node);
        while let Some(id) = current {
            if let Some(alphabet) = attributes(self.doc, id, &["alphabet", "ssml:alphabet"]).first() {
                return alphabet;
            }
            current = self.doc.get_node(id).and_then(|node| node.parent);
        }
        "ipa"
    }

    fn said(&self, range: &Range<usize>, language: Option<&str>) -> (String, Vec<Sound>) {
        let touches = |other: &&Range<usize>| other.start < range.end && other.end > range.start;
        let covers = |other: &Range<usize>| other.start <= range.start && other.end >= range.end;
        let inline = self.inline.iter().filter(touches).filter(|inline| !covers(inline));
        let silent: Vec<&Range<usize>> = self.silent.iter().filter(touches).chain(inline).collect();
        let phonemes: Vec<&(Range<usize>, String)> =
            self.phonemes.iter().filter(|(range, _)| touches(&range)).collect();
        let mut breaks = self.text.breaks_in(range).iter().peekable();
        let mut out = String::new();
        let mut sounds: Vec<Sound> = Vec::new();
        let mut speaking = None;
        let mut gap = "";
        for (at, c) in self.text.raw[range.clone()].char_indices() {
            let at = range.start + at;
            while breaks.next_if(|b| **b <= at).is_some() {
                gap = "\n";
            }
            if silent.iter().any(|range| range.contains(&at)) {
                continue;
            }
            let mut word = [0; 4];
            let word = match c {
                ' ' | '\t' | '\n' | '\r' | '\u{c}' => {
                    gap = if gap == "\n" { gap } else { " " };
                    continue;
                }
                '\u{ad}' => continue,
                OBJECT => {
                    let alt = self.alt(at);
                    if alt.is_empty() {
                        continue;
                    }
                    if gap.is_empty() {
                        gap = " ";
                    }
                    alt
                }
                c => &*c.encode_utf8(&mut word),
            };
            if !out.is_empty() {
                out.push_str(gap);
            }
            gap = if c == OBJECT { " " } else { "" };
            let phoneme = phonemes.iter().position(|(range, _)| range.contains(&at));
            let start = out.len();
            out.push_str(word);
            if let Some(index) = phoneme {
                match sounds.last_mut().filter(|_| speaking == phoneme) {
                    Some(sound) => sound.range.end = out.len(),
                    None => sounds.push(Sound {
                        range: start..out.len(),
                        ipa: phonemes[index].1.clone(),
                    }),
                }
            }
            speaking = phoneme;
        }
        self.look_up(out, sounds, language)
    }

    fn look_up(&self, text: String, mut sounds: Vec<Sound>, language: Option<&str>) -> (String, Vec<Sound>) {
        let primary = |language: &str| language.split('-').next().unwrap_or_default().to_ascii_lowercase();
        let mut aliases: Vec<(Range<usize>, &str)> = Vec::new();
        for lexeme in &self.lexicon {
            let fits = lexeme.language.as_deref().zip(language);
            if fits.is_some_and(|(a, b)| primary(a) != primary(b)) {
                continue;
            }
            for (start, found) in text.match_indices(&lexeme.written) {
                let range = start..start + found.len();
                let joins = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                let taken = |other: &Range<usize>| other.start < range.end && other.end > range.start;
                if joins(text[..range.start].chars().next_back())
                    || joins(text[range.end..].chars().next())
                    || sounds.iter().any(|sound| taken(&sound.range))
                    || aliases.iter().any(|(other, _)| taken(other))
                {
                    continue;
                }
                match &lexeme.say {
                    Say::Ipa(ipa) => sounds.push(Sound {
                        range,
                        ipa: ipa.clone(),
                    }),
                    Say::Words(words) => aliases.push((range, words)),
                }
            }
        }
        sounds.sort_by_key(|sound| sound.range.start);
        aliases.sort_by_key(|(range, _)| range.start);
        let mut out = text;
        for (range, words) in aliases.into_iter().rev() {
            for sound in sounds.iter_mut().filter(|sound| sound.range.start >= range.end) {
                let moved = |at: usize| at + words.len() - range.len();
                sound.range = moved(sound.range.start)..moved(sound.range.end);
            }
            out.replace_range(range, words);
        }
        (out, sounds)
    }

    fn alt(&self, at: usize) -> &str {
        let object = self.text.objects.iter().find(|(offset, _)| *offset == at);
        object
            .and_then(|(_, node)| attributes(self.doc, *node, &["alt"]).first().copied())
            .unwrap_or_default()
            .trim()
    }

    fn language(&self, range: &Range<usize>, known: &mut HashMap<NodeId, Option<String>>) -> Option<String> {
        let segments = self.text.segments_in(range).iter();
        let longest = segments.max_by_key(|segment| {
            let end = (segment.start + segment.len).min(range.end);
            end - segment.start.max(range.start)
        });
        longest
            .and_then(|segment| chapter::language(self.doc, segment.node, known))
            .filter(|language| !language.is_empty())
            .or_else(|| self.book.package.metadata.languages.first().cloned())
    }

    fn role(&self, range: &Range<usize>) -> Role {
        let inside = |ranges: &[Range<usize>]| {
            ranges
                .iter()
                .any(|other| other.start <= range.start && other.end >= range.end && !range.is_empty())
        };
        match () {
            _ if inside(&self.page_numbers) => Role::PageNumber,
            _ if inside(&self.notes) => Role::Note,
            _ => Role::Text,
        }
    }

    fn part(&self, range: Range<usize>, known: &mut HashMap<NodeId, Option<String>>) -> Part {
        let language = self.language(&range, known);
        let (text, sounds) = self.said(&range, language.as_deref());
        Part {
            role: self.role(&range),
            range,
            text,
            language,
            sounds,
            ..Default::default()
        }
    }

    fn recorded(&self, recordings: Vec<Recording>) -> Vec<(Part, Option<usize>)> {
        let mut known = HashMap::new();
        let mut last = 0;
        let mut parts = Vec::new();
        for recording in recordings {
            let node = recording.target.as_ref().and_then(|id| chapter::target(self.doc, id));
            let range = match &recording.target {
                Some(_) => node.and_then(|node| self.text.element(node)),
                None => Some(0..self.text.len()),
            };
            let own = node.and_then(|node| attributes(self.doc, node, &[MEDIA]).first().copied());
            let clip = recording.clip.or(own.map(|path| Clip {
                path: path.to_string(),
                start: 0.0,
                end: None,
            }));
            let range = range.unwrap_or(last..last);
            last = range.end;
            let part = self.part(range, &mut known);
            if clip.is_none() && part.text.is_empty() {
                continue;
            }
            let part = Part {
                role: if part.role == Role::Text {
                    recording.role
                } else {
                    part.role
                },
                element: recording.target,
                clip,
                ..part
            };
            parts.push((part, recording.group));
        }
        parts
    }

    fn spoken(&self) -> Vec<(Part, Option<usize>)> {
        let mut known = HashMap::new();
        let mut parts = Vec::new();
        for block in self.text.blocks() {
            for sentence in sentences(&self.text.raw[block.clone()]) {
                let range = block.start + sentence.start..block.start + sentence.end;
                let raw = &self.text.raw[range.clone()];
                let trimmed = raw.trim_start();
                let start = range.end - trimmed.len();
                let range = start..start + trimmed.trim_end().len();
                if range.is_empty() {
                    continue;
                }
                let part = self.part(range, &mut known);
                if part.text.chars().any(char::is_alphanumeric) {
                    parts.push((part, None));
                }
            }
        }
        parts
    }

    fn group(&self, range: &Range<usize>) -> Option<usize> {
        let inside = |group: &Range<usize>| group.start <= range.start && group.end >= range.end;
        self.groups.iter().position(inside)
    }
}

pub fn read(
    book: &Book,
    section: usize,
    doc: &BaseDocument,
    text: &ChapterText,
    shown: &dyn Fn(&Segment) -> bool,
) -> Vec<Part> {
    let mut speaker = Speaker {
        book,
        doc,
        text,
        silent: Vec::new(),
        inline: Vec::new(),
        notes: Vec::new(),
        page_numbers: Vec::new(),
        groups: Vec::new(),
        phonemes: Vec::new(),
        lexicon: lexicon(book, doc),
    };
    speaker.collect(shown);
    let recordings = recordings(book, section);
    let parts = match recordings.is_empty() {
        true => speaker.spoken(),
        false => speaker.recorded(recordings),
    };
    let groups: Vec<(Option<usize>, Option<usize>)> = parts
        .iter()
        .map(|(part, group)| (*group, speaker.group(&part.range)))
        .collect();
    let last = |index: usize| match groups[index] {
        (None, None) => None,
        (Some(own), _) => groups.iter().rposition(|(group, _)| *group == Some(own)),
        (_, own) => groups.iter().rposition(|(_, group)| *group == own),
    };
    parts
        .into_iter()
        .enumerate()
        .map(|(index, (part, _))| Part {
            section,
            index,
            group_end: last(index),
            ..part
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_clock_values() {
        let near = |value: &str, seconds: f64| (clock(value).unwrap() - seconds).abs() < 1e-9;
        assert!(near("0:01:27.850", 87.85));
        assert!(near("01:05.5", 65.5));
        assert!(near("5min", 300.0));
        assert!(near("1.5h", 5400.0));
        assert!(near("250ms", 0.25));
        assert!(near(" 12.5s", 12.5));
        assert!(near("npt=7", 7.0));
        assert_eq!(clock("soon"), None);
        assert_eq!(clock("-1"), None);
    }

    #[test]
    fn splits_sentences() {
        let text = "Mr. J. Smith\nmet Dr. Who. “Where?” he asked. No answer. Then 3.5 miles, e.g. Rome. I went. Bye";
        let found: Vec<&str> = sentences(text).into_iter().map(|range| text[range].trim()).collect();
        assert_eq!(
            found,
            [
                "Mr. J. Smith\nmet Dr. Who.",
                "“Where?” he asked.",
                "No answer.",
                "Then 3.5 miles, e.g. Rome.",
                "I went.",
                "Bye",
            ]
        );
    }

    #[test]
    fn turns_sampa_into_ipa() {
        assert_eq!(to_ipa("p@\"teIt@U", "x-sampa"), "pəˈteɪtəʊ");
        assert_eq!(to_ipa("r\\i:d", "x-SAMPA"), "ɹiːd");
        assert_eq!(to_ipa(" pə ", "ipa"), "pə");
    }
}
