use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::look::Word;
use crate::style::Script;
use crate::text::{Piece, Rect};

const FIRST_SHEETS: usize = 40;
const LEAST: usize = 3;
const LONGEST: usize = 250;

static CHAPTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^((?:chapter|kapitel|chapitre|cap[ií]tulo|capitolo|hoofdstuk|part|teil|partie|parte)\s?(?:\d{1,3}|[ivxlc]{1,7}|one|two|three|four|five|six|seven|eight|nine|ten))\b[\s.:–—-]*(.*)$",
    )
    .expect("the pattern is valid")
});
static TIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([,;:&])(\p{L})").expect("the pattern is valid"));
static CONTENTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(table of |table des )?(contents|inhalt(sverzeichnis)?|mati[èe]res|sommaire|sommario|indice|[ií]ndice|inhoud)$")
        .expect("the pattern is valid")
});

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    pub(crate) label: Option<String>,
    pub(crate) title: String,
    pub(crate) page: Option<u32>,
    pub(crate) level: u8,
    left: f32,
    center: f32,
}

#[derive(Debug, Default)]
pub(crate) struct Contents {
    pub(crate) sheets: std::ops::Range<usize>,
    pub(crate) entries: Vec<Entry>,
}

impl Entry {
    pub(crate) fn new(text: &str, level: u8) -> Self {
        let (label, title) = chapter(text).unzip();
        Entry {
            label,
            title: title.unwrap_or_else(|| text.to_string()),
            level,
            ..Entry::default()
        }
    }
}

pub(crate) fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn chapter(text: &str) -> Option<(String, String)> {
    let found = CHAPTER.captures(text)?;
    let label: String = found[1].to_string();
    let digit = label.find(|c: char| c.is_ascii_digit());
    let label = match digit {
        Some(at) if !label[..at].ends_with(' ') => format!("{} {}", &label[..at], &label[at..]),
        _ => label,
    };
    Some((label, found[2].trim().to_string()))
}

fn whole_rows(pieces: &[Piece]) -> Vec<(Rect, String)> {
    let mut rows: Vec<(Rect, String)> = pieces
        .iter()
        .flat_map(|piece| &piece.rows)
        .map(|row| {
            let level = |word: &&Word| word.face.unwrap_or_default().script == Script::Line;
            let words = row.words.iter().filter(level).map(|w| w.text.as_str());
            (row.rect, words.collect::<Vec<_>>().join(" "))
        })
        .collect();
    rows.sort_by(|a, b| a.0.center().1.total_cmp(&b.0.center().1));
    let mut whole: Vec<(Rect, String)> = Vec::new();
    for (rect, text) in rows {
        match whole.last_mut() {
            Some((last, line)) if last.y1 > rect.center().1 && !last.shares_column(&rect) => {
                *line = match last.x0 < rect.x0 {
                    true => format!("{line} {text}"),
                    false => format!("{text} {line}"),
                };
                *last = last.union(&rect);
            }
            _ => whole.push((rect, text)),
        }
    }
    whole
}

fn entries(pieces: &[Piece], after: u32, last: u32) -> (Vec<Entry>, bool) {
    let mut entries: Vec<Entry> = Vec::new();
    let mut open = Entry::default();
    let mut named = false;
    let mut latest = after;
    for (rect, text) in whole_rows(pieces) {
        if CONTENTS.is_match(text.trim()) {
            named = true;
            continue;
        }
        let trimmed = text.trim_end_matches(|c: char| !c.is_alphanumeric());
        let at = trimmed
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(0, |at| {
                at + trimmed[at..].chars().next().map_or(0, char::len_utf8)
            });
        let page = trimmed[at..]
            .parse()
            .ok()
            .filter(|&page| page >= latest && page <= last)
            .filter(|_| at == 0 || trimmed[..at].ends_with([' ', '.', '…', '·']));
        let name = match page {
            Some(_) => trimmed[..at].trim_end_matches([' ', '.', '…', '·', '_']),
            None => text.trim(),
        };
        let label = chapter(name);
        if label.is_some() && !(open.title.is_empty() && open.label.is_none()) {
            entries.push(std::mem::take(&mut open));
        }
        if open.title.is_empty() && open.label.is_none() {
            (open.left, open.center) = (rect.x0, rect.center().0);
        }
        let name = match label {
            Some((label, rest)) => {
                open.label = Some(label);
                rest
            }
            None => name.to_string(),
        };
        if !name.is_empty() {
            if !open.title.is_empty() {
                open.title.push(' ');
            }
            open.title.push_str(&name);
        }
        if let Some(page) = page
            && !(open.title.is_empty() && open.label.is_none())
        {
            latest = page;
            open.page = Some(page);
            entries.push(std::mem::take(&mut open));
        }
    }
    if open.label.is_some() || (!open.title.is_empty() && open.title.len() < 60) {
        entries.push(open);
    }
    (entries, named)
}

fn levels(entries: &mut [Entry]) {
    let spread = |value: fn(&Entry) -> f32| {
        let values = entries.iter().map(value);
        values.clone().fold(0.0, f32::max) - values.fold(f32::MAX, f32::min)
    };
    let centered = spread(|e| e.center) < spread(|e| e.left) / 2.0;
    let left = entries.iter().map(|e| e.left).fold(f32::MAX, f32::min);
    for entry in entries {
        let inner = !centered && entry.label.is_none() && entry.left > left + 40.0;
        entry.level = if inner { 2 } else { 1 };
    }
}

pub(crate) fn find(
    sheets: &[Vec<Piece>],
    last: u32,
    names: &HashMap<String, String>,
) -> Option<Contents> {
    let paged = |entries: &[Entry]| entries.iter().filter(|e| e.page.is_some()).count();
    let (first, (mut found, _)) = sheets
        .iter()
        .take(FIRST_SHEETS.min(sheets.len() / 4 + 4))
        .enumerate()
        .map(|(index, pieces)| (index, entries(pieces, 1, last)))
        .find(|(_, (entries, named))| {
            let least = if *named { 2 } else { LEAST };
            paged(entries) >= least
                && paged(entries) * 2 > entries.len()
                && entries.iter().all(|entry| entry.title.len() < LONGEST)
        })?;
    let mut end = first + 1;
    while let Some(pieces) = sheets.get(end) {
        let latest = found.iter().rev().find_map(|e| e.page).unwrap_or(1);
        let (more, _) = entries(pieces, latest, last);
        if paged(&more) < 2 || paged(&more) * 2 <= more.len() {
            break;
        }
        found.extend(more);
        end += 1;
    }
    for entry in &mut found {
        if let Some(name) = names.get(&key(&entry.title)) {
            entry.title.clone_from(name);
        }
        entry.title = TIGHT.replace_all(&entry.title, "$1 $2").into_owned();
    }
    levels(&mut found);
    Some(Contents {
        sheets: first..end,
        entries: found,
    })
}
