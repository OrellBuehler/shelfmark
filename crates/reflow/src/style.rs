use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::look::{Word, distance};
use crate::text::Piece;

const CLEARLY: [f32; 2] = [1.25, 1.08];
const BOLD: f32 = 1.33;
pub(crate) const LARGE: f32 = 1.35;
const SLANT: std::ops::RangeInclusive<f32> = 0.1..=0.3;
const UPRIGHT: f32 = 0.06;
const CHROMA: u8 = 80;
const LIGHTEST: u32 = 150;
const SAME_COLOR: i32 = 130;
const COLOR_WORDS: usize = 5;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Script {
    #[default]
    Line,
    Raised,
    Lowered,
}

impl Script {
    fn is_line(&self) -> bool {
        *self == Script::Line
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, JsonSchema)]
#[serde(default)]
pub(crate) struct Style {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) italic: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) color: Option<usize>,
    #[serde(skip_serializing_if = "Script::is_line")]
    pub(crate) script: Script,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) code: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Token {
    pub(crate) text: String,
    pub(crate) style: Style,
    pub(crate) size: f32,
    pub(crate) ends_row: bool,
    pub(crate) pages: Vec<usize>,
    pub(crate) seams: Vec<(f32, f32)>,
    pub(crate) sources: Vec<usize>,
    pub(crate) exact: bool,
    pub(crate) glued: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Fonts {
    pub(crate) size: f32,
    weight: f32,
    pub(crate) colors: Vec<[u8; 3]>,
}

fn usual(values: &mut [(f32, usize)], spread: f32) -> f32 {
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = (0, 0..0);
    let (mut from, mut sum) = (0, 0);
    for to in 0..values.len() {
        sum += values[to].1;
        while values[from].0 * spread < values[to].0 {
            sum -= values[from].1;
            from += 1;
        }
        if sum > best.0 {
            best = (sum, from..to + 1);
        }
    }
    let half = best.0 / 2;
    let mut seen = 0;
    values[best.1]
        .iter()
        .find(|(_, count)| {
            seen += count;
            seen > half
        })
        .map_or(0.0, |&(value, _)| value)
}

fn median(values: &mut [(f32, usize)]) -> f32 {
    usual(values, f32::MAX)
}

fn chroma(color: [u8; 3]) -> u8 {
    let [r, g, b] = color;
    r.max(g).max(b) - r.min(g).min(b)
}

fn ink(word: &Word, paper: [u8; 3]) -> Option<[u8; 3]> {
    if chroma(paper) > 40 || paper.iter().any(|&c| c < 100) || word.size == 0.0 {
        return None;
    }
    let color = [0, 1, 2].map(|i| match word.face {
        Some(_) => word.color[i],
        None => (u32::from(word.color[i]) * 255 / u32::from(paper[i])).min(255) as u8,
    });
    let [r, g, b] = color.map(u32::from);
    let light = (r * 3 + g * 6 + b) / 10;
    (chroma(color) >= CHROMA && light <= LIGHTEST).then_some(color)
}

fn says(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

impl Fonts {
    pub(crate) fn new<'a>(pieces: impl Iterator<Item = &'a Piece>) -> Self {
        let mut sizes = Vec::new();
        let mut weights = Vec::new();
        let mut colors: Vec<([u64; 3], u64)> = Vec::new();
        for row in pieces.flat_map(|piece| &piece.rows) {
            for word in row.words.iter().filter(|word| word.size > 0.0) {
                sizes.push((word.size, says(&word.text)));
                if word.face.is_none() {
                    weights.push((word.weight, says(&word.text)));
                }
                let Some(color) = ink(word, row.paper) else {
                    continue;
                };
                let near = colors.iter().position(|(sum, count)| {
                    distance(sum.map(|s| (s / count) as u8), color) < SAME_COLOR
                });
                let index = near.unwrap_or_else(|| {
                    colors.push(([0; 3], 0));
                    colors.len() - 1
                });
                let (sum, count) = &mut colors[index];
                *count += 1;
                for (sum, value) in sum.iter_mut().zip(color) {
                    *sum += u64::from(value);
                }
            }
        }
        Fonts {
            size: median(&mut sizes),
            weight: usual(&mut weights, 1.25),
            colors: colors
                .into_iter()
                .filter(|&(_, count)| count >= COLOR_WORDS as u64)
                .map(|(sum, count)| sum.map(|s| (s / count) as u8))
                .collect(),
        }
    }

    pub(crate) fn tokens(&self, rows: &[(&[Word], [u8; 3])], tinted: bool) -> Vec<Token> {
        let mut words = Vec::new();
        for (row, paper) in rows {
            for (index, word) in row.iter().enumerate() {
                words.push((word, *paper, index + 1 == row.len()));
            }
        }
        let known = |word: &Word| word.size > 0.0 && says(&word.text) > 0;
        let stems = |c: char| "bdfhijklmnpquBDEFHIJKLMNPRTU".contains(c);
        let mut bold: Vec<Option<bool>> = words
            .iter()
            .map(|(word, ..)| match word.face {
                Some(face) => Some(face.bold),
                None => known(word).then_some(word.weight > self.weight * BOLD),
            })
            .collect();
        let mut italic: Vec<Option<bool>> = words
            .iter()
            .map(|(word, ..)| {
                if let Some(face) = word.face {
                    return Some(face.italic);
                }
                let sure = SLANT.contains(&word.slant) || word.slant.abs() < UPRIGHT;
                let sure = sure && known(word) && word.text.chars().any(stems);
                sure.then(|| SLANT.contains(&word.slant))
            })
            .collect();
        let mut color: Vec<Option<Option<usize>>> = words
            .iter()
            .map(|(word, paper, _)| {
                (word.face.is_some() || known(word)).then(|| self.color(word, *paper))
            })
            .collect();
        if !words.iter().all(|(word, ..)| word.face.is_some()) {
            self.settle(&words, rows, tinted, &mut bold, &mut italic, &mut color);
        }
        words
            .iter()
            .enumerate()
            .map(|(index, (word, _, ends_row))| Token {
                text: word.text.clone(),
                style: Style {
                    bold: bold[index].unwrap_or_default(),
                    italic: italic[index].unwrap_or_default(),
                    color: color[index].unwrap_or_default(),
                    script: word.face.unwrap_or_default().script,
                    code: word.face.unwrap_or_default().mono,
                },
                size: word.size,
                ends_row: *ends_row,
                pages: Vec::new(),
                seams: word.seams.clone(),
                sources: vec![word.source],
                exact: word.face.is_some(),
                glued: word.glued,
            })
            .collect()
    }

    fn settle(
        &self,
        words: &[(&Word, [u8; 3], bool)],
        rows: &[(&[Word], [u8; 3])],
        tinted: bool,
        bold: &mut [Option<bool>],
        italic: &mut [Option<bool>],
        color: &mut [Option<Option<usize>>],
    ) {
        let lengths: Vec<usize> = words.iter().map(|(word, ..)| says(&word.text)).collect();
        let sizes = words.iter().zip(&lengths);
        let mut sizes: Vec<(f32, usize)> = sizes.map(|((w, ..), &count)| (w.size, count)).collect();
        let dark = rows.iter().any(|(_, paper)| paper.iter().all(|&c| c < 110));
        let large = median(&mut sizes) > self.size * LARGE;
        if tinted || dark || large {
            let all: usize = lengths.iter().sum();
            let heavy: usize = lengths
                .iter()
                .zip(bold.iter())
                .filter(|(_, bold)| **bold == Some(true))
                .map(|(length, _)| length)
                .sum();
            let share = heavy as f32 / all.max(1) as f32;
            if !(0.1..=0.75).contains(&share) || dark || large {
                bold.fill(Some(share > 0.4));
            }
        }
        for run in runs(color) {
            let all: usize = lengths[run.clone()].iter().sum();
            let heavy: usize = run
                .clone()
                .filter(|&i| bold[i] == Some(true))
                .map(|i| lengths[i])
                .sum();
            if heavy * 10 > all * 6 {
                bold[run].fill(Some(true));
            }
        }
        for index in 1..words.len().saturating_sub(1) {
            let weight = words[index].0.weight;
            let clearly = CLEARLY[usize::from(lengths[index] > 4)];
            let near = [bold[index - 1], bold[index + 1]];
            let stops = |at: usize| words[at].0.text.ends_with(['.', '!', '?', ':']);
            let term = stops(index - 1) && stops(index);
            if near == [Some(false); 2] && !term && weight < self.weight * BOLD * clearly {
                bold[index] = bold[index].map(|_| false);
            }
            if lengths[index] == 1 && words[index - 1].0.text.ends_with(':') {
                bold[index] = bold[index + 1];
            }
        }
        let leads = |index: usize| {
            words[index].0.text.starts_with(char::is_uppercase) || index > 0 && words[index - 1].2
        };
        let leads: Vec<bool> = (0..words.len()).map(leads).collect();
        settle(bold, &lengths, &leads);
        settle(italic, &lengths, &leads);
        settle(color, &lengths, &leads);
    }

    fn color(&self, word: &Word, paper: [u8; 3]) -> Option<usize> {
        let color = ink(word, paper)?;
        let away = |known: &[u8; 3]| distance(*known, color);
        let (index, known) = self
            .colors
            .iter()
            .enumerate()
            .min_by_key(|(_, known)| away(known))?;
        (away(known) < SAME_COLOR * 3 / 2).then_some(index)
    }
}

fn runs(colors: &[Option<Option<usize>>]) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
    for (index, color) in colors.iter().enumerate() {
        if let Some(Some(color)) = color {
            match runs.last_mut() {
                Some((same, run)) if same == color && run.end == index => run.end = index + 1,
                _ => runs.push((*color, index..index + 1)),
            }
        }
    }
    runs.into_iter().map(|(_, run)| run).collect()
}

fn settle<T: Copy + PartialEq>(values: &mut [Option<T>], lengths: &[usize], leads: &[bool]) {
    for index in 0..values.len() {
        let before = values[..index].iter().rev().find_map(|&value| value);
        let after = values[index + 1..].iter().find_map(|&value| value);
        let short = lengths[index] <= 2;
        match (values[index], before, after) {
            (None, Some(a), Some(b)) if a == b => values[index] = Some(a),
            (None, Some(_), Some(b)) if lengths[index] > 0 && leads[index] => {
                values[index] = Some(b);
            }
            (None, None, Some(a)) | (None, Some(a), None) => values[index] = Some(a),
            (Some(_), Some(a), Some(b)) if short && a == b => values[index] = Some(a),
            _ => {}
        }
    }
}
