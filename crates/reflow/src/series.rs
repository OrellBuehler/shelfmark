use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::contents::chapter;
use crate::style::Token;

const LEAST: usize = 5;

static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(\p{Lu}\p{L}{1,14}?)\s?((?:N[oOa0]s?|Nr|n)[.,°º]?|#)?\s?([oOlI]?\d[\doOlI]{0,3})(?:\s?[-–—]\s?([oOlI]?\d[\doOlI]{0,3}))?\s?([:.)])?(?:\s|$)",
    )
    .expect("the pattern is valid")
});

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Label {
    word: String,
    short: String,
    pub(crate) from: u32,
    pub(crate) to: Option<u32>,
    end: Option<char>,
    pub(crate) bold: bool,
    pub(crate) tokens: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Series(HashMap<String, Kind>);

#[derive(Debug)]
struct Kind {
    end: char,
    bold: bool,
    one: String,
    several: String,
}

fn number(text: &str) -> Option<u32> {
    text.replace(['o', 'O'], "0")
        .replace(['l', 'I'], "1")
        .parse()
        .ok()
}

fn stem(word: &str) -> String {
    let word = word.to_lowercase();
    word.strip_suffix('s').unwrap_or(&word).to_string()
}

fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != y)).min(row[j].min(row[j + 1]) + 1);
            corner = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

fn close(a: &str, b: &str) -> bool {
    let alike = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    edits(a, b) <= if alike > 1 { 2 } else { b.len() / 4 }
}

pub(crate) fn is_short(text: &str) -> bool {
    matches!(text, "No." | "Nos." | "Nr." | "n°")
}

impl Label {
    pub(crate) fn read(tokens: &[Token]) -> Option<Self> {
        if !tokens.first()?.text.starts_with(char::is_uppercase) {
            return None;
        }
        let bold = tokens[0].style.bold;
        let texts: Vec<&str> = tokens.iter().take(6).map(|t| t.text.as_str()).collect();
        let text = texts.join(" ");
        let found = LABEL.captures(&text)?;
        let part = |index: usize| found.get(index).map_or("", |m| m.as_str());
        let length = found.get(0)?.as_str().trim_end().len();
        let mut end = 0;
        let tokens = texts.iter().position(|t| {
            end += t.len() + 1;
            end > length
        })? + 1;
        let from = number(part(3))?;
        Some(Label {
            word: part(1).to_string(),
            short: part(2).to_string(),
            from,
            to: number(part(4)).filter(|&to| to > from),
            end: part(5).chars().next(),
            bold,
            tokens,
        })
    }

    pub(crate) fn text(&self) -> String {
        let short = match self.short.get(..1) {
            Some("N") if !self.short.starts_with("Nr") => match self.short.contains('s') {
                true => " Nos.",
                false => " No.",
            },
            Some(_) => &format!(" {}", self.short),
            None => "",
        };
        let to = self.to.map(|to| format!("–{to}")).unwrap_or_default();
        let end = self.end.map(String::from).unwrap_or_default();
        format!("{}{short} {}{to}{end}", self.word, self.from)
    }

    pub(crate) fn id(&self) -> String {
        let word: String = stem(&self.word)
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        format!("{word}-{}", self.from)
    }
}

impl Series {
    pub(crate) fn find<'a>(texts: impl Iterator<Item = &'a [Token]>) -> Self {
        let mut labels: Vec<(String, char, Label)> = Vec::new();
        for tokens in texts {
            for at in (0..tokens.len()).filter(|&at| starts(tokens, at)) {
                if let Some(label) = Label::read(&tokens[at..])
                    && let Some(end) = label.end
                    && chapter(&format!("{} 1", label.word)).is_none()
                {
                    labels.push((stem(&label.word), end, label));
                }
            }
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for (word, ..) in &labels {
            *counts.entry(word).or_default() += 1;
        }
        let mut names: Vec<(usize, &str)> = counts.into_iter().map(|(w, n)| (n, w)).collect();
        names.sort_by(|a, b| b.cmp(a));
        let mut homes: HashMap<&str, &str> = HashMap::new();
        for (index, &(_, word)) in names.iter().enumerate() {
            let near = names[..index].iter().map(|name| name.1);
            let home = near
                .filter(|known| homes[known] == *known)
                .find(|known| close(word, known));
            homes.insert(word, home.unwrap_or(word));
        }
        let kind = |home: &str| {
            let own = labels
                .iter()
                .filter(|(word, ..)| homes[word.as_str()] == home);
            let own: Vec<&(String, char, Label)> = own.collect();
            let count = |end: char| own.iter().filter(|label| label.1 == end).count();
            let end = [':', '.', ')'].into_iter().max_by_key(|&end| count(end))?;
            let same: Vec<&Label> = own.iter().filter(|l| l.1 == end).map(|l| &l.2).collect();
            let different = same.iter().map(|l| l.from).collect::<HashSet<_>>().len();
            let rising = same.windows(2).filter(|pair| pair[0].from < pair[1].from);
            let name = |several: bool| {
                let named = |l: &&&Label| l.to.is_some() == several && stem(&l.word) == home;
                same.iter().find(named).map(|l| l.word.clone())
            };
            let one = name(false).or_else(|| name(true))?;
            let sure = different >= LEAST && rising.count() * 3 >= same.len() * 2;
            sure.then(|| Kind {
                end,
                bold: same.iter().filter(|label| label.bold).count() * 2 > same.len(),
                several: name(true).unwrap_or_else(|| one.clone()),
                one,
            })
        };
        let found = homes.iter().filter(|(word, home)| word == home);
        Series(
            found
                .filter_map(|(_, home)| Some((home.to_string(), kind(home)?)))
                .collect(),
        )
    }

    pub(crate) fn label(&self, tokens: &[Token], at: usize) -> Option<Label> {
        if self.0.is_empty() || !starts(tokens, at) {
            return None;
        }
        let label = Label::read(&tokens[at..])?;
        let word = stem(&label.word);
        let near = |known: &&String| !label.short.is_empty() && close(&word, known);
        let (known, kind) = match self.0.get_key_value(&word) {
            Some(found) => found,
            None => self.0.get_key_value(self.0.keys().find(near)?)?,
        };
        let sure = match label.end {
            Some(end) => end == kind.end,
            None => !label.short.is_empty() && (at == 0 || label.bold),
        };
        let word = match (*known == word, label.to) {
            (true, _) => label.word.clone(),
            (false, Some(_)) => kind.several.clone(),
            (false, None) => kind.one.clone(),
        };
        sure.then_some(Label {
            word,
            end: Some(kind.end),
            bold: kind.bold,
            ..label
        })
    }
}

fn starts(tokens: &[Token], at: usize) -> bool {
    at.checked_sub(1).is_none_or(|before| {
        let before = &tokens[before];
        let stops = before
            .text
            .ends_with(['.', '!', '?', '”', '"', '’', ')', ':', '•']);
        stops || (tokens[at].style.bold && !before.style.bold)
    })
}

pub(crate) fn mend(labels: &mut [&mut Label]) {
    for index in 1..labels.len().saturating_sub(1) {
        let before = labels[index - 1].to.unwrap_or(labels[index - 1].from);
        let after = labels[index + 1].from;
        let label = &mut labels[index];
        let next = before + 1;
        let astray = label.from <= before || label.from > after.max(next);
        let misread = astray && edits(&label.from.to_string(), &next.to_string()) == 1;
        if label.from != next && (after == before + 2 || misread) {
            label.from = next;
            label.to = None;
        }
    }
}
