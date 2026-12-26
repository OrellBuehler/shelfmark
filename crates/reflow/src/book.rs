use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::contents::{self, Contents, Entry, chapter, key};
use crate::digital::Face;
use crate::look::{Word, breadth, breaks, distance};
use crate::outline::Mark;
use crate::pictures::{Picture, is_light};
use crate::review::{Origin, Spot, origins, spots};
use crate::series::{Label, Series, is_short, mend};
use crate::style::{Fonts, LARGE, Style, Token};
use crate::table;
use crate::text::{Kind, Piece, Place, Rect, Row, Scan, pieces};

const RUNNING_PAGES: usize = 3;
const EDGE: f32 = 0.1;
const BOX: i32 = 100;
const DISPLAY: f32 = 2.2;
const UNSURE: f32 = 0.75;
const LEGIBLE: f32 = 0.9;
const COMMON: usize = 5;
const CAPTION: usize = 5;
const HEADING_WORDS: usize = 20;
const LONG_WORD: usize = 14;
const GAP: f32 = 1.8;
const MISSED: f32 = 3.0;
const STRIP_WORDS: usize = 5;
const BAND_WORDS: usize = 6;
const PLAIN_WORDS: usize = 6;
const COVER_WORDS: usize = 100;
const ENDS: [char; 10] = ['.', '!', '?', ':', '…', '"', '”', '’', '—', ')'];
const AND: [&str; 8] = ["and", "or", "und", "oder", "et", "ou", "y", "o"];
const BULLETS: &str = "•●▪■◦▶►➤➢▸";
const DOTS: &str = "•●▪■◦▶►➤➢▸·∙";

static TIGHT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[\p{L}\d][,:;!?](\p{L}|["“‘]\p{L})|\p{Ll}\.(\p{Lu}|["“‘]\p{Lu})"#)
        .expect("the pattern is valid")
});
static SENTENCES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\p{Ll}[.!?]\s+\p{Lu}").expect("the pattern is valid"));

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Inline {
    Text(String, Style),
    Break,
    Page(usize),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Shape {
    Page(usize),
    Heading(u8),
    Paragraph,
    Code,
    Bullet,
    Numbered(u32),
    Table {
        rows: Vec<Vec<Vec<Inline>>>,
        header: bool,
    },
    Pictures(Vec<Figure>),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Figure {
    pub(crate) picture: usize,
    pub(crate) width: f32,
    pub(crate) alt: String,
    pub(crate) caption: Vec<Inline>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Block {
    pub(crate) shape: Shape,
    pub(crate) text: Vec<Inline>,
    pub(crate) large: bool,
    pub(crate) boxed: bool,
    pub(crate) id: Option<String>,
    pub(crate) origins: Vec<Origin>,
}

impl Block {
    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty() && !matches!(self.shape, Shape::Table { .. })
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Book {
    pub(crate) blocks: Vec<Block>,
    #[serde(skip)]
    pub(crate) pictures: Vec<Picture>,
    pub(crate) colors: Vec<[u8; 3]>,
    pub(crate) listed: bool,
    pub(crate) pages: usize,
    pub(crate) spots: Vec<Spot>,
}

pub(crate) struct Source {
    pub(crate) page: usize,
    pub(crate) rect: Rect,
    pub(crate) text: String,
    pub(crate) confidence: f32,
}

struct Sheet {
    page: usize,
    pieces: Vec<Piece>,
    pictures: Vec<usize>,
    paper: [u8; 3],
    skew: f32,
    width: f32,
}

#[derive(Clone, Debug)]
struct Frame {
    picture: usize,
    rect: Rect,
    reach: Rect,
    whole: bool,
    width: f32,
    alt: Vec<String>,
    caption: Vec<Token>,
}

#[derive(Clone, Debug)]
struct Draft {
    kind: Kind,
    rect: Rect,
    tokens: Vec<Token>,
    label: Option<Label>,
    boxed: bool,
    confidence: f32,
    shape: Shape,
    title: Option<(Option<String>, String)>,
    cells: Vec<Vec<Vec<Token>>>,
    strip: bool,
    place: Place,
    frames: Vec<Frame>,
    from: Vec<usize>,
    origin: Option<(usize, Rect)>,
}

type Known = HashMap<String, usize>;

const NOWHERE: Rect = Rect {
    x0: 0.0,
    y0: 0.0,
    x1: 0.0,
    y1: 0.0,
};

fn together<'a>(texts: impl Iterator<Item = (&'a str, bool)>) -> String {
    let mut out = String::new();
    for (text, glued) in texts {
        if !out.is_empty() && !glued {
            out.push(' ');
        }
        out.push_str(text);
    }
    out
}

fn words(tokens: &[Token]) -> String {
    together(tokens.iter().map(|t| (t.text.as_str(), t.glued)))
}

pub(crate) fn line_text(words: &[Word]) -> String {
    together(words.iter().map(|w| (w.text.as_str(), w.glued)))
}

fn row_text(row: &Row) -> String {
    line_text(&row.words)
}

fn middle(mut values: Vec<f32>) -> f32 {
    let half = values.len() / 2;
    match values.is_empty() {
        true => 0.0,
        false => *values.select_nth_unstable_by(half, f32::total_cmp).1,
    }
}

impl Draft {
    fn new(shape: Shape, rect: Rect) -> Self {
        Draft {
            kind: Kind::Text,
            rect,
            tokens: Vec::new(),
            label: None,
            boxed: false,
            confidence: 1.0,
            shape,
            title: None,
            cells: Vec::new(),
            strip: false,
            place: Place::Text,
            frames: Vec::new(),
            from: Vec::new(),
            origin: None,
        }
    }

    fn is_picture(&self) -> bool {
        !self.frames.is_empty()
    }

    fn size(&self) -> f32 {
        let sizes = self.tokens.iter().map(|t| t.size).filter(|&s| s > 0.0);
        middle(sizes.collect())
    }

    fn text(&self) -> String {
        words(&self.tokens)
    }

    fn read(&self) -> impl Iterator<Item = usize> {
        let cells = self.cells.iter().flatten().flatten();
        let captions = self.frames.iter().flat_map(|frame| &frame.caption);
        let tokens = self.tokens.iter().chain(cells).chain(captions);
        tokens.flat_map(|token| &token.sources).copied()
    }

    fn sources(&self) -> Vec<usize> {
        self.read().chain(self.from.iter().copied()).collect()
    }
}

fn offset(numbers: &[Option<u32>]) -> Option<i64> {
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for (index, number) in numbers.iter().enumerate() {
        if let Some(number) = number {
            *votes.entry(i64::from(*number) - index as i64).or_default() += 1;
        }
    }
    let (offset, count) = votes
        .into_iter()
        .max_by_key(|&(offset, count)| (count, offset))?;
    (count > 1 && count * 2 > numbers.iter().flatten().count()).then_some(offset)
}

struct Furniture {
    keys: HashSet<String>,
    titles: HashSet<String>,
    names: HashMap<String, String>,
}

fn at_edge(piece: &Piece, height: f32) -> bool {
    let (_, y) = piece.rows[0].rect.center();
    piece.rows.len() == 1 && (y < height * EDGE || y > height * (1.0 - EDGE))
}

impl Furniture {
    fn find(sheets: &[Vec<Piece>], heights: &[f32]) -> Self {
        let mut seen: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for (pieces, height) in sheets.iter().zip(heights) {
            let mut here = HashSet::new();
            for piece in pieces {
                if piece.kind == Kind::Running || at_edge(piece, *height) {
                    let text: Vec<String> = piece.rows.iter().map(row_text).collect();
                    let text = text.join(" ");
                    let key = key(&text);
                    if key.chars().any(char::is_alphabetic) && here.insert(key.clone()) {
                        *seen.entry(key).or_default().entry(text).or_default() += 1;
                    }
                }
            }
        }
        seen.retain(|_, texts| texts.values().sum::<usize>() >= RUNNING_PAGES);
        Furniture {
            keys: seen.keys().cloned().collect(),
            titles: HashSet::new(),
            names: seen
                .into_iter()
                .filter_map(|(key, texts)| {
                    let (text, _) = texts.into_iter().max_by_key(|(_, count)| *count)?;
                    Some((key, text))
                })
                .collect(),
        }
    }

    fn add(&mut self, contents: &Contents) {
        for entry in &contents.entries {
            self.titles.insert(key(&entry.title));
            if let Some(label) = &entry.label {
                self.titles.insert(key(label));
            }
        }
    }

    fn holds(&self, piece: &Piece, height: f32, folios: &[Rect]) -> bool {
        let level = |folio: &Rect| (folio.y0..folio.y1).contains(&piece.rect.center().1);
        if piece.kind == Kind::Number || (piece.kind == Kind::Running && folios.iter().any(level)) {
            return true;
        }
        if piece.kind != Kind::Running && !at_edge(piece, height) {
            return false;
        }
        let text: Vec<String> = piece.rows.iter().map(row_text).collect();
        let key = key(&text.join(" "));
        let digits = key.trim_matches(|c: char| c.is_ascii_digit());
        self.keys.contains(&key)
            || self.keys.contains(digits)
            || (piece.kind == Kind::Running
                && digits.len() > 3
                && self.titles.iter().any(|title| title.starts_with(digits)))
    }
}

fn boxed(piece: &Piece, paper: [u8; 3]) -> bool {
    let first = piece.rows[0].paper;
    let away = |row: &&Row| distance(row.paper, paper) > BOX && distance(row.paper, first) < BOX;
    piece.rows.iter().filter(away).count() * 5 >= piece.rows.len() * 4
}

fn lead(sheets: &[Sheet], size: f32) -> f32 {
    let mut leads = Vec::new();
    for piece in sheets.iter().flat_map(|sheet| &sheet.pieces) {
        for pair in piece.rows.windows(2) {
            let sizes = (row_size(&pair[0]), row_size(&pair[1]));
            if sizes.0 > size * 0.85
                && sizes.0 < size * 1.15
                && sizes.1 > size * 0.85
                && sizes.1 < size * 1.15
            {
                leads.push((pair[1].rect.center().1 - pair[0].rect.center().1) / size);
            }
        }
    }
    match leads.is_empty() {
        true => 1.4,
        false => middle(leads),
    }
}

fn row_size(row: &Row) -> f32 {
    middle(
        row.words
            .iter()
            .map(|w| w.size)
            .filter(|&s| s > 0.0)
            .collect(),
    )
}

fn listed(rows: &[Row]) -> Vec<Option<u32>> {
    let mut numbers: Vec<Option<u32>> = rows
        .iter()
        .map(|row| {
            let first = &row.words.first()?.text;
            first.strip_suffix(['.', ')'])?.parse().ok()
        })
        .collect();
    let found: Vec<(usize, u32)> = numbers
        .iter()
        .enumerate()
        .filter_map(|(index, number)| Some((index, (*number)?)))
        .collect();
    let rising = found.len() > 1 && found.windows(2).all(|pair| pair[1].1 == pair[0].1 + 1);
    if !rising {
        numbers.fill(None);
    }
    numbers
}

fn is_code(row: &Row) -> bool {
    let count = |words: &mut dyn Iterator<Item = &Word>| -> usize {
        words.map(|word| word.text.chars().count()).sum()
    };
    let mono = |word: &&Word| word.face.is_some_and(|face| face.mono);
    let all = count(&mut row.words.iter());
    row.words.first().is_some_and(|word| mono(&word))
        && count(&mut row.words.iter().filter(mono)) * 10 >= all * 7
}

fn passages(piece: &Piece, lead: f32) -> Vec<(Shape, Vec<&Row>)> {
    if piece.kind == Kind::Heading {
        return paragraphs(&piece.rows, lead);
    }
    let mut runs: Vec<(bool, Range<usize>)> = Vec::new();
    for run in piece.rows.chunk_by(|a, b| is_code(a) == is_code(b)) {
        let from = runs.last().map_or(0, |(_, run)| run.end);
        let to = from + run.len();
        let code = is_code(&run[0]) && (run.len() > 1 || piece.rows.len() == 1);
        match runs.last_mut() {
            Some((last, all)) if *last == code => all.end = to,
            _ => runs.push((code, from..to)),
        }
    }
    let mut found = Vec::new();
    for (code, run) in runs {
        let rows = &piece.rows[run];
        match code {
            true => found.push((Shape::Code, rows.iter().collect())),
            false => found.extend(paragraphs(rows, lead)),
        }
    }
    found
}

fn listing(rows: &[&Row], tokens: &mut [Token]) {
    let words = || rows.iter().flat_map(|row| &row.words);
    let wide = |word: &Word| (word.x1 - word.x0) / word.text.chars().count().max(1) as f32;
    let wide = middle(words().map(wide).collect()).max(1.0);
    let left = rows.iter().map(|row| row.rect.x0).fold(f32::MAX, f32::min);
    let line = |row: &Row| row.words[0].base;
    let steps = rows.windows(2).map(|pair| line(pair[1]) - line(pair[0]));
    let step = steps.fold(f32::MAX, f32::min).max(row_size(rows[0]) * 0.9);
    let mut tokens = tokens.iter_mut();
    for (index, row) in rows.iter().enumerate() {
        let mut end = left;
        for (at, word) in row.words.iter().enumerate() {
            let Some(token) = tokens.next() else {
                return;
            };
            let gap = ((word.x0 - end) / wide).round().max(0.0) as usize;
            let gap = gap.max(usize::from(at > 0 && !word.glued));
            let breaks = match index.checked_sub(1).filter(|_| at == 0) {
                Some(above) => ((line(row) - line(rows[above])) / step)
                    .round()
                    .clamp(1.0, 3.0),
                None => 0.0,
            };
            let (breaks, gap) = ("\n".repeat(breaks as usize), " ".repeat(gap));
            token.text = format!("{breaks}{gap}{}", token.text);
            token.glued = true;
            end = word.x1;
        }
    }
}

fn whole_listings(pieces: &[Piece]) -> Vec<Piece> {
    let mut whole: Vec<Piece> = Vec::new();
    let code = |piece: &Piece| piece.kind != Kind::Heading && piece.rows.iter().all(is_code);
    for piece in pieces {
        let size = piece.rows.first().map_or(0.0, row_size);
        match whole.last_mut() {
            Some(last)
                if code(last)
                    && code(piece)
                    && last.rect.shares_column(&piece.rect)
                    && (-0.5..2.5).contains(&((piece.rect.y0 - last.rect.y1) / size.max(1.0))) =>
            {
                last.rect = last.rect.union(&piece.rect);
                last.rows.extend(piece.rows.iter().cloned());
            }
            _ => whole.push(piece.clone()),
        }
    }
    whole
}

fn paragraphs(rows: &[Row], lead: f32) -> Vec<(Shape, Vec<&Row>)> {
    let sizes: Vec<f32> = rows.iter().map(row_size).collect();
    let alike = |a: f32, b: f32| a > 0.0 && b > 0.0 && a.max(b) < a.min(b) * 1.3;
    let steps: Vec<f32> = rows
        .windows(2)
        .map(|pair| pair[1].rect.center().1 - pair[0].rect.center().1)
        .collect();
    let even: Vec<f32> = (0..steps.len())
        .filter(|&i| alike(sizes[i], sizes[i + 1]))
        .map(|i| steps[i] / sizes[i + 1])
        .collect();
    let usual = match even.len() {
        0..=2 => lead * 1.1,
        _ => middle(even).min(lead * 1.15),
    };
    let left = rows.iter().map(|row| row.rect.x0).fold(f32::MAX, f32::min);
    let flush = |index: usize| rows[index].rect.x0 - left < sizes[index].max(1.0) * 0.5;
    let right = rows.iter().map(|row| row.rect.x1).fold(0.0, f32::max);
    let ended = |index: usize| {
        let last = rows[index].words.last();
        right - rows[index].rect.x1 > sizes[index].max(1.0) * 3.0
            && last.is_some_and(|word| word.text.ends_with(ENDS))
    };
    let deep = (0..rows.len()).filter(|&i| !flush(i));
    let deep: Vec<f32> = deep.map(|i| rows[i].rect.x0 - left).collect();
    let usual_indent = middle(deep.clone());
    let same = |indent: &&f32| (**indent - usual_indent).abs() < sizes[0].max(1.0) * 0.4;
    let aligned = deep.len() * 2 < rows.len();
    let regular = deep.len() < rows.len() && deep.iter().filter(same).count() == deep.len();
    let numbers = listed(rows);
    let mut found: Vec<(Shape, Vec<&Row>)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let shape = match (numbers[index], row.words.first()) {
            (Some(number), _) => Some(Shape::Numbered(number)),
            (None, Some(word)) if word.text.starts_with(|c| BULLETS.contains(c)) => {
                Some(Shape::Bullet)
            }
            _ => None,
        };
        let dotted = |row: &Row| {
            let last = row.words.last();
            last.is_some_and(|word| word.text.chars().all(|c| DOTS.contains(c)))
        };
        let starts = index == 0
            || shape.is_some()
            || !dotted(&rows[index - 1]) && {
                let size = sizes[index];
                let indent = row.rect.x0 - left;
                let wide = steps[index - 1] > usual * size.max(sizes[index - 1]) * 1.25;
                let indented = rows.len() > 2
                    && indent > size * 0.8
                    && indent < size * 4.0
                    && (aligned && flush(index - 1) || (aligned || regular) && ended(index - 1))
                    && (index + 1 == rows.len() || flush(index + 1) || ended(index));
                wide || indented || !alike(size, sizes[index - 1])
            };
        match found.last_mut() {
            Some((_, rows)) if !starts => rows.push(row),
            _ => found.push((shape.unwrap_or(Shape::Paragraph), vec![row])),
        }
    }
    found
}

fn spaced(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len());
    for token in tokens {
        match TIGHT
            .find(&token.text)
            .filter(|_| !token.exact && !token.text.contains(['/', '@']))
        {
            Some(found) => {
                let first = found.as_str().char_indices().nth(2).map_or(0, |(at, _)| at);
                let (left, right) = token.text.split_at(found.start() + first);
                out.push(Token {
                    text: left.to_string(),
                    ends_row: false,
                    ..token.clone()
                });
                out.push(Token {
                    text: right.to_string(),
                    ..token
                });
            }
            None => out.push(token),
        }
    }
    out
}

fn drafts(sheet: &Sheet, fonts: &Fonts, lead: f32) -> Vec<Draft> {
    let mut drafts = Vec::new();
    for piece in &whole_listings(&sheet.pieces) {
        let boxed = boxed(piece, sheet.paper);
        let sure = |rows: &[&Row]| rows.iter().map(|row| row.confidence).fold(1.0, f32::min);
        let draft = |shape: Shape, tokens: Vec<Token>, rect: Rect, confidence: f32| Draft {
            kind: piece.kind,
            tokens,
            boxed,
            confidence,
            place: piece.place,
            ..Draft::new(shape, rect)
        };
        if piece.kind == Kind::Table
            && let Some(grid) = table::grid(piece, sheet.skew)
        {
            let paper = piece.rows[0].paper;
            let shape = Shape::Table {
                rows: Vec::new(),
                header: grid.header,
            };
            let mut table = draft(shape, Vec::new(), piece.rect, 1.0);
            table.cells = grid
                .rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| {
                            let rows: Vec<(&[Word], [u8; 3])> =
                                cell.iter().map(|&words| (words, paper)).collect();
                            fonts.tokens(&rows, false)
                        })
                        .collect()
                })
                .collect();
            drafts.push(table);
            continue;
        }
        for (shape, rows) in passages(piece, lead) {
            let rect = rows
                .iter()
                .fold(rows[0].rect, |all, row| all.union(&row.rect));
            let confidence = sure(&rows);
            let lines = rows.clone();
            let rows: Vec<(&[Word], [u8; 3])> = rows
                .iter()
                .map(|row| (row.words.as_slice(), row.paper))
                .collect();
            let mut tokens = spaced(fonts.tokens(&rows, boxed));
            if tokens
                .iter()
                .filter(|token| !token.exact && (token.text == ">" || is_dot(token)))
                .count()
                > 1
            {
                for token in tokens.iter_mut().filter(|token| token.text == ">") {
                    token.text = "•".to_string();
                }
            }
            if shape == Shape::Code {
                tokens = fonts.tokens(&rows, boxed);
                listing(&lines, &mut tokens);
            } else if shape != Shape::Paragraph {
                let first = tokens[0]
                    .text
                    .trim_start_matches(|c| c == '>' || BULLETS.contains(c));
                match first.is_empty() || matches!(shape, Shape::Numbered(_)) {
                    true => drop(tokens.remove(0)),
                    false => tokens[0].text = first.to_string(),
                }
            }
            if !tokens.is_empty() {
                drafts.push(draft(shape, tokens, rect, confidence));
            }
        }
    }
    drafts
}

fn rejoined(drafts: Vec<Draft>) -> Vec<Draft> {
    let mut out: Vec<Draft> = Vec::new();
    for mut draft in drafts {
        let size = draft.size();
        let home = out.iter_mut().find(|other| {
            let last = other.tokens.last().map_or("", |token| token.text.as_str());
            let (a, b) = (&other.rect, &draft.rect);
            let first = draft.tokens.first().map_or("", |token| token.text.as_str());
            let open = match is_short(last) {
                true => first.starts_with(|c: char| c.is_ascii_digit()),
                false => {
                    !last.ends_with(['.', '!', '?', ':']) && first.starts_with(char::is_lowercase)
                }
            };
            let plain = other.shape == Shape::Paragraph && draft.shape == Shape::Paragraph;
            open && plain
                && other.kind != Kind::Table
                && other.boxed == draft.boxed
                && other.place == draft.place
                && (a.x0 - b.x0).abs() < size
                && (-0.5..0.7).contains(&((b.y0 - a.y1) / size))
                && (other.size() / size - 1.0).abs() < 0.15
        });
        match home {
            Some(other) => {
                other.rect = other.rect.union(&draft.rect);
                other.tokens.append(&mut draft.tokens);
            }
            None => out.push(draft),
        }
    }
    out
}

fn labelled(drafts: Vec<Draft>, series: &Series) -> Vec<Draft> {
    let mut out = Vec::new();
    for draft in drafts {
        if draft.shape == Shape::Code {
            out.push(draft);
            continue;
        }
        let mut rest = draft.clone();
        rest.tokens.clear();
        let mut at = 0;
        while at < draft.tokens.len() {
            match series.label(&draft.tokens, at) {
                Some(label) => {
                    if !rest.tokens.is_empty() || rest.label.is_some() {
                        out.push(rest.clone());
                    }
                    let end = at + label.tokens;
                    rest.tokens = vec![Token {
                        text: String::new(),
                        ends_row: draft.tokens[end - 1].ends_row,
                        ..draft.tokens[at].clone()
                    }];
                    rest.label = Some(label);
                    rest.shape = Shape::Paragraph;
                    at = end;
                }
                None => {
                    rest.tokens.push(draft.tokens[at].clone());
                    at += 1;
                }
            }
        }
        if draft.tokens.is_empty() || !rest.tokens.is_empty() {
            out.push(rest);
        }
    }
    out
}

fn strips(drafts: &mut Vec<Draft>) {
    let short = |draft: &Draft| {
        draft.label.is_none()
            && draft.shape == Shape::Paragraph
            && draft.tokens.len() <= STRIP_WORDS
    };
    let level = |a: &Rect, b: &Rect| {
        let height = (a.y1 - a.y0).min(b.y1 - b.y0);
        (a.center().1 - b.center().1).abs() < height * 0.8 && !a.shares_column(b)
    };
    let mut index = 0;
    while index < drafts.len() {
        let rect = drafts[index].rect;
        let first = &drafts[index];
        let row: Vec<usize> = (index..drafts.len())
            .filter(|&at| {
                let other = &drafts[at];
                short(other)
                    && other.boxed == first.boxed
                    && (at == index || level(&rect, &other.rect))
            })
            .collect();
        if short(first) && !first.strip && row.len() > 1 {
            let mut strip: Vec<Draft> = row.iter().rev().map(|&at| drafts.remove(at)).collect();
            strip.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
            let whole = strip.iter().fold(rect, |all, draft| all.union(&draft.rect));
            for draft in &mut strip {
                draft.rect = whole;
                draft.strip = true;
            }
            index += strip.len();
            let at = index - strip.len();
            drafts.splice(at..at, strip);
        } else {
            index += 1;
        }
    }
}

fn sorted(mut drafts: Vec<Draft>) -> Vec<Draft> {
    if drafts.iter().all(|draft| draft.label.is_none()) {
        return drafts;
    }
    strips(&mut drafts);
    let from = |draft: &Draft| draft.label.as_ref().map_or(0, |label| label.from);
    let labels: Vec<(Rect, u32)> = drafts
        .iter()
        .filter(|draft| draft.label.is_some())
        .map(|draft| (draft.rect, from(draft)))
        .collect();
    let mut groups: Vec<(u32, Vec<Draft>)> = vec![(0, Vec::new())];
    let mut rest = Vec::new();
    for draft in drafts {
        match draft.label {
            Some(_) => groups.push((from(&draft) * 2 + 1, vec![draft])),
            None => rest.push((groups.len() - 1, draft)),
        }
    }
    for (last, draft) in rest {
        let above = |index: usize| {
            let same = |other: &Rect| index > last && *other == draft.rect;
            let rects = groups[index].1.iter().map(|other| other.rect);
            rects
                .filter(|other| other.y0 <= draft.rect.y0 && !same(other))
                .filter(|other| other.shares_column(&draft.rect))
                .map(|other| other.y0)
                .reduce(f32::max)
        };
        let home = (0..groups.len())
            .filter_map(|index| Some((above(index)?, index)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, index)| index);
        let below = labels
            .iter()
            .filter(|(rect, _)| rect.y0 > draft.rect.y0 && rect.shares_column(&draft.rect))
            .min_by(|a, b| a.0.y0.total_cmp(&b.0.y0));
        match (home, below) {
            (Some(home), _) => groups[home].1.push(draft),
            (None, Some((_, from))) if draft.tokens.len() <= STRIP_WORDS => {
                groups.push((from * 2, vec![draft]));
            }
            _ => groups[last].1.push(draft),
        }
    }
    groups.sort_by_key(|group| group.0);
    groups.into_iter().flat_map(|group| group.1).collect()
}

fn framed(
    drafts: Vec<Draft>,
    sheet: &Sheet,
    pictures: &[Picture],
    hidden: &HashSet<usize>,
) -> (Vec<Draft>, Vec<Draft>) {
    let mut frames: Vec<Frame> = sheet
        .pictures
        .iter()
        .map(|&picture| {
            let Picture { rect, whole, .. } = pictures[picture];
            Frame {
                picture,
                rect,
                reach: rect,
                whole,
                width: (rect.x1 - rect.x0) / sheet.width.max(1.0),
                alt: Vec::new(),
                caption: Vec::new(),
            }
        })
        .collect();
    let mut text: Vec<Draft> = Vec::new();
    let mut told = None;
    for mut draft in drafts {
        match draft.place {
            Place::Inside(at) => {
                if draft.label.is_some() {
                    told = Some(draft.place);
                }
                let plain = !draft.kind.is_picture() && draft.tokens.len() >= PLAIN_WORDS;
                if told == Some(draft.place) || plain {
                    text.push(draft);
                } else if draft.confidence >= LEGIBLE && draft.text().chars().count() > 1 {
                    frames[at].alt.push(draft.text());
                }
            }
            Place::Caption(at) if draft.label.is_none() => {
                frames[at].reach = frames[at].reach.union(&draft.rect);
                frames[at].caption.append(&mut draft.tokens);
            }
            _ => text.push(draft),
        }
    }
    let mut rows: Vec<Vec<Frame>> = Vec::new();
    frames.retain(|frame| !hidden.contains(&frame.picture));
    for frame in frames {
        let beside = |other: &Frame| {
            let (a, b) = (&frame.rect, &other.rect);
            let (tall, low) = (a.y1 - a.y0, b.y1 - b.y0);
            let (tall, low) = (tall.max(low), tall.min(low));
            let shared = a.x1.min(b.x1) - a.x0.max(b.x0);
            (a.center().1 - b.center().1).abs() < low * 0.25
                && tall < low * 1.5
                && shared < (a.x1 - a.x0).min(b.x1 - b.x0) * 0.1
        };
        match rows.iter_mut().find(|row| row.iter().all(beside)) {
            Some(row) => row.push(frame),
            None => rows.push(vec![frame]),
        }
    }
    let rows = rows.into_iter().map(|mut row| {
        row.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
        let reach = row.iter().map(|frame| frame.reach);
        let rect = reach.reduce(|a, b| a.union(&b)).unwrap_or(row[0].rect);
        Draft {
            frames: row,
            origin: Some((sheet.page, rect)),
            ..Draft::new(Shape::Pictures(Vec::new()), rect)
        }
    });
    (text, rows.collect())
}

fn hung(mut drafts: Vec<Draft>, pictures: Vec<Draft>, sheet: &Sheet) -> Vec<Draft> {
    for picture in pictures {
        let rect = picture.rect;
        let beside = |draft: &Draft| {
            let (a, b) = (&draft.rect, &rect);
            let shared = a.x1.min(b.x1) - a.x0.max(b.x0);
            shared > (a.x1 - a.x0).min(b.x1 - b.x0) * 0.25
        };
        let inside = |draft: &Draft| match draft.place {
            Place::Inside(at) => {
                let own = |frame: &Frame| Some(&frame.picture) == sheet.pictures.get(at);
                picture.frames.iter().any(own)
            }
            _ => false,
        };
        let near = |&at: &usize| beside(&drafts[at]);
        let gap = |at: usize| (rect.y0 - drafts[at].rect.y1).max(0.0);
        let above = (0..drafts.len())
            .filter(near)
            .filter(|&at| drafts[at].rect.y0 < rect.y0)
            .min_by(|&a, &b| gap(a).total_cmp(&gap(b)).then(b.cmp(&a)));
        let below = (0..drafts.len())
            .filter(near)
            .filter(|&at| drafts[at].rect.center().1 > rect.y1)
            .min_by(|&a, &b| drafts[a].rect.y0.total_cmp(&drafts[b].rect.y0));
        let close = |at: &usize| {
            let under = (drafts[*at].rect.y0 - rect.y1).max(0.0);
            above.is_none_or(|above| under * 1.5 < gap(above))
        };
        let leads = |draft: &Draft| {
            let last = draft.tokens.last();
            let (_, y) = draft.rect.center();
            last.is_some_and(|token| token.text.ends_with(':'))
                && !beside(draft)
                && (rect.y0..rect.y1).contains(&y)
        };
        let led = drafts.iter().position(leads).map(|at| at + 1);
        let lower = || drafts.iter().position(|draft| draft.rect.y0 > rect.y0);
        let at = match picture.frames[0].whole {
            true => 0,
            false => (drafts.iter().position(inside))
                .or(led)
                .or(below.filter(close))
                .or(above.map(|at| at + 1))
                .or_else(lower)
                .unwrap_or(drafts.len()),
        };
        drafts.insert(at, picture);
    }
    drafts
}

fn hidden(sheets: &[Sheet], pictures: &[Picture]) -> HashSet<usize> {
    let words = |sheet: &Sheet| {
        let rows = sheet.pieces.iter().flat_map(|piece| &piece.rows);
        rows.map(|row| row.words.len()).sum::<usize>()
    };
    let shown = || {
        let pages = sheets.iter().enumerate();
        pages.flat_map(|(page, sheet)| sheet.pictures.iter().map(move |&at| (page, at)))
    };
    let running = |picture: &Picture| {
        let same = shown().filter(|&(_, other)| picture.repeats(&pictures[other]));
        let pages: HashSet<usize> = same.map(|(page, _)| page).collect();
        pages.len() >= RUNNING_PAGES
    };
    shown()
        .filter(|&(page, at)| {
            let cover = page == 0 && (pictures[at].whole || words(&sheets[0]) < COVER_WORDS);
            cover || running(&pictures[at])
        })
        .map(|(_, at)| at)
        .collect()
}

fn strays(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut costs: Vec<usize> = (0..=b.len()).collect();
    for (index, x) in a.chars().enumerate() {
        let mut corner = std::mem::replace(&mut costs[0], index + 1);
        for (at, y) in b.iter().enumerate() {
            let cost = (corner + usize::from(x != *y)).min(costs[at].min(costs[at + 1]) + 1);
            corner = std::mem::replace(&mut costs[at + 1], cost);
        }
    }
    costs[b.len()]
}

fn agreed(captions: &mut [&mut Vec<Token>]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for caption in captions.iter() {
        *counts.entry(words(caption)).or_default() += 1;
    }
    for caption in captions {
        let text = words(caption);
        let length = text.chars().count();
        if caption.len() != 1 || length < CAPTION || text.contains(|c: char| c.is_numeric()) {
            continue;
        }
        let close = |other: &str| strays(&text, other) * 4 <= length;
        let common = counts.iter().filter(|(other, _)| close(other));
        let common = common.max_by_key(|&(other, count)| (count, other));
        if let Some((other, count)) = common
            && *count >= counts[&text] * COMMON
        {
            caption[0].text = other.clone();
        }
    }
}

fn vocabulary(drafts: &[Vec<Draft>]) -> Known {
    let mut words = Known::new();
    let cells = drafts
        .iter()
        .flatten()
        .flat_map(|draft| draft.cells.iter().flatten());
    let texts = drafts.iter().flatten().map(|draft| &draft.tokens);
    for tokens in texts.chain(cells) {
        for (index, token) in tokens.iter().enumerate() {
            let cut = (token.ends_row && token.text.ends_with('-'))
                || (index > 0
                    && tokens[index - 1].ends_row
                    && tokens[index - 1].text.ends_with('-'));
            let word = bare(&token.text);
            if !cut && word.chars().count() > 1 {
                *words.entry(word.to_string()).or_default() += 1;
                if let Some((first, _)) = word.split_once('-') {
                    *words.entry(format!("{first}-")).or_default() += 1;
                }
                if word.contains(char::is_lowercase) && word.contains(char::is_uppercase) {
                    *words.entry(word.to_lowercase()).or_default() += 1;
                }
            }
        }
    }
    words
}

fn bare(text: &str) -> &str {
    text.trim_matches(|c: char| !c.is_alphanumeric())
}

fn unglued(tokens: Vec<Token>, known: &Known) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len());
    for token in tokens {
        match cuts(&token, known) {
            Some(texts) => {
                let last = texts.len() - 1;
                out.extend(texts.into_iter().enumerate().map(|(index, text)| Token {
                    text,
                    ends_row: token.ends_row && index == last,
                    pages: if index == 0 {
                        token.pages.clone()
                    } else {
                        Vec::new()
                    },
                    ..token.clone()
                }));
            }
            None => out.push(token),
        }
    }
    out
}

fn cuts(token: &Token, known: &Known) -> Option<Vec<String>> {
    let chars: Vec<char> = token.text.chars().collect();
    let capitals = !token.exact && chars.len() > 6 && !chars.iter().any(|c| c.is_lowercase());
    let own = known
        .get(&bare(&token.text).to_lowercase())
        .copied()
        .unwrap_or(0);
    let has = |from: usize, to: usize| {
        let part: String = chars[from..to].iter().collect();
        let word = bare(&part);
        match word.chars().count() {
            1 => !capitals && matches!(word, "a" | "I" | "A"),
            2 if capitals => false,
            length => {
                let least = match own > 1 {
                    true => 5,
                    false if capitals || length < 3 => 2,
                    false => 1,
                };
                known
                    .get(&word.to_lowercase())
                    .is_some_and(|&count| count >= least)
            }
        }
    };
    if chars.len() < 4 || own > 3 {
        return None;
    }
    let wide = token
        .seams
        .iter()
        .map(|seam| seam.1 * 0.45)
        .fold(GAP, f32::max);
    let total: f32 = chars.iter().copied().map(breadth).sum();
    let mut before = 0.0;
    let mut places = vec![0.0; chars.len()];
    let length = chars.len() as f32;
    let mut free = vec![false; chars.len() + 1];
    for index in 1..chars.len() {
        before += breadth(chars[index - 1]);
        places[index] = before;
        let (left, right) = (chars[index - 1], chars[index]);
        let opens = chars[..index].iter().filter(|&&c| c == '"').count() % 2 == 0;
        if left == '"' && !opens || right == '"' && !opens {
            continue;
        }
        let border = left.is_lowercase() && right.is_uppercase()
            || ".,:;!?&".contains(left) && right.is_alphabetic()
            || left == '"'
            || right == '"';
        let border = match token.exact {
            true => {
                border && (right.is_uppercase() || ",;".contains(left))
                    || ".,:;".contains(left) && "“‘«„".contains(right)
            }
            false => border,
        };
        let seam = token.seams.iter().any(|&(at, gap)| {
            gap >= wide && (at - before / total).abs() * length <= 1.0 + length * 0.04
        });
        free[index] = breaks(&chars, index) && (border || capitals || seam);
    }
    let strong: Vec<usize> = token
        .seams
        .iter()
        .filter(|seam| seam.1 >= wide)
        .filter_map(|&(at, _)| {
            let away = |index: &usize| (places[*index] / total - at).abs();
            let free = (1..chars.len()).filter(|&index| free[index]);
            free.min_by(|a, b| away(a).total_cmp(&away(b)))
        })
        .collect();
    free[chars.len()] = true;
    let cost = |from: usize, to: usize| {
        let missed = strong.iter().filter(|&&at| from < at && at < to).count() as f32 * MISSED;
        match (has(from, to), to - from) {
            (true, _) => Some(1.0 + missed),
            (false, 3..) if chars.len() > LONG_WORD => {
                Some(2.0 + (to - from) as f32 / 2.0 + missed)
            }
            _ => None,
        }
    };
    let mut best: Vec<Option<(f32, usize)>> = vec![None; chars.len() + 1];
    best[0] = Some((0.0, 0));
    for to in (1..=chars.len()).filter(|&to| free[to]) {
        best[to] = (0..to)
            .filter(|&from| from > 0 || to < chars.len())
            .filter_map(|from| Some((best[from]?.0 + cost(from, to)?, from)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut to = chars.len();
    let whole = match own {
        0 => 2.0 + to as f32 / 2.0,
        _ => 2.0,
    };
    let humps = chars
        .windows(2)
        .filter(|pair| pair[0].is_lowercase() && pair[1].is_uppercase());
    let humps = humps
        .count()
        .saturating_sub(usize::from(chars[0].is_uppercase()));
    let exact = if token.exact { 0.5 } else { 0.0 };
    let whole = whole + humps as f32 * 1.5 + exact;
    best[to].filter(|(cost, _)| *cost < whole + strong.len() as f32 * MISSED)?;
    let mut parts = Vec::new();
    while to > 0 {
        let from = best[to]?.1;
        parts.push(chars[from..to].iter().collect());
        to = from;
    }
    parts.reverse();
    Some(parts)
}

fn known_quote(drafts: &[Vec<Draft>], quote: &str) -> bool {
    let mut tokens = drafts.iter().flatten().flat_map(|draft| &draft.tokens);
    tokens.any(|token| token.text.contains(quote))
}

fn typographic(tokens: &mut [Token]) {
    for token in tokens.iter_mut().filter(|token| !token.exact) {
        let text = token.text.replace('\'', "’");
        let mut out = String::with_capacity(text.len());
        for (index, c) in text.char_indices() {
            let opens = text[..index].chars().all(|c| "([—–-“‘".contains(c));
            match c {
                '"' if opens => out.push('“'),
                '"' => out.push('”'),
                c => out.push(c),
            }
        }
        token.text = out;
    }
}

fn joined(tokens: Vec<Token>, known: &Known) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if let Some(last) = out.last_mut()
            && last.ends_row
            && let Some(stem) = last.text.strip_suffix(['-', '\u{ad}', '\u{2010}'])
            && stem.ends_with(char::is_alphabetic)
            && token.text.starts_with(char::is_alphabetic)
            && !AND.contains(&token.text.as_str())
        {
            let (left, right) = (bare(stem), bare(&token.text));
            let together = format!("{left}{right}");
            let compound = token.text.contains('-')
                || token.text.starts_with(char::is_uppercase)
                || (!known.contains_key(&together)
                    && (known.contains_key(&format!("{left}-{right}"))
                        || known.contains_key(&format!("{left}-"))
                        || (known.contains_key(left) && known.contains_key(right))));
            last.text = match compound {
                true => format!("{stem}-{}", token.text),
                false => format!("{stem}{}", token.text),
            };
            last.ends_row = token.ends_row;
            last.pages.extend(token.pages);
            last.sources.extend(token.sources);
            continue;
        }
        out.push(token);
    }
    out
}

fn inlines(tokens: &[Token]) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for token in tokens {
        out.extend(token.pages.iter().map(|&page| Inline::Page(page)));
        let space = if token.glued { "" } else { " " };
        match out.last_mut() {
            Some(Inline::Text(text, style)) if *style == token.style => {
                text.push_str(space);
                text.push_str(&token.text);
                continue;
            }
            Some(Inline::Text(text, style)) if *style == Style::default() => text.push_str(space),
            Some(_) => {
                out.push(Inline::Text(format!("{space}{}", token.text), token.style));
                continue;
            }
            None => {}
        }
        out.push(Inline::Text(token.text.clone(), token.style));
    }
    out
}

fn names(label: &Draft, text: &Draft) -> bool {
    let lone = label.label.is_some() && label.tokens.len() == 1;
    let term = label.shape == Shape::Bullet && label.text().ends_with(':');
    (lone || term)
        && text.label.is_none()
        && text.shape == Shape::Paragraph
        && !text.strip
        && text.boxed == label.boxed
}

fn continues(before: &Draft, after: &Draft) -> bool {
    let text = |draft: &Draft| draft.shape == Shape::Paragraph && draft.title.is_none();
    let (Some(last), Some(first)) = (before.tokens.last(), after.tokens.first()) else {
        return false;
    };
    let (a, b) = (before.size(), after.size());
    let listed = is_dot(last) && a.max(b) < a.min(b) * 1.3;
    if listed && text(before) && text(after) && after.label.is_none() && before.boxed == after.boxed
    {
        return true;
    }
    let headings = before.kind == Kind::Heading && after.kind == Kind::Heading;
    let open = !last.text.ends_with(|c: char| ".!?:…\"”’)".contains(c)) || last.text.is_empty();
    (text(before) || matches!(before.shape, Shape::Bullet | Shape::Numbered(_)))
        && text(after)
        && after.label.is_none()
        && before.boxed == after.boxed
        && !last.text.is_empty()
        && a.max(b) < a.min(b) * if headings { 1.6 } else { 1.3 }
        && open
        && first.text.starts_with(char::is_lowercase)
}

fn merged(sheets: Vec<Vec<Draft>>, offset: Option<i64>, known: &Known) -> Vec<Draft> {
    let page = |index: usize| {
        offset
            .and_then(|offset| usize::try_from(index as i64 + offset).ok())
            .filter(|&number| number > 0)
    };
    let aside = |draft: &Draft| draft.is_picture() || draft.kind == Kind::Note;
    let listed = |before: &Draft, after: &Draft| {
        before.shape == Shape::Code && after.shape == Shape::Code && before.boxed == after.boxed
    };
    let mut out: Vec<Draft> = Vec::new();
    let mut held: Vec<Draft> = Vec::new();
    for (index, drafts) in sheets.into_iter().enumerate() {
        held.extend(page(index).map(|number| Draft::new(Shape::Page(number), NOWHERE)));
        let mut opens = true;
        for mut draft in drafts {
            if aside(&draft) {
                held.push(draft);
                continue;
            }
            let opens = std::mem::take(&mut opens);
            let next = out.last().is_some_and(|last| !last.is_picture())
                && !held.iter().any(Draft::is_picture);
            let last = out.iter_mut().rfind(|draft| !aside(draft));
            if let Some(last) = last
                && (next && names(last, &draft)
                    || opens && listed(last, &draft)
                    || continues(last, &draft))
            {
                if draft.shape == Shape::Code {
                    draft.tokens[0].text.insert(0, '\n');
                }
                let pages = held.extract_if(.., |held| matches!(held.shape, Shape::Page(_)));
                let pages = pages.filter_map(|page| match page.shape {
                    Shape::Page(number) => Some(number),
                    _ => None,
                });
                draft.tokens[0].pages.extend(pages);
                if draft.kind != Kind::Heading {
                    last.kind = draft.kind;
                }
                last.rect = draft.rect;
                last.tokens.append(&mut draft.tokens);
                out.append(&mut held);
                continue;
            }
            out.append(&mut held);
            out.push(draft);
        }
    }
    out.append(&mut held);
    for draft in out.iter_mut().filter(|draft| draft.shape != Shape::Code) {
        let captions = draft.frames.iter_mut().map(|frame| &mut frame.caption);
        let cells = draft.cells.iter_mut().flatten();
        for tokens in std::iter::once(&mut draft.tokens)
            .chain(cells)
            .chain(captions)
        {
            *tokens = joined(std::mem::take(tokens), known);
        }
    }
    out
}

fn is_dot(token: &Token) -> bool {
    !token.text.is_empty() && token.text.chars().all(|c| DOTS.contains(c))
}

fn split_list(draft: Draft) -> Vec<Draft> {
    let from = usize::from(draft.label.is_some());
    let dots = draft
        .tokens
        .iter()
        .skip(from)
        .filter(|token| is_dot(token))
        .count();
    let strong = draft
        .tokens
        .iter()
        .any(|token| is_dot(token) && BULLETS.contains(&token.text));
    let one = draft.shape == Shape::Bullet || (strong && draft.tokens.len() > 8);
    let least = if one { 1 } else { 2 };
    if dots < least || !matches!(draft.shape, Shape::Paragraph | Shape::Bullet) {
        return vec![draft];
    }
    let mut parts: Vec<Draft> = Vec::new();
    for tokens in draft
        .tokens
        .split(is_dot)
        .filter(|tokens| !tokens.is_empty())
    {
        let first = parts.is_empty();
        let intro =
            first && (draft.label.is_some() || tokens[tokens.len() - 1].text.ends_with(':'));
        parts.push(Draft {
            tokens: tokens.to_vec(),
            label: draft.label.clone().filter(|_| first),
            shape: if intro {
                Shape::Paragraph
            } else {
                Shape::Bullet
            },
            ..draft.clone()
        });
    }
    parts
}

fn is_named(text: &str, title: &str) -> bool {
    let (text, title) = (key(text), key(title));
    let bare = |text: &str| text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (from, to) = (text.len() - bare(&text), title.len() - bare(&title));
    !text.is_empty()
        && (text == title || from.min(to) == 0 && text[from..] == title[to..])
        && title.len() > to
}

fn is_told(sheets: &[Vec<Draft>], marks: &[Mark]) -> bool {
    let mut told = 0;
    let mut sizes = Vec::new();
    for mark in marks {
        let title = key(&mark.title);
        let title = title.trim_start_matches(|c: char| c.is_ascii_digit());
        let near = sheets.iter().skip(mark.sheet).take(2);
        let text: String = near.flatten().map(|draft| key(&draft.text())).collect();
        told += usize::from(!title.is_empty() && text.contains(title));
        let mut drafts = sheets.iter().skip(mark.sheet).take(1).flatten();
        let named = drafts.find(|draft| is_named(&draft.text(), &mark.title));
        sizes.extend(named.map(Draft::size));
    }
    let flat = marks.iter().all(|mark| mark.level == 1);
    let (small, large) = sizes
        .iter()
        .fold((f32::MAX, 0.0), |(a, b), &size| (size.min(a), size.max(b)));
    told * 2 > marks.len() && !(flat && large > small * 1.15)
}

fn label(text: &str) -> Option<String> {
    let number = !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    match chapter(text) {
        Some((label, title)) => title.is_empty().then_some(label),
        None => number.then(|| text.to_string()),
    }
}

fn open_mark(drafts: &mut Vec<Draft>, title: &str, y: Option<f32>, level: u8) -> bool {
    let open = |draft: &Draft| {
        draft.title.is_none() && draft.shape == Shape::Paragraph && !draft.is_picture()
    };
    let found = (0..drafts.len()).filter_map(|index| {
        let tokens = &drafts.get(index).filter(|draft| open(draft))?.tokens;
        let ends = |&end: &usize| {
            (end == tokens.len() || tokens[end - 1].ends_row)
                && is_named(&words(&tokens[..end]), title)
        };
        if let Some(end) = (1..=tokens.len().min(HEADING_WORDS)).find(ends) {
            return Some((index, Some(end)));
        }
        let next = drafts.get(index + 1).filter(|next| open(next))?;
        let pair = format!("{} {}", words(tokens), next.text());
        is_named(&pair, title).then_some((index, None))
    });
    let away = |index: usize| y.map_or(0.0, |y| (drafts[index].rect.y0 - y).abs());
    let found = found.min_by(|a, b| away(a.0).total_cmp(&away(b.0)));
    let Some((mut index, end)) = found else {
        return false;
    };
    if let Some(end) = end.filter(|&end| end < drafts[index].tokens.len()) {
        let mut rest = drafts[index].clone();
        rest.tokens.drain(..end);
        drafts[index].tokens.truncate(end);
        drafts.insert(index + 1, rest);
    }
    let above = index.checked_sub(1).filter(|&above| {
        end.is_some() && open(&drafts[above]) && label(&drafts[above].text()).is_some()
    });
    index = above.unwrap_or(index);
    let mut named = None;
    if end.is_none() || above.is_some() {
        let mut next = drafts.remove(index + 1);
        named = label(&drafts[index].text()).map(|label| (label, next.text()));
        drafts[index].from.extend(next.from);
        drafts[index].tokens.append(&mut next.tokens);
    }
    let draft = &mut drafts[index];
    let whole = || chapter(&draft.text()).filter(|(_, title)| !title.is_empty());
    if let Some((label, title)) = named.or_else(whole) {
        draft.from = draft.sources();
        draft.title = Some((Some(label), title));
        draft.label = None;
        draft.tokens.clear();
    }
    draft.kind = Kind::Heading;
    draft.shape = Shape::Heading(level);
    true
}

fn open_marks(
    sheets: &mut [Vec<Draft>],
    marks: &[Mark],
    heights: &[f32],
    skip: &Range<usize>,
    size: f32,
) -> u8 {
    let steps: BTreeSet<u8> = marks.iter().map(|mark| mark.level).collect();
    let mut deepest = 1;
    for mark in marks.iter().filter(|mark| !skip.contains(&mark.sheet)) {
        let level = steps.range(..=mark.level).count().min(4) as u8;
        let y = mark.height.map(|height| height * heights[mark.sheet]);
        let near = [(mark.sheet, y), (mark.sheet + 1, Some(0.0))];
        let found = near.into_iter().any(|(at, y)| {
            let drafts = sheets.get_mut(at);
            drafts.is_some_and(|drafts| open_mark(drafts, &mark.title, y, level))
        });
        if found {
            deepest = deepest.max(level);
            continue;
        }
        let drafts = &mut sheets[mark.sheet];
        let first = drafts.iter_mut().find(|draft| !draft.is_picture());
        if level > 1 || mark.sheet == 0 {
            continue;
        } else if let Some(first) = first.filter(|first| is_heading(first)) {
            first.shape = Shape::Heading(1);
        } else if is_sparse(drafts) {
            let entry = Entry::new(&mark.title, level);
            open_chapter(sheets, &entry, Some(mark.sheet), mark.sheet, size);
        }
    }
    deepest
}

fn is_sparse(drafts: &[Draft]) -> bool {
    drafts.iter().map(|draft| draft.text().len()).sum::<usize>() < 300
}

fn open_chapters(sheets: &mut [Vec<Draft>], contents: &Contents, offset: Option<i64>, size: f32) {
    let after = contents.sheets.end;
    for entry in &contents.entries {
        let paged = entry
            .page
            .zip(offset)
            .and_then(|(page, offset)| usize::try_from(i64::from(page) - offset).ok())
            .filter(|&index| index >= after && index < sheets.len());
        open_chapter(sheets, entry, paged, after, size);
    }
}

fn open_chapter(
    sheets: &mut [Vec<Draft>],
    entry: &Entry,
    paged: Option<usize>,
    after: usize,
    size: f32,
) {
    let title = key(&entry.title);
    let whole = key(&format!(
        "{}{}",
        entry.label.as_deref().unwrap_or(""),
        entry.title
    ));
    let same = |draft: &Draft| {
        let text = key(&draft.text());
        draft.title.is_none() && !text.is_empty() && (text == title || text == whole)
    };
    let part = |draft: &Draft, sparse: bool| {
        let text = key(&draft.text());
        let garbled = draft.size() > size * DISPLAY || draft.confidence < UNSURE;
        draft.title.is_none()
            && draft.label.is_none()
            && draft.shape == Shape::Paragraph
            && (same(draft)
                || (draft.kind == Kind::Heading && text.len() > 3 && whole.contains(&text))
                || (sparse && (garbled || (!text.is_empty() && whole.contains(&text)))))
    };
    let names = |drafts: &Vec<Draft>| {
        let sparse = is_sparse(drafts);
        drafts.iter().position(|draft| part(draft, sparse))
    };
    let (sheet, opener) = match paged {
        Some(index) => {
            let near = index..(index + 2).min(sheets.len());
            let exact = near.clone().find(|&at| sheets[at].iter().any(same));
            let opener = exact.or_else(|| near.clone().find(|&at| names(&sheets[at]).is_some()));
            let empty = sheets[index].iter().all(Draft::is_picture);
            (opener.filter(|_| !empty).unwrap_or(index), opener)
        }
        None => {
            let named = |sheet: &Vec<Draft>| {
                sheet
                    .iter()
                    .any(|draft| draft.kind == Kind::Heading && same(draft))
            };
            match (after..sheets.len()).find(|&index| named(&sheets[index])) {
                Some(index) => (index, Some(index)),
                None => return,
            }
        }
    };
    let mut at = 0;
    let mut from = Vec::new();
    let mut rect = sheets[sheet].first().map(|draft| draft.rect);
    if let Some(opener) = opener {
        let few = is_sparse(&sheets[opener]);
        if opener == sheet {
            at = names(&sheets[opener]).unwrap_or(0);
            rect = sheets[opener].get(at).map(|draft| draft.rect);
        }
        for draft in sheets[opener].extract_if(.., |draft| part(draft, few)) {
            from.extend(draft.sources());
        }
        if few {
            at = 0;
            for draft in &mut sheets[opener] {
                draft.kind = Kind::Text;
            }
        }
    }
    let rect = rect.unwrap_or(NOWHERE);
    let heading = Draft {
        kind: Kind::Heading,
        title: Some((entry.label.clone(), entry.title.clone())),
        origin: from.is_empty().then_some((sheet, NOWHERE)),
        from,
        ..Draft::new(Shape::Heading(entry.level), rect)
    };
    let at = at.min(sheets[sheet].len());
    sheets[sheet].insert(at, heading);
}

fn is_heading(draft: &Draft) -> bool {
    let text = draft.text();
    draft.kind == Kind::Heading
        && draft.shape == Shape::Paragraph
        && draft.label.is_none()
        && !draft.boxed
        && draft.tokens.len() <= HEADING_WORDS
        && text.chars().filter(|c| c.is_alphabetic()).count() > 1
        && !text.starts_with(char::is_lowercase)
        && !text
            .trim_end_matches(['"', '”', '’', '\'', ')'])
            .ends_with(['.', ',', ';', ':', '-'])
        && !SENTENCES.is_match(&text)
}

fn open_bands(drafts: &mut [Draft], size: f32) {
    for index in 0..drafts.len() {
        let draft = &drafts[index];
        let text = draft.text();
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        let near = [index.checked_sub(1), Some(index + 1)];
        let lone = !near
            .into_iter()
            .flatten()
            .any(|at| drafts.get(at).is_some_and(|other| other.boxed));
        if draft.boxed
            && lone
            && draft.shape == Shape::Paragraph
            && draft.label.is_none()
            && !draft.kind.is_picture()
            && draft.tokens.len() <= BAND_WORDS
            && letters > 2
            && draft.size() < size * LARGE
            && !text.contains(char::is_lowercase)
        {
            drafts[index].boxed = false;
            drafts[index].kind = Kind::Heading;
        }
    }
}

fn set_headings(drafts: &mut Vec<Draft>, named: Option<u8>, size: f32) {
    open_bands(drafts, size);
    let mut index = 0;
    while index < drafts.len() {
        if is_heading(&drafts[index])
            && let Some((label, mut title)) = chapter(&drafts[index].text())
        {
            if title.is_empty()
                && drafts.get(index + 1).is_some_and(is_heading)
                && chapter(&drafts[index + 1].text()).is_none()
            {
                let next = drafts.remove(index + 1);
                title = next.text();
                drafts[index].from.extend(next.sources());
            }
            drafts[index].from = drafts[index].sources();
            drafts[index].title = Some((Some(label), title));
            drafts[index].tokens.clear();
            drafts[index].shape = Shape::Heading(1);
        }
        index += 1;
    }
    index = 1;
    while index < drafts.len() {
        let (before, after) = (&drafts[index - 1], &drafts[index]);
        let (a, b) = (before.size(), after.size());
        if is_heading(before)
            && is_heading(after)
            && a.max(b) < a.min(b) * 1.2
            && before.rect.shares_column(&after.rect)
            && (0.0..a * 1.2).contains(&(after.rect.y0 - before.rect.y1 + a * 0.3))
        {
            let mut after = drafts.remove(index);
            let before = &mut drafts[index - 1];
            before.rect = before.rect.union(&after.rect);
            before.tokens.append(&mut after.tokens);
        } else {
            index += 1;
        }
    }
    let base = match named.is_some() || drafts.iter().any(|d| d.shape == Shape::Heading(1)) {
        true => usize::from(named.unwrap_or(1)) + 1,
        false => 1,
    };
    let mut sizes: Vec<f32> = drafts
        .iter()
        .filter(|draft| is_heading(draft))
        .map(Draft::size)
        .collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    let mut steps: Vec<(f32, usize)> = Vec::new();
    for size in sizes {
        match steps.last_mut() {
            Some((top, count)) if size * 1.15 > *top => *count += 1,
            _ => steps.push((size, 1)),
        }
    }
    let common: Vec<f32> = steps
        .iter()
        .filter(|step| step.1 > 1)
        .map(|step| step.0)
        .collect();
    for draft in drafts.iter_mut().filter(|draft| is_heading(draft)) {
        let size = draft.size();
        let above = common.iter().filter(|&&top| top > size * 1.15).count();
        draft.shape = Shape::Heading((base + above).min(4) as u8);
    }
}

fn figure(frame: &Frame) -> Figure {
    Figure {
        picture: frame.picture,
        width: frame.width,
        alt: frame.alt.join(", "),
        caption: inlines(&frame.caption),
    }
}

fn lines(text: Vec<Inline>) -> Vec<Inline> {
    let mut out = Vec::new();
    for inline in text {
        let Inline::Text(text, style) = inline else {
            out.push(inline);
            continue;
        };
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                out.push(Inline::Break);
            }
            if !line.is_empty() {
                let style = Style {
                    code: false,
                    ..style
                };
                out.push(Inline::Text(line.to_string(), style));
            }
        }
    }
    out
}

fn block(draft: Draft, size: f32, sources: &[Source], sides: &[(f32, f32)]) -> Block {
    let origins = origins(&draft.sources(), draft.origin, sources, sides);
    let mut tokens = draft.tokens.as_slice();
    let mut text = Vec::new();
    let mut id = None;
    if let Some(label) = &draft.label {
        let style = Style {
            bold: label.bold,
            ..tokens[0].style
        };
        text.push(Inline::Text(label.text(), style));
        id = Some(label.id());
        tokens = &tokens[1..];
    }
    if let Some((label, title)) = &draft.title {
        let parts: Vec<&str> = label
            .iter()
            .map(String::as_str)
            .chain([title.as_str()])
            .collect();
        for part in parts.into_iter().filter(|part| !part.is_empty()) {
            if !text.is_empty() {
                text.push(Inline::Break);
            }
            text.push(Inline::Text(part.to_string(), Style::default()));
        }
    }
    let heading = matches!(draft.shape, Shape::Heading(_));
    let own = middle(tokens.iter().map(|t| t.size).filter(|&s| s > 0.0).collect());
    let mut rest = inlines(tokens);
    let code = draft.shape == Shape::Code;
    if code {
        rest = lines(rest);
    }
    if heading {
        for inline in &mut rest {
            if let Inline::Text(_, style) = inline {
                *style = Style::default();
            }
        }
    }
    if draft.label.is_some()
        && let Some(Inline::Text(first, _)) = rest.first_mut()
    {
        first.insert(0, ' ');
    }
    text.extend(rest);
    let shape = match draft.shape {
        Shape::Table { header, .. } => Shape::Table {
            rows: draft
                .cells
                .iter()
                .map(|row| row.iter().map(|cell| inlines(cell)).collect())
                .collect(),
            header,
        },
        Shape::Pictures(_) => Shape::Pictures(draft.frames.iter().map(figure).collect()),
        shape => shape,
    };
    Block {
        shape,
        text,
        large: !heading && !code && own > size * LARGE,
        boxed: draft.boxed,
        id,
        origins,
    }
}

fn foreign(scans: &mut [Scan]) {
    let odd = |c: char| matches!(u32::from(c), 0x3000..=0x9fff | 0xac00..=0xd7af | 0xff00..=0xffef);
    let letters = |scan: &Scan, wanted: &dyn Fn(char) -> bool| {
        let texts = scan.lines.iter().flat_map(|line| &line.words);
        texts
            .flat_map(|word| word.text.chars())
            .filter(|&c| wanted(c))
            .count()
    };
    let strange: usize = scans.iter().map(|scan| letters(scan, &odd)).sum();
    let all: usize = scans
        .iter()
        .map(|scan| letters(scan, &char::is_alphabetic))
        .sum();
    if strange * 50 < all {
        for scan in scans {
            scan.lines.retain(|line| {
                let odd = |word: &Word| word.face.is_none() && word.text.contains(odd);
                !line.words.iter().any(odd)
            });
        }
    }
}

fn numbered(scans: &mut [Scan]) -> Vec<Source> {
    let mut sources = Vec::new();
    for (page, scan) in scans.iter_mut().enumerate() {
        for line in &mut scan.lines {
            let source = Source {
                page,
                rect: line.rect,
                text: line_text(&line.words),
                confidence: line.confidence,
            };
            for word in &mut line.words {
                word.source = sources.len();
            }
            sources.push(source);
        }
    }
    sources
}

fn typewritten(scans: &mut [Scan]) {
    let words = scans.iter_mut().flat_map(|scan| &mut scan.lines);
    let mut faces: Vec<(&mut Face, usize)> = words
        .flat_map(|line| &mut line.words)
        .filter_map(|word| Some((word.face.as_mut()?, word.text.len())))
        .collect();
    let all: usize = faces.iter().map(|(_, count)| count).sum();
    let mono = faces.iter().filter(|(face, _)| face.mono);
    if mono.map(|(_, count)| count).sum::<usize>() * 2 > all {
        faces.iter_mut().for_each(|(face, _)| face.mono = false);
    }
}

pub(crate) fn book(mut scans: Vec<Scan>, marks: &[Mark]) -> Book {
    foreign(&mut scans);
    typewritten(&mut scans);
    let sources = numbered(&mut scans);
    let sides: Vec<(f32, f32)> = scans.iter().map(|scan| (scan.width, scan.height)).collect();
    let mut unread: Vec<Vec<Rect>> = Vec::new();
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut heights = Vec::new();
    let mut pictures: Vec<Picture> = Vec::new();
    let light = scans.iter().map(|scan| scan.paper).filter(|&p| is_light(p));
    let light: Vec<[u8; 3]> = light.collect();
    let white = [0, 1, 2].map(|at| match light.is_empty() {
        true => 255,
        false => middle(light.iter().map(|paper| f32::from(paper[at])).collect()) as u8,
    });
    for (page, mut scan) in scans.into_iter().enumerate() {
        heights.push(scan.height);
        let first = pictures.len();
        pictures.append(&mut scan.pictures);
        unread.push(std::mem::take(&mut scan.unread));
        sheets.push(Sheet {
            page,
            pictures: (first..pictures.len()).collect(),
            paper: scan.paper,
            skew: scan.skew,
            width: scan.width,
            pieces: pieces(scan),
        });
    }
    let hidden = hidden(&sheets, &pictures);
    for picture in &mut pictures {
        picture.white = picture.white.or(Some(white));
    }
    let numbers: Vec<Option<u32>> = sheets
        .iter()
        .zip(&heights)
        .map(|(sheet, height)| {
            let read = |piece: &Piece| row_text(&piece.rows[0]).trim().parse().ok();
            let named = sheet.pieces.iter().filter(|p| p.kind == Kind::Number);
            let edge = sheet.pieces.iter().filter(|p| at_edge(p, *height));
            named.chain(edge).find_map(read)
        })
        .collect();
    let offset = offset(&numbers);
    for ((page, sheet), height) in sheets.iter_mut().enumerate().zip(&heights) {
        let number = offset.map(|offset| (page as i64 + offset).to_string());
        for piece in &mut sheet.pieces {
            if at_edge(piece, *height) && Some(row_text(&piece.rows[0])) == number {
                piece.kind = Kind::Number;
            }
        }
    }
    let last = sheets.len() as i64 + offset.unwrap_or(0);
    let all: Vec<Vec<Piece>> = sheets.iter().map(|sheet| sheet.pieces.clone()).collect();
    let mut furniture = Furniture::find(&all, &heights);
    let contents = contents::find(&all, last.max(0) as u32, &furniture.names);
    if let Some(contents) = &contents {
        furniture.add(contents);
    }
    for (sheet, height) in sheets.iter_mut().zip(&heights) {
        let numbers = sheet
            .pieces
            .iter()
            .filter(|piece| piece.kind == Kind::Number);
        let folios: Vec<Rect> = numbers.map(|piece| piece.rect).collect();
        sheet
            .pieces
            .retain(|piece| !furniture.holds(piece, *height, &folios));
    }
    if let Some(contents) = &contents {
        for index in contents.sheets.clone() {
            sheets[index].pieces.clear();
            unread[index].clear();
        }
    }
    let fonts = Fonts::new(sheets.iter().flat_map(|sheet| &sheet.pieces));
    let lead = lead(&sheets, fonts.size);
    let mut drafts: Vec<Vec<Draft>> = sheets
        .iter()
        .map(|sheet| drafts(sheet, &fonts, lead))
        .collect();
    let known = vocabulary(&drafts);
    let curly = |quote: &str| known_quote(&drafts, quote);
    let typeset = curly("“") && !curly("„") && !curly("«");
    let words = |draft: &&mut Draft| draft.shape != Shape::Code;
    for draft in drafts.iter_mut().flatten().filter(words) {
        for tokens in std::iter::once(&mut draft.tokens).chain(draft.cells.iter_mut().flatten()) {
            *tokens = unglued(std::mem::take(tokens), &known);
            if typeset {
                typographic(tokens);
            }
        }
    }
    let series = Series::find(drafts.iter().flatten().map(|draft| draft.tokens.as_slice()));
    drafts = drafts
        .into_iter()
        .zip(&sheets)
        .map(|(drafts, sheet)| {
            let (text, shown) = framed(
                labelled(rejoined(drafts), &series),
                sheet,
                &pictures,
                &hidden,
            );
            hung(sorted(text), shown, sheet)
        })
        .collect();
    let frames = drafts
        .iter_mut()
        .flatten()
        .flat_map(|draft| &mut draft.frames);
    agreed(&mut frames.map(|frame| &mut frame.caption).collect::<Vec<_>>());
    let mut labels: Vec<&mut Label> = drafts
        .iter_mut()
        .flatten()
        .filter_map(|draft| draft.label.as_mut())
        .collect();
    mend(&mut labels);
    if let Some(contents) = &contents {
        for draft in drafts[..contents.sheets.start].iter_mut().flatten() {
            draft.kind = Kind::Text;
        }
    }
    let read = contents
        .as_ref()
        .map_or(0..0, |contents| contents.sheets.clone());
    let named = match (&contents, is_told(&drafts, marks)) {
        (_, true) => Some(open_marks(&mut drafts, marks, &heights, &read, fonts.size)),
        (Some(contents), false) => {
            open_chapters(&mut drafts, contents, offset, fonts.size);
            Some(1)
        }
        (None, false) => None,
    };
    let mut whole: Vec<Draft> = Vec::new();
    for draft in merged(drafts, offset, &known) {
        let dotted = draft.label.is_none() && draft.shape == Shape::Paragraph;
        let mut parts = split_list(draft);
        if dotted
            && parts.len() > 1
            && let Some(last) = whole.last_mut()
            && last.shape == Shape::Bullet
            && last.boxed == parts[0].boxed
        {
            last.tokens.append(&mut parts.remove(0).tokens);
        }
        whole.extend(parts);
    }
    set_headings(&mut whole, named, fonts.size);
    if let Some(cover) = unread.first_mut() {
        cover.clear();
    }
    let read = whole.iter().map(|draft| draft.read().collect::<Vec<_>>());
    let spots = spots(read, &sources, &unread, &sides);
    let mut blocks: Vec<Block> = whole
        .into_iter()
        .map(|draft| block(draft, fonts.size, &sources, &sides))
        .collect();
    let mut taken = HashSet::new();
    for block in &mut blocks {
        block.id = block.id.take().filter(|id| taken.insert(id.clone()));
    }
    Book {
        blocks,
        pictures,
        colors: fonts.colors,
        listed: contents.is_some(),
        pages: sides.len(),
        spots,
    }
}
