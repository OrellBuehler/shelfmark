use std::collections::HashMap;

const NOISE: f32 = 0.3;
const PICTURE_TEXT: f32 = 0.9;
const RUNNING_PAGES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x0: f32,
    pub(crate) y0: f32,
    pub(crate) x1: f32,
    pub(crate) y1: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Heading,
    Text,
    Running,
    Number,
    Picture,
}

#[derive(Clone, Debug)]
pub(crate) struct Area {
    pub(crate) rect: Rect,
    pub(crate) kind: Kind,
    pub(crate) ordered: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub(crate) rect: Rect,
    pub(crate) text: String,
    pub(crate) confidence: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Scan {
    pub(crate) areas: Vec<Area>,
    pub(crate) lines: Vec<Line>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Block {
    pub(crate) heading: bool,
    pub(crate) text: String,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Page {
    pub(crate) number: Option<usize>,
    pub(crate) blocks: Vec<Block>,
}

impl Rect {
    fn center(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    fn contains(&self, (x, y): (f32, f32)) -> bool {
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }

    fn size(&self) -> f32 {
        (self.x1 - self.x0) * (self.y1 - self.y0)
    }

    fn shares_column(&self, other: &Rect) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1
    }
}

fn place(reading: &mut Vec<(Area, Vec<Line>)>, item: (Area, Vec<Line>)) {
    let rect = item.0.rect;
    let above = reading
        .iter()
        .enumerate()
        .filter(|(_, (area, _))| area.rect.y0 <= rect.y0 && area.rect.shares_column(&rect))
        .max_by(|(_, (a, _)), (_, (b, _))| a.rect.y0.total_cmp(&b.rect.y0))
        .map(|(index, _)| index + 1);
    let below = || reading.iter().position(|(area, _)| area.rect.y0 > rect.y0);
    let at = above.or_else(below).unwrap_or(reading.len());
    reading.insert(at, item);
}

fn reading_order(scan: Scan) -> Vec<(Area, Vec<Line>)> {
    let mut areas: Vec<(Area, Vec<Line>)> = scan
        .areas
        .into_iter()
        .map(|area| (area, Vec::new()))
        .collect();
    let mut loose = Vec::new();
    for line in scan.lines {
        let center = line.rect.center();
        let home = areas
            .iter_mut()
            .filter(|(area, _)| area.rect.contains(center))
            .min_by(|(a, _), (b, _)| {
                let picture = |area: &Area| area.kind == Kind::Picture;
                picture(a)
                    .cmp(&picture(b))
                    .then(a.rect.size().total_cmp(&b.rect.size()))
            });
        match home {
            Some((area, lines)) => {
                let least = match area.kind {
                    Kind::Picture => PICTURE_TEXT,
                    _ => NOISE,
                };
                if line.confidence >= least {
                    lines.push(line);
                }
            }
            None if line.confidence >= NOISE => {
                let area = Area {
                    rect: line.rect,
                    kind: Kind::Text,
                    ordered: false,
                };
                loose.push((area, vec![line]));
            }
            None => {}
        }
    }
    let (mut reading, mut rest): (Vec<_>, Vec<_>) =
        areas.into_iter().partition(|(area, _)| area.ordered);
    rest.append(&mut loose);
    rest.sort_by(|(a, _), (b, _)| a.rect.y0.total_cmp(&b.rect.y0));
    for item in rest {
        place(&mut reading, item);
    }
    reading
}

fn rows(mut lines: Vec<Line>) -> Vec<String> {
    lines.sort_by(|a, b| a.rect.center().1.total_cmp(&b.rect.center().1));
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        match rows.last_mut() {
            Some(row) if row[0].rect.y1 > line.rect.center().1 => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
            let texts: Vec<String> = row.into_iter().map(|line| line.text).collect();
            texts.join(" ")
        })
        .collect()
}

fn join(rows: &[String]) -> String {
    let mut text = String::new();
    for row in rows {
        let hyphenated = text
            .strip_suffix(['-', '\u{ad}', '\u{2010}'])
            .is_some_and(|stem| stem.ends_with(char::is_alphabetic));
        let compound = row.split(' ').next().is_some_and(|word| word.contains('-'));
        if hyphenated && !compound && row.starts_with(char::is_lowercase) {
            text.pop();
        } else if !text.is_empty() && !hyphenated {
            text.push(' ');
        }
        text.push_str(row);
    }
    text
}

fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn offset(numbers: &[Option<usize>]) -> Option<usize> {
    let mut votes: HashMap<usize, usize> = HashMap::new();
    for (index, number) in numbers.iter().enumerate() {
        if let Some(offset) = number.and_then(|number| (index + 1).checked_sub(number)) {
            *votes.entry(offset).or_default() += 1;
        }
    }
    let (offset, count) = votes
        .into_iter()
        .max_by_key(|&(offset, count)| (count, offset))?;
    (count > 1 && count * 2 > numbers.iter().flatten().count()).then_some(offset)
}

pub(crate) fn pages(scans: Vec<Scan>) -> Vec<Page> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut numbers = Vec::new();
    let mut texts = Vec::new();
    for scan in scans {
        let blocks: Vec<(Kind, String)> = reading_order(scan)
            .into_iter()
            .map(|(area, lines)| (area.kind, join(&rows(lines))))
            .filter(|(_, text)| !text.is_empty())
            .collect();
        numbers.push(
            blocks
                .iter()
                .filter(|(kind, _)| *kind == Kind::Number)
                .find_map(|(_, text)| text.trim().parse().ok()),
        );
        for (_, text) in blocks.iter().filter(|(kind, _)| *kind == Kind::Running) {
            *seen.entry(key(text)).or_default() += 1;
        }
        texts.push(blocks);
    }
    let offset = offset(&numbers);
    texts
        .into_iter()
        .enumerate()
        .map(|(index, blocks)| Page {
            number: offset
                .and_then(|offset| (index + 1).checked_sub(offset))
                .filter(|&number| number > 0),
            blocks: blocks
                .into_iter()
                .filter(|(kind, text)| match kind {
                    Kind::Number => false,
                    Kind::Running => seen[&key(text)] < RUNNING_PAGES,
                    _ => true,
                })
                .map(|(kind, text)| Block {
                    heading: kind == Kind::Heading,
                    text,
                })
                .collect(),
        })
        .collect()
}
