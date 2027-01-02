use std::sync::atomic::{AtomicBool, Ordering};

use crate::audio::Pause;
use crate::find::{Ear, Found, LEAD};
use crate::speech::Piece;
use crate::text::words;
use crate::{Error, Result};

const NUMBERED: &[(&str, &str)] = &[
    ("chapter", "Chapter"),
    ("kapitel", "Kapitel"),
    ("chapitre", "Chapitre"),
    ("capitulo", "Capítulo"),
    ("capitolo", "Capitolo"),
    ("hoofdstuk", "Hoofdstuk"),
    ("rozdzial", "Rozdział"),
    ("section", "Section"),
    ("part", "Part"),
    ("teil", "Teil"),
    ("partie", "Partie"),
    ("parte", "Parte"),
    ("deel", "Deel"),
];
const PARTS: &[&str] = &["Part", "Teil", "Partie", "Parte", "Deel"];
const NAMED: &[&str] = &[
    "prologue", "prolog", "prologo", "epilogue", "epilog", "epilogo", "foreword", "preface",
    "introduction", "afterword", "acknowledgements", "acknowledgments", "interlude", "vorwort",
    "einleitung", "nachwort", "danksagung", "avantpropos", "proloog", "epiloog", "introduccion",
    "introduzione",
];
const ENDS: &[&str] = &["end", "ende", "fin", "fine", "einde", "koniec"];
const COUNTED: &[&str] = &[
    "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty",
    "first second third fourth fifth sixth seventh eighth ninth tenth eleventh twelfth",
    "eins zwei drei vier funf sechs sieben acht neun zehn elf zwolf dreizehn vierzehn funfzehn sechzehn siebzehn achtzehn neunzehn zwanzig",
    "erstes zweites drittes viertes funftes sechstes siebtes achtes neuntes zehntes elftes zwolftes dreizehntes vierzehntes funfzehntes sechzehntes siebzehntes achtzehntes neunzehntes zwanzigstes",
    "erster zweiter dritter vierter funfter sechster siebter achter neunter zehnter elfter zwolfter",
    "un deux trois quatre cinq six sept huit neuf dix onze douze treize quatorze quinze seize",
    "premier deuxieme troisieme quatrieme cinquieme sixieme septieme huitieme neuvieme dixieme",
    "uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce quince dieciseis diecisiete dieciocho diecinueve veinte",
    "primero segundo tercero cuarto quinto sexto septimo octavo noveno decimo",
    "uno due tre quattro cinque sei sette otto nove dieci undici dodici tredici quattordici quindici sedici diciassette diciotto diciannove venti",
    "primo secondo terzo quarto quinto sesto settimo ottavo nono decimo",
    "een twee drie vier vijf zes zeven acht negen tien elf twaalf dertien veertien vijftien zestien zeventien achttien negentien twintig",
];
const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const CLIP: u64 = 8_000;
const LONG_CLIP: u64 = 28_000;
const SHORTEST: u64 = 900;
const AN_HOUR: u64 = 15;
const FEWEST: usize = 30;
const MORE: usize = 12;
const EARLY: u64 = 60_000;
const APART: u64 = 10_000;

#[derive(Clone, Debug, PartialEq)]
struct Heading {
    ms: u64,
    title: String,
    number: Option<u32>,
}

fn roman(word: &str) -> Option<u32> {
    let digit = |c| Some(match c {
        'i' => 1,
        'v' => 5,
        'x' => 10,
        'l' => 50,
        'c' => 100,
        _ => return None,
    });
    let digits: Vec<u32> = word.chars().map(digit).collect::<Option<_>>()?;
    let sum = digits.iter().enumerate().fold(0i64, |sum, (n, digit)| {
        let less = digits.get(n + 1).is_some_and(|next| next > digit);
        sum + if less { -i64::from(*digit) } else { i64::from(*digit) }
    });
    u32::try_from(sum).ok().filter(|n| *n > 0)
}

fn number(said: &[String]) -> Option<u32> {
    let first = said.first()?;
    let digits: String = first.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() && first.len() <= digits.len() + 3 {
        return digits.parse().ok().filter(|n| (1..1000).contains(n));
    }
    let counted = |word: &String| {
        let place = |list: &&str| list.split(' ').position(|w| w == word);
        COUNTED.iter().find_map(place).map(|n| n as u32 + 1)
    };
    if let Some(ten) = TENS.iter().position(|ten| ten == first) {
        let one = said.get(1).and_then(counted).filter(|n| *n < 10);
        return Some((ten as u32 + 2) * 10 + one.unwrap_or(0));
    }
    counted(first).or_else(|| roman(first))
}

fn read(pieces: &[Piece], reach: usize) -> Option<(String, Option<u32>)> {
    let text: String = pieces.iter().map(|piece| format!("{} ", piece.text)).collect();
    let said = words(&text);
    let sentence = text.trim().split(['.', '!', '?', ':', ',']).next().unwrap_or_default();
    let alone = words(sentence);
    if alone.len() <= 3 && alone.first().is_some_and(|word| NAMED.contains(&word.as_str())) {
        let name = sentence.trim();
        let mut letters = name.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        return Some((first.chain(letters).collect(), None));
    }
    for (n, word) in said.iter().enumerate().take(reach) {
        let Some((_, name)) = NUMBERED.iter().find(|(plain, _)| plain == word) else {
            continue;
        };
        if said[..n].iter().any(|word| ENDS.contains(&word.as_str())) {
            continue;
        }
        let before = n.checked_sub(1).and_then(|n| number(&said[n..n + 1]));
        if let Some(number) = number(&said[n + 1..]).or(before) {
            return Some((format!("{name} {number}"), Some(number).filter(|_| !PARTS.contains(name))));
        }
    }
    None
}

fn in_order(all: &[Heading]) -> Vec<Heading> {
    let mut best: Vec<(f32, Option<usize>)> = Vec::new();
    for (n, heading) in all.iter().enumerate() {
        let worth = |m: usize| match (all[m].number, heading.number) {
            (Some(a), Some(b)) if b == a + 1 => Some(1.0),
            (Some(a), Some(b)) if b > a => Some(1.0 - 0.05 * (b - a).min(10) as f32),
            (Some(_), Some(1)) => Some(0.4),
            _ => None,
        };
        let options = (0..n).filter_map(|m| worth(m).map(|worth| (best[m].0 + worth, Some(m))));
        let first = (1.0, None);
        best.push(options.fold(first, |a, b| if b.0 > a.0 { b } else { a }));
    }
    let numbered = (0..all.len()).filter(|n| all[*n].number.is_some());
    let mut next = numbered.max_by(|a, b| best[*a].0.total_cmp(&best[*b].0));
    let mut kept: Vec<usize> = (0..all.len()).filter(|n| all[*n].number.is_none()).collect();
    while let Some(n) = next {
        kept.push(n);
        next = best[n].1;
    }
    kept.sort_unstable();
    kept.into_iter().map(|n| all[n].clone()).collect()
}

fn complete(all: Vec<Heading>, tracks: &[u64]) -> Vec<Heading> {
    let word = |heading: &Heading| heading.number.and(heading.title.split(' ').next()).map(str::to_string);
    let words: Vec<String> = all.iter().filter_map(word).collect();
    let usual = words.iter().max_by_key(|word| words.iter().filter(|other| other == word).count());
    let Some(usual) = usual else {
        return all;
    };
    let mut out = Vec::new();
    let (mut from, mut last) = (0, 0);
    for mut heading in all {
        if let Some(number) = heading.number {
            let between = tracks.iter().copied().filter(|ms| *ms >= from && ms + APART < heading.ms);
            let between: Vec<u64> = between.collect();
            if number > last && between.len() == (number - last - 1) as usize {
                out.extend(between.into_iter().zip(last + 1..).map(|(ms, number)| Heading {
                    ms,
                    title: format!("{usual} {number}"),
                    number: Some(number),
                }));
            }
            heading.title = format!("{usual} {number}");
            (from, last) = (heading.ms + APART, number);
        }
        out.push(heading);
    }
    out.sort_by_key(|heading| heading.ms);
    out
}

pub struct Headings<'a> {
    pub pauses: &'a [Pause],
    pub tracks: &'a [u64],
    pub length_ms: u64,
    pub ear: &'a mut dyn Ear,
    pub cancel: &'a AtomicBool,
    pub progress: &'a dyn Fn(u64, u64),
}

impl Headings<'_> {
    fn hear(&mut self, from: u64, whole: bool) -> Result<Option<Heading>> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let to = from + if whole { LONG_CLIP } else { CLIP };
        let pieces = self.ear.hear(from, to.min(self.length_ms))?;
        let found = read(&pieces, if whole { 60 } else { 3 });
        Ok(found.map(|(title, number)| Heading {
            ms: from,
            title,
            number,
        }))
    }

    pub fn run(mut self) -> Result<Vec<Found>> {
        let begin = |pause: &Pause| pause.end_ms.saturating_sub(LEAD);
        let mut edges = vec![0];
        edges.extend(self.tracks.iter().filter(|ms| **ms > 0));
        let edge = |ms: u64| edges.iter().any(|edge| edge.abs_diff(ms) < 3_000);
        let mut rest: Vec<Pause> = self.pauses.iter().filter(|pause| !edge(pause.end_ms)).copied().collect();
        rest.retain(|pause| pause.length() >= SHORTEST);
        rest.sort_by_key(|pause| std::cmp::Reverse(pause.length()));
        let most = ((self.length_ms / 3_600_000 * AN_HOUR) as usize).max(FEWEST);
        let later = rest.split_off(most.min(rest.len()));
        let total = (edges.len() + rest.len()) as u64;
        let mut all = Vec::new();
        for (n, ms) in edges.iter().enumerate() {
            (self.progress)(n as u64, total);
            all.extend(self.hear(*ms, true)?);
        }
        for (n, pause) in rest.iter().enumerate() {
            (self.progress)((edges.len() + n) as u64, total);
            all.extend(self.hear(begin(pause), false)?);
        }
        all.sort_by_key(|heading| heading.ms);
        let kept = in_order(&all);
        let mut before = (0, 0);
        for heading in kept.iter().filter(|heading| heading.number.is_some()) {
            let number = heading.number.unwrap_or(0);
            if number > before.1 + 1 {
                let missing = (number - before.1 - 1).min(5) as usize;
                let within = later.iter().filter(|pause| pause.end_ms > before.0 && pause.end_ms < heading.ms);
                for pause in within.take(missing * MORE) {
                    all.extend(self.hear(begin(pause), false)?);
                }
            }
            before = (heading.ms, number);
        }
        all.sort_by_key(|heading| heading.ms);
        let mut found: Vec<Found> = Vec::new();
        let mut last = 0;
        for heading in complete(in_order(&all), self.tracks) {
            let sure = heading.number.is_none_or(|n| n == last + 1 || n == 1);
            last = heading.number.unwrap_or(last);
            if let Some(before) = found.last_mut()
                && heading.ms < before.start_ms + APART
            {
                if before.title != heading.title {
                    before.title = format!("{}: {}", before.title, heading.title);
                }
                continue;
            }
            found.push(Found {
                title: heading.title,
                start_ms: heading.ms,
                sure,
            });
        }
        if let Some(first) = found.first_mut()
            && first.start_ms < EARLY
        {
            first.start_ms = 0;
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<Piece> {
        vec![Piece {
            start_ms: 0,
            end_ms: 5000,
            text: text.into(),
        }]
    }

    fn heading(text: &str) -> Option<(String, Option<u32>)> {
        read(&said(text), 3)
    }

    #[test]
    fn headings_are_recognized_in_several_languages() {
        let found = |text: &str, title: &str, number: u32| {
            assert_eq!(heading(text), Some((title.to_string(), Some(number))), "{text}");
        };
        found("Chapter 8. The Queen's Croquet-Ground", "Chapter 8", 8);
        found("Chapter Twenty-One.", "Chapter 21", 21);
        found("CHAPTER IV", "Chapter 4", 4);
        found("Fünftes Kapitel. Vom Regen", "Kapitel 5", 5);
        found("3. Kapitel", "Kapitel 3", 3);
        found("Chapitre premier", "Chapitre 1", 1);
        found("Capítulo doce", "Capítulo 12", 12);
        assert_eq!(heading("Part Two."), Some(("Part 2".into(), None)));
        assert_eq!(heading("Prologue. It was dark."), Some(("Prologue".into(), None)));
        assert_eq!(heading("End of chapter one."), None);
        assert_eq!(heading("Ende von Kapitel 1."), None);
        assert_eq!(heading("Part of the reason was the rain."), None);
        assert_eq!(heading("The last chapter of his life began."), None);
        assert_eq!(heading("Introduction was not what he wanted to hear now."), None);
    }

    #[test]
    fn a_file_between_two_numbered_ones_gets_the_number_between() {
        let heading = |ms: u64, title: &str, number: u32| Heading {
            ms,
            title: title.into(),
            number: Some(number),
        };
        let heard = vec![
            heading(600_000, "Kapitel 2", 2),
            heading(1_200_000, "Chapter 3", 3),
            heading(2_400_000, "Kapitel 5", 5),
            heading(3_600_000, "Kapitel 8", 8),
        ];
        let tracks: Vec<u64> = (0..7).map(|n| n * 600_000).collect();
        let found = complete(heard, &tracks);
        let found: Vec<(u64, &str)> = found.iter().map(|heading| (heading.ms, heading.title.as_str())).collect();
        assert_eq!(found, [
            (0, "Kapitel 1"),
            (600_000, "Kapitel 2"),
            (1_200_000, "Kapitel 3"),
            (1_800_000, "Kapitel 4"),
            (2_400_000, "Kapitel 5"),
            (3_600_000, "Kapitel 8"),
        ]);
    }

    struct Book(Vec<(u64, &'static str)>);

    impl Ear for Book {
        fn hear(&mut self, from: u64, to: u64) -> Result<Vec<Piece>> {
            let here = self.0.iter().filter(|(ms, _)| (from..to).contains(ms));
            Ok(here.flat_map(|(_, text)| said(text)).collect())
        }
    }

    #[test]
    fn a_stray_mention_is_left_out_and_a_quiet_chapter_is_looked_for() {
        let mut book = Book(vec![
            (100, "My Book, by Someone. Chapter 1."),
            (600_000, "Chapter 7 was her favourite."),
            (900_000, "Chapter 2"),
            (1_800_000, "Chapter three"),
            (2_700_000, "Chapter 4"),
        ]);
        let pause = |end_ms: u64, length: u64| Pause {
            start_ms: end_ms - length,
            end_ms,
        };
        let mut pauses: Vec<Pause> = (1..60).map(|n| pause(n * 50_000 + 7_000, if n < 34 { 1700 } else { 1500 })).collect();
        pauses.extend([pause(600_000, 2000), pause(900_000, 3000), pause(1_800_000, 1600), pause(2_700_000, 3000)]);
        pauses.sort_by_key(|pause| pause.end_ms);
        let search = Headings {
            pauses: &pauses,
            tracks: &[0],
            length_ms: 3_000_000,
            ear: &mut book,
            cancel: &AtomicBool::new(false),
            progress: &|_, _| {},
        };
        let found = search.run().unwrap();
        let found: Vec<(&str, u64)> = found.iter().map(|found| (found.title.as_str(), found.start_ms)).collect();
        assert_eq!(found, [
            ("Chapter 1", 0),
            ("Chapter 2", 900_000 - LEAD),
            ("Chapter 3", 1_800_000 - LEAD),
            ("Chapter 4", 2_700_000 - LEAD),
        ]);
    }
}
