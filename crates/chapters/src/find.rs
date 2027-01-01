use std::sync::atomic::{AtomicBool, Ordering};

use crate::audio::Pause;
use crate::speech::Piece;
use crate::text::{Text, words};
use crate::{Error, Result};

const WINDOW: u64 = 30_000;
const STEP: u64 = 10 * 60_000;
const MOST_STEPS: u64 = 40;
const LEAST_STEPS: u64 = 6;
const TRIES: usize = 8;
const TIGHT: u64 = 12_000;
const CHECK: u64 = 12_000;
const MARGIN: u64 = 4_000;
const FAR: usize = 25;
const SAME: u64 = 10_000;
const AHEAD: usize = 6;
const MOST_CHECKED: usize = 4;
const HEADING: usize = 12;
const EARLY: u64 = 60_000;
const ANNOUNCED: u64 = 45_000;
pub(crate) const LEAD: u64 = 250;

pub trait Ear {
    fn hear(&mut self, from_ms: u64, to_ms: u64) -> Result<Vec<Piece>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub title: String,
    pub start_ms: u64,
    pub sure: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    ms: u64,
    at: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opening {
    Earlier,
    Chapter,
    Later,
    Unknown,
}

struct Said {
    word: String,
    ms: u64,
}

pub struct Search<'a> {
    pub text: &'a Text,
    pub pauses: &'a [Pause],
    pub tracks: &'a [u64],
    pub length_ms: u64,
    pub ear: &'a mut dyn Ear,
    pub cancel: &'a AtomicBool,
    pub progress: &'a dyn Fn(u64, u64),
    anchors: Vec<Anchor>,
    heard: Vec<(u64, u64)>,
    pace: f64,
}

fn spoken(pieces: &[Piece]) -> Vec<Said> {
    let mut out = Vec::new();
    for piece in pieces {
        let said = words(&piece.text);
        let all: usize = said.iter().map(|word| word.len() + 1).sum();
        let mut before = 0;
        for word in said {
            let long = word.len() + 1;
            let share = (piece.end_ms - piece.start_ms) * before as u64 / all as u64;
            out.push(Said {
                word,
                ms: piece.start_ms + share,
            });
            before += long;
        }
    }
    out
}

fn chain(anchors: &[Anchor]) -> Vec<Anchor> {
    let mut best: Vec<(usize, Option<usize>)> = Vec::with_capacity(anchors.len());
    for (n, anchor) in anchors.iter().enumerate() {
        let before = (0..n).filter(|m| anchors[*m].at < anchor.at).max_by_key(|m| best[*m].0);
        best.push((before.map_or(1, |m| best[m].0 + 1), before));
    }
    let mut next = (0..best.len()).max_by_key(|n| best[*n].0);
    let mut out = Vec::new();
    while let Some(n) = next {
        out.push(anchors[n]);
        next = best[n].1;
    }
    out.reverse();
    out
}

impl<'a> Search<'a> {
    pub fn new(
        text: &'a Text,
        (pauses, tracks): (&'a [Pause], &'a [u64]),
        length_ms: u64,
        ear: &'a mut dyn Ear,
        cancel: &'a AtomicBool,
        progress: &'a dyn Fn(u64, u64),
    ) -> Self {
        Search {
            text,
            pauses,
            tracks,
            length_ms,
            ear,
            cancel,
            progress,
            anchors: Vec::new(),
            heard: Vec::new(),
            pace: 0.0,
        }
    }

    fn listen(&mut self, from: u64, to: u64) -> Result<Vec<Said>> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(spoken(&self.ear.hear(from, to.min(self.length_ms))?))
    }

    fn place(&mut self, from: u64) -> Result<Vec<Anchor>> {
        let from = from.min(self.length_ms.saturating_sub(WINDOW));
        self.heard.push((from, from + WINDOW));
        let said = self.listen(from, from + WINDOW)?;
        let plain: Vec<String> = said.iter().map(|said| said.word.clone()).collect();
        let pairs = self.text.place(&plain);
        Ok(pairs.into_iter().map(|(n, at)| Anchor { ms: said[n].ms, at }).collect())
    }

    fn keep(&mut self, found: Vec<Anchor>) {
        for anchor in found {
            let place = self.anchors.partition_point(|old| old.ms < anchor.ms);
            let fits = place.checked_sub(1).is_none_or(|n| self.anchors[n].at < anchor.at)
                && self.anchors.get(place).is_none_or(|next| next.at > anchor.at);
            if fits {
                self.anchors.insert(place, anchor);
            }
        }
    }

    fn survey(&mut self) -> Result<bool> {
        let steps = (self.length_ms / STEP).clamp(LEAST_STEPS, MOST_STEPS);
        let mut firsts = Vec::new();
        let mut all = Vec::new();
        for step in 0..steps {
            (self.progress)(step, steps + self.text.chapters.len() as u64);
            let found = self.place(self.length_ms * (2 * step + 1) / (2 * steps))?;
            firsts.extend(found.first().copied());
            all.push(found);
        }
        let firsts = chain(&firsts);
        for found in all {
            if found.first().is_some_and(|first| firsts.contains(first)) {
                self.keep(found);
            }
        }
        let (Some(first), Some(last)) = (self.anchors.first(), self.anchors.last()) else {
            return Ok(false);
        };
        self.pace = (last.ms - first.ms) as f64 / (last.at - first.at).max(1) as f64;
        Ok(firsts.len() * 2 >= steps as usize && self.pace > 0.0)
    }

    fn around(&self, at: usize) -> (Option<Anchor>, Option<Anchor>) {
        let split = self.anchors.partition_point(|anchor| anchor.at < at);
        (split.checked_sub(1).map(|n| self.anchors[n]), self.anchors.get(split).copied())
    }

    fn guess(&self, at: usize) -> Option<u64> {
        let words = |from: usize, to: usize| (to - from) as f64;
        let (guess, away) = match self.around(at) {
            (Some(a), Some(b)) => (a.ms as f64 + words(a.at, at) * (b.ms - a.ms) as f64 / words(a.at, b.at), 0),
            (Some(a), None) => (a.ms as f64 + words(a.at, at) * self.pace, self.length_ms.saturating_sub(a.ms)),
            (None, Some(b)) => (b.ms as f64 - words(at, b.at) * self.pace, b.ms),
            (None, None) => return None,
        };
        let slack = WINDOW as f64 * 2.0 + away as f64 / 3.0;
        let end = self.length_ms as f64;
        (guess > -slack && guess < end + slack).then(|| guess.clamp(0.0, end) as u64)
    }

    fn unheard(&self, from: u64, to: u64, guess: u64) -> Option<u64> {
        let free = |start: u64| self.heard.iter().all(|(a, b)| start + 5_000 >= *b || start + WINDOW <= a + 5_000);
        let wish = guess.saturating_sub(WINDOW / 2);
        let low = from.saturating_sub(WINDOW);
        let steps = (0..).map(|n| n * 5_000).take_while(|away| *away <= to - low + WINDOW);
        let tried = steps.flat_map(|away| [Some(wish + away), wish.checked_sub(away)]).flatten();
        let mut inside = tried.filter(|start| start + WINDOW > from && *start < to);
        inside.find(|start| free(*start))
    }

    fn close_in(&mut self, at: usize) -> Result<Option<(Option<Anchor>, Option<Anchor>)>> {
        for _ in 0..TRIES {
            let Some(guess) = self.guess(at) else {
                return Ok(None);
            };
            let (before, after) = self.around(at);
            let (from, to) = (before.map_or(0, |a| a.ms), after.map_or(self.length_ms, |b| b.ms));
            if before.is_some() && after.is_some() && to - from <= TIGHT {
                break;
            }
            let Some(start) = self.unheard(from, to, guess) else {
                break;
            };
            let found = self.place(start)?;
            self.keep(found);
        }
        Ok(Some(self.around(at)))
    }

    fn opening(&mut self, pause: Pause, at: usize) -> Result<Opening> {
        let from = pause.end_ms.saturating_sub(200);
        let said = self.listen(from, from + CHECK)?;
        let said: Vec<String> = said.into_iter().map(|said| said.word).collect();
        let pairs = self.text.place_near(&said, at.saturating_sub(120)..at + 200);
        Ok(match pairs.first() {
            None => Opening::Unknown,
            Some((n, there)) if *there >= at && *there <= at + AHEAD && *n <= AHEAD => Opening::Chapter,
            Some((n, there)) if there + 2 >= at + n || *there >= at => Opening::Later,
            Some(_) => Opening::Earlier,
        })
    }

    fn start(&mut self, at: usize) -> Result<Option<(u64, bool)>> {
        let Some((before, Some(after))) = self.close_in(at)? else {
            return Ok(None);
        };
        let from = before.map_or(after.ms.saturating_sub(WINDOW), |a| a.ms);
        let words = (after.at - before.map_or(at, |a| a.at)) as f64;
        let skipped = words * self.pace > (after.ms - from) as f64 * 3.0 + 60_000.0;
        if skipped && after.at - at > FAR {
            return Ok(None);
        }
        let near = |pause: &&Pause| pause.end_ms + MARGIN > from && pause.start_ms < after.ms + MARGIN;
        let near: Vec<Pause> = self.pauses.iter().filter(near).copied().collect();
        let mut openings = vec![None; near.len()];
        let (mut low, mut high) = (0, near.len());
        while low < high {
            let middle = (low + high) / 2;
            let opening = self.opening(near[middle], at)?;
            openings[middle] = Some(opening);
            let later = match opening {
                Opening::Unknown => near[middle].start_ms >= from,
                opening => opening != Opening::Earlier,
            };
            match later {
                true => high = middle,
                false => low = middle + 1,
            }
        }
        let close = before.is_none_or(|a| at - a.at <= FAR) && after.at - at <= FAR;
        let latest = near.get(low).map_or(after.ms, |pause| after.ms.max(pause.start_ms));
        let rest: Vec<usize> = (low..near.len()).filter(|n| near[*n].start_ms <= latest).collect();
        let Some(longest) = rest.iter().map(|n| near[*n].length()).max() else {
            return Ok(Some((after.ms, false)));
        };
        let long: Vec<usize> = rest.into_iter().filter(|n| near[*n].length() * 10 >= longest * 6).collect();
        let Some(first) = long.first().copied() else {
            return Ok(None);
        };
        if let Some(edge) = self.edge(near[first], from, latest) {
            return Ok(Some((edge, close)));
        }
        for n in long.iter().copied().take(MOST_CHECKED) {
            let opening = match openings[n] {
                Some(opening) => opening,
                None => self.opening(near[n], at)?,
            };
            if opening == Opening::Chapter {
                return Ok(Some((near[n].end_ms, true)));
            }
        }
        Ok(Some((near[first].end_ms, close && near[first].length() >= 600)))
    }

    fn edge(&self, pause: Pause, from: u64, latest: u64) -> Option<u64> {
        let earliest = from.max(pause.end_ms.saturating_sub(ANNOUNCED));
        let latest = latest.min(pause.end_ms + ANNOUNCED);
        let mut within = self.tracks.iter().filter(|track| (earliest..=latest).contains(*track));
        let track = within.next_back()?;
        let quiet = self.pauses.iter().find(|pause| pause.start_ms <= track + 500 && pause.end_ms >= *track)?;
        Some(quiet.end_ms)
    }

    pub fn run(mut self) -> Result<Option<Vec<Found>>> {
        if !self.survey()? {
            return Ok(None);
        }
        let mut found: Vec<Found> = Vec::new();
        let mut last = 0;
        let total = self.text.chapters.len() as u64;
        let heard = self.heard.len() as u64;
        for (n, chapter) in self.text.chapters.iter().enumerate() {
            (self.progress)(heard + n as u64, heard + total);
            let Some((start_ms, sure)) = self.start(chapter.at)? else {
                continue;
            };
            let start_ms = start_ms.saturating_sub(LEAD);
            let mut title = chapter.title.clone();
            if let Some(before) = found.pop_if(|before| start_ms < before.start_ms + SAME)
                && chapter.at - last <= HEADING
                && !title.contains(&before.title)
            {
                title = format!("{}: {title}", before.title);
            }
            last = chapter.at;
            found.push(Found {
                title,
                start_ms,
                sure,
            });
        }
        if let Some(first) = found.first_mut()
            && first.start_ms < EARLY
        {
            first.start_ms = 0;
        }
        Ok(Some(found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Chapter;

    struct Narrator {
        said: Vec<(u64, String)>,
        calls: usize,
    }

    impl Ear for Narrator {
        fn hear(&mut self, from: u64, to: u64) -> Result<Vec<Piece>> {
            self.calls += 1;
            let here: Vec<&(u64, String)> = self.said.iter().filter(|(ms, _)| (from..to).contains(ms)).collect();
            Ok(here
                .chunks(8)
                .map(|some| Piece {
                    start_ms: some[0].0,
                    end_ms: some[some.len() - 1].0 + 400,
                    text: some.iter().map(|(_, word)| format!("{word} ")).collect(),
                })
                .collect())
        }
    }

    fn book(chapters: usize, words: usize) -> Text {
        let mut seed = 7u64;
        let mut all = Vec::new();
        for _ in 0..chapters * words {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            all.push(format!("w{}", (seed >> 33) % 900));
        }
        let chapters = (0..chapters).map(|n| Chapter {
            title: format!("Chapter {}", n + 1),
            at: n * words,
        });
        Text::new(all, chapters.collect())
    }

    fn narrate(words: &[String], starts: &[usize], speed: impl Fn(usize) -> u64) -> (Narrator, Vec<Pause>, Vec<u64>) {
        let (mut ms, mut said, mut pauses, mut truth) = (0, Vec::new(), Vec::new(), Vec::new());
        for (n, word) in words.iter().enumerate() {
            let chapter = starts.contains(&n);
            let quiet = match n {
                _ if chapter => 2600,
                n if n % 97 == 0 => 1100,
                n if n % 13 == 0 => 450,
                _ => 0,
            };
            if quiet > 0 {
                pauses.push(Pause {
                    start_ms: ms,
                    end_ms: ms + quiet,
                });
            }
            ms += quiet;
            if chapter {
                truth.push(ms - LEAD);
            }
            if n % 9 != 4 {
                said.push((ms, word.clone()));
            }
            ms += speed(n);
        }
        (Narrator { said, calls: 0 }, pauses, truth)
    }

    fn all_words(text: &Text) -> Vec<String> {
        (0..text.len()).map(|n| text.word(n).to_string()).collect()
    }

    fn run(text: &Text, pauses: &[Pause], ear: &mut Narrator) -> Option<Vec<Found>> {
        let length = ear.said.last().map_or(0, |(ms, _)| ms + 1000);
        let cancel = AtomicBool::new(false);
        Search::new(text, (pauses, &[]), length, ear, &cancel, &|_, _| {}).run().unwrap()
    }

    #[test]
    fn chapters_start_after_the_pause_before_their_first_words() {
        let text = book(9, 1700);
        let starts: Vec<usize> = text.chapters.iter().map(|chapter| chapter.at).collect();
        let (mut ear, pauses, truth) = narrate(&all_words(&text), &starts, |n| 260 + (n as u64 / 2000) * 35);
        let found = run(&text, &pauses, &mut ear).unwrap();
        let titles: Vec<&str> = found.iter().map(|found| found.title.as_str()).collect();
        assert_eq!(titles, text.chapters.iter().map(|chapter| chapter.title.as_str()).collect::<Vec<_>>());
        let found: Vec<u64> = found.iter().map(|found| found.start_ms).collect();
        assert_eq!(found[1..], truth[1..]);
        assert_eq!(found[0], 0);
        assert!(ear.calls < 110, "{}", ear.calls);
    }

    #[test]
    fn chapters_that_are_not_read_out_are_left_out() {
        let text = book(6, 1500);
        let mut words = all_words(&text);
        words.drain(3000..4500);
        let (mut ear, pauses, truth) = narrate(&words, &[0, 1500, 3000, 4500, 6000], |_| 330);
        let found = run(&text, &pauses, &mut ear).unwrap();
        let titles: Vec<&str> = found.iter().map(|found| found.title.as_str()).collect();
        assert_eq!(titles, ["Chapter 1", "Chapter 2", "Chapter 4", "Chapter 5", "Chapter 6"]);
        assert_eq!(found[2].start_ms, truth[2]);
    }

    #[test]
    fn another_book_is_noticed() {
        let text = book(6, 1500);
        let other: Vec<String> = all_words(&text).iter().rev().cloned().collect();
        let (mut ear, pauses, _) = narrate(&other, &[0, 1500], |_| 330);
        assert_eq!(run(&text, &pauses, &mut ear), None);
    }
}
