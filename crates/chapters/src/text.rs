use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use shelfmark_convert::{Mark, Places};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::{Error, Result};

const COMMON: usize = 30;
const LONG_ENTRY: usize = 12_000;
const SHORT_CHILD: usize = 700;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter {
    pub title: String,
    pub at: usize,
}

#[derive(Default)]
pub struct Text {
    pub chapters: Vec<Chapter>,
    words: Vec<String>,
    triples: HashMap<[String; 3], Vec<usize>>,
}

pub fn words(text: &str) -> Vec<String> {
    let kept = text.nfkd().filter(|c| !is_combining_mark(*c) && !matches!(c, '\'' | '’' | '\u{ad}'));
    let plain: String = kept.flat_map(char::to_lowercase).collect();
    let split = plain.split(|c: char| !c.is_alphanumeric());
    split.filter(|word| !word.is_empty()).map(str::to_string).collect()
}

fn rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut ends: Vec<usize> = Vec::new();
    let mut before = vec![None; pairs.len()];
    for (n, (_, at)) in pairs.iter().enumerate() {
        let place = ends.partition_point(|end| pairs[*end].1 < *at);
        before[n] = place.checked_sub(1).map(|place| ends[place]);
        match ends.get_mut(place) {
            Some(end) => *end = n,
            None => ends.push(n),
        }
    }
    let mut out = Vec::new();
    let mut next = ends.last().copied();
    while let Some(n) = next {
        out.push(pairs[n]);
        next = before[n];
    }
    out.reverse();
    out
}

fn agreeing(mut hits: Vec<(usize, usize)>, slack: isize, least: usize) -> Vec<(usize, usize)> {
    let shift = |(said, at): &(usize, usize)| *at as isize - *said as isize;
    hits.sort_by_key(shift);
    let mut best = 0..0;
    let mut from = 0;
    for to in 0..hits.len() {
        while shift(&hits[to]) - shift(&hits[from]) > slack {
            from += 1;
        }
        if to + 1 - from > best.len() {
            best = from..to + 1;
        }
    }
    if best.len() < least {
        return Vec::new();
    }
    let mut kept = hits[best].to_vec();
    kept.sort_by_key(|(said, at)| (*said, std::cmp::Reverse(*at)));
    rising(&kept)
}

fn chosen(marks: &[Mark], starts: &[usize], end: usize) -> Vec<usize> {
    let mut kept = Vec::new();
    let mut at = 0;
    while at < marks.len() {
        let deeper = |mark: &Mark| mark.depth > marks[at].depth;
        let next = marks[at + 1..].iter().position(|mark| !deeper(mark));
        let next = next.map_or(marks.len(), |ahead| at + 1 + ahead);
        let long = starts.get(next).copied().unwrap_or(end).saturating_sub(starts[at]);
        let level = marks.get(at + 1).map_or(0, |mark| mark.depth);
        let children = marks[at + 1..next].iter().filter(|mark| mark.depth == level).count();
        kept.push(at);
        let open = children > 0 && long > LONG_ENTRY && long / children > SHORT_CHILD;
        at = if open { at + 1 } else { next };
    }
    kept
}

impl Text {
    pub fn open(epub: &Path) -> Result<Text> {
        let unreadable = |err: shelfmark_convert::Error| Error::Book(err.to_string());
        let mut places = Places::open(epub).map_err(unreadable)?;
        let marks = places.contents();
        let mut all = Vec::new();
        let mut starts = vec![0; marks.len()];
        for index in 0..places.sections() {
            let begin = all.len();
            let here = || marks.iter().enumerate().filter(move |(_, mark)| mark.section == index);
            here().for_each(|(n, _)| starts[n] = begin);
            for (ink, block) in places.section(index).map(|section| section.blocks).unwrap_or_default() {
                here().filter(|(_, mark)| mark.at >= ink).for_each(|(n, _)| starts[n] = all.len());
                all.extend(words(&block));
            }
        }
        let mut order: Vec<usize> = (0..marks.len()).collect();
        order.sort_by_key(|n| starts[*n]);
        let marks: Vec<Mark> = order.iter().map(|n| marks[*n].clone()).collect();
        let starts: Vec<usize> = order.iter().map(|n| starts[*n]).collect();
        let kept = chosen(&marks, &starts, all.len()).into_iter();
        let chapters = kept.map(|n| Chapter {
            title: marks[n].title.trim().to_string(),
            at: starts[n],
        });
        Ok(Text::new(all, chapters.collect()))
    }

    pub fn new(words: Vec<String>, chapters: Vec<Chapter>) -> Text {
        let mut triples: HashMap<[String; 3], Vec<usize>> = HashMap::new();
        for (at, three) in words.windows(3).enumerate() {
            triples.entry([0, 1, 2].map(|n| three[n].clone())).or_default().push(at);
        }
        Text {
            chapters,
            words,
            triples,
        }
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    #[cfg(test)]
    pub(crate) fn word(&self, at: usize) -> &str {
        &self.words[at]
    }

    pub fn place(&self, said: &[String]) -> Vec<(usize, usize)> {
        let mut hits = Vec::new();
        for (n, three) in said.windows(3).enumerate() {
            let found = self.triples.get(&[0, 1, 2].map(|n| three[n].clone()));
            let found = found.filter(|found| found.len() <= COMMON);
            hits.extend(found.into_iter().flatten().map(|at| (n, *at)));
        }
        let least = 4.max(said.len() / 10);
        agreeing(hits, 4 + said.len() as isize / 6, least)
    }

    pub fn place_near(&self, said: &[String], near: Range<usize>) -> Vec<(usize, usize)> {
        let near = near.start.min(self.len())..near.end.min(self.len());
        let mut hits = Vec::new();
        for (n, two) in said.windows(2).enumerate() {
            let there = self.words[near.clone()].windows(2).enumerate();
            hits.extend(there.filter(|(_, there)| *there == two).map(|(at, _)| (n, near.start + at)));
        }
        agreeing(hits, 4 + said.len() as isize / 6, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_lose_case_accents_and_punctuation() {
        assert_eq!(words("“Don’t!” — Die Käse-Häppchen…"), ["dont", "die", "kase", "happchen"]);
    }

    #[test]
    fn parts_are_opened_into_their_chapters_but_chapters_not_into_sections() {
        let mark = |depth, title: &str| Mark {
            depth,
            title: title.into(),
            section: 0,
            at: 0,
        };
        let marks = [mark(0, "Part One"), mark(1, "Chapter 1"), mark(2, "A walk"), mark(1, "Chapter 2"), mark(0, "End")];
        let kept = chosen(&marks, &[0, 10, 500, 8000, 16_000], 16_100);
        let titles: Vec<&str> = kept.iter().map(|n| marks[*n].title.as_str()).collect();
        assert_eq!(titles, ["Part One", "Chapter 1", "Chapter 2", "End"]);
    }

    #[test]
    fn a_passage_is_placed_despite_wrong_words() {
        let all = words(&(0..400).map(|n| format!("w{n} x{} ", n % 7)).collect::<String>());
        let text = Text::new(all.clone(), Vec::new());
        let mut said = all[300..340].to_vec();
        said[5] = "wrong".into();
        said.remove(20);
        let pairs = text.place(&said);
        assert_eq!(pairs.first(), Some(&(0, 300)));
        assert!(pairs.contains(&(30, 331)));
        assert!(text.place(&words("none of this is in the book at all my friend")).is_empty());
        assert_eq!(text.place_near(&said[..8], 280..340).first(), Some(&(0, 300)));
    }
}
