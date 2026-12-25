use crate::look::Word;
use crate::pictures::Picture;

const NOISE: f32 = 0.5;
const PICTURE_TEXT: f32 = 0.9;
const RUNNING_TEXT: f32 = 0.8;
const READ_LINES: usize = 3;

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
    Table,
    Running,
    Number,
    Picture,
    Chart,
    Caption,
    Note,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Place {
    #[default]
    Text,
    Inside(usize),
    Caption(usize),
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
    pub(crate) words: Vec<Word>,
    pub(crate) paper: [u8; 3],
    pub(crate) confidence: f32,
    pub(crate) place: Place,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Scan {
    pub(crate) areas: Vec<Area>,
    pub(crate) lines: Vec<Line>,
    pub(crate) pictures: Vec<Picture>,
    pub(crate) unread: Vec<Rect>,
    pub(crate) paper: [u8; 3],
    pub(crate) skew: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub(crate) rect: Rect,
    pub(crate) words: Vec<Word>,
    pub(crate) paper: [u8; 3],
    pub(crate) confidence: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub(crate) kind: Kind,
    pub(crate) rect: Rect,
    pub(crate) rows: Vec<Row>,
    pub(crate) place: Place,
}

impl Kind {
    pub(crate) fn is_picture(self) -> bool {
        matches!(self, Kind::Picture | Kind::Chart)
    }
}

impl Rect {
    pub(crate) fn center(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    pub(crate) fn contains(&self, (x, y): (f32, f32)) -> bool {
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }

    fn size(&self) -> f32 {
        (self.x1 - self.x0) * (self.y1 - self.y0)
    }

    pub(crate) fn union(&self, other: &Rect) -> Rect {
        Rect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub(crate) fn shares_column(&self, other: &Rect) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1
    }
}

pub(crate) fn stitched(mut lines: Vec<(Rect, String, f32)>) -> Vec<(Rect, String, f32)> {
    let mut index = 0;
    while index < lines.len() {
        let (rect, text, _) = &lines[index];
        let height = rect.y1 - rect.y0;
        let shared = |next: &str| {
            let ends = next.char_indices().map(|(at, c)| at + c.len_utf8()).skip(1);
            ends.filter(|&end| text.ends_with(&next[..end])).last()
        };
        let rest = lines.iter().enumerate().find_map(|(at, (other, next, _))| {
            let level = (other.center().1 - rect.center().1).abs() < height * 0.3;
            let over = other.x0 > rect.x0 && other.x0 < rect.x1 && other.x1 > rect.x1;
            (level && over).then(|| Some((at, shared(next)?)))?
        });
        match rest {
            Some((at, end)) => {
                let (other, next, confidence) = lines[at].clone();
                let line = &mut lines[index];
                line.0 = line.0.union(&other);
                line.1.push_str(&next[end..]);
                line.2 = line.2.min(confidence);
                lines.remove(at);
                index -= usize::from(at < index);
            }
            None => index += 1,
        }
    }
    lines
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

fn stack(loose: &mut Vec<(Area, Vec<Line>)>, line: Line) {
    let height = line.rect.y1 - line.rect.y0;
    let below = |area: &Area, lines: &[Line]| {
        let last = &lines[lines.len() - 1].rect;
        let gap = line.rect.y0 - last.y1;
        let other = last.y1 - last.y0;
        area.rect.shares_column(&line.rect)
            && lines[0].place == line.place
            && gap.abs() < height.min(other) * 0.5
            && height.max(other) < height.min(other) * 1.5
    };
    match loose.iter_mut().find(|(area, lines)| below(area, lines)) {
        Some((area, lines)) => {
            area.rect = area.rect.union(&line.rect);
            lines.push(line);
        }
        None => {
            let area = Area {
                rect: line.rect,
                kind: Kind::Text,
                ordered: false,
            };
            loose.push((area, vec![line]));
        }
    }
}

fn plain(area: Area) -> Area {
    match area.kind {
        Kind::Caption => Area {
            kind: Kind::Text,
            ..area
        },
        _ => area,
    }
}

fn reading_order(scan: Scan) -> Vec<(Area, Vec<Line>)> {
    let mut areas: Vec<(Area, Vec<Line>)> = scan
        .areas
        .into_iter()
        .map(|area| (plain(area), Vec::new()))
        .collect();
    let mut loose = Vec::new();
    let mut shown = Vec::new();
    let mut placed: Vec<(Rect, (Area, Vec<Line>))> = Vec::new();
    for line in scan.lines {
        let center = line.rect.center();
        let home = areas
            .iter_mut()
            .filter(|(area, _)| area.rect.contains(center))
            .min_by(|(a, _), (b, _)| {
                let picture = |area: &Area| area.kind.is_picture();
                picture(a)
                    .cmp(&picture(b))
                    .then(a.rect.size().total_cmp(&b.rect.size()))
            });
        match home {
            Some((area, lines)) => {
                let least = match area.kind {
                    Kind::Picture | Kind::Chart => PICTURE_TEXT,
                    Kind::Running => RUNNING_TEXT,
                    _ => NOISE,
                };
                if line.confidence < least {
                    continue;
                }
                if line.place == Place::Text {
                    lines.push(line);
                    continue;
                }
                if area.kind.is_picture() {
                    stack(&mut shown, line);
                    continue;
                }
                let same = |(home, (_, lines)): &&mut (Rect, (Area, Vec<Line>))| {
                    *home == area.rect && lines[0].place == line.place
                };
                match placed.iter_mut().find(same) {
                    Some((_, (area, lines))) => {
                        area.rect = area.rect.union(&line.rect);
                        lines.push(line);
                    }
                    None => {
                        let part = Area {
                            rect: line.rect,
                            kind: area.kind,
                            ordered: false,
                        };
                        placed.push((area.rect, (part, vec![line])));
                    }
                }
            }
            None if line.confidence >= NOISE => stack(&mut loose, line),
            None => {}
        }
    }
    let (mut reading, mut rest): (Vec<_>, Vec<_>) =
        areas.into_iter().partition(|(area, _)| area.ordered);
    rest.append(&mut loose);
    for (area, lines) in &mut shown {
        let words = lines.iter().map(|line| line.words.len()).sum::<usize>();
        if lines.len() < READ_LINES || words < lines.len() * 2 {
            area.kind = Kind::Picture;
        }
    }
    rest.append(&mut shown);
    rest.extend(placed.into_iter().map(|(_, item)| item));
    rest.sort_by(|(a, _), (b, _)| a.rect.y0.total_cmp(&b.rect.y0));
    for item in rest {
        place(&mut reading, item);
    }
    reading
}

fn rows(mut lines: Vec<Line>, apart: bool) -> Vec<Row> {
    lines.sort_by(|a, b| a.rect.center().1.total_cmp(&b.rect.center().1));
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        match rows.last_mut() {
            Some(row) if !apart && row[0].rect.y1 > line.rect.center().1 => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
            let first = &row[0];
            let (paper, rect) = (first.paper, first.rect);
            Row {
                confidence: row.iter().map(|line| line.confidence).fold(1.0, f32::min),
                rect: row.iter().fold(rect, |all, line| all.union(&line.rect)),
                words: row.into_iter().flat_map(|line| line.words).collect(),
                paper,
            }
        })
        .collect()
}

fn fit(rows: &mut [Row]) {
    let centers: Vec<f32> = rows.iter().map(|row| row.rect.center().1).collect();
    for (index, row) in rows.iter_mut().enumerate() {
        let near = [index.checked_sub(1), Some(index + 1)];
        let step = near
            .into_iter()
            .flatten()
            .filter_map(|other| Some((centers.get(other)? - centers[index]).abs()))
            .fold(f32::MAX, f32::min);
        let close = |word: &&mut Word| word.face.is_none() && word.size > step;
        for word in row.words.iter_mut().filter(close) {
            word.weight *= word.size / step;
            word.size = step;
        }
    }
}

fn bind(mut pieces: Vec<Piece>) -> Vec<Piece> {
    let mut index = 0;
    while index < pieces.len() {
        let title = &pieces[index];
        let row = title.rows[0].rect;
        let height = row.y1 - row.y0;
        let under = |piece: &Piece| {
            let first = piece.rows[0].rect;
            piece.kind == Kind::Text
                && piece.place == Place::Text
                && (first.x0 - row.x0).abs() < height * 1.5
                && (-0.5..1.0).contains(&((first.y0 - row.y1) / height))
        };
        let beside = |piece: &Piece| !piece.rect.shares_column(&title.rect);
        let found = pieces[index + 1..].iter().position(under);
        if title.rows.len() == 1
            && title.place == Place::Text
            && let Some(ahead) = found.filter(|&ahead| ahead > 0)
            && pieces[index + 1..=index + ahead].iter().all(beside)
        {
            let piece = pieces.remove(index + 1 + ahead);
            pieces.insert(index + 1, piece);
        }
        index += 1;
    }
    pieces
}

pub(crate) fn pieces(scan: Scan) -> Vec<Piece> {
    let pieces = reading_order(scan)
        .into_iter()
        .filter(|(_, lines)| !lines.is_empty())
        .map(|(area, lines)| {
            let place = lines[0].place;
            let mut rows = rows(lines, area.kind == Kind::Table);
            if area.kind != Kind::Table {
                fit(&mut rows);
            }
            Piece {
                kind: area.kind,
                rect: area.rect,
                rows,
                place,
            }
        });
    bind(pieces.collect())
}
