use crate::look::Word;
use crate::text::Piece;

pub(crate) struct Grid<'a> {
    pub(crate) rows: Vec<Vec<Vec<&'a [Word]>>>,
    pub(crate) header: bool,
}

struct Part<'a> {
    top: f32,
    bottom: f32,
    column: usize,
    words: &'a [Word],
}

fn borders(piece: &Piece, size: f32) -> Vec<f32> {
    let words: Vec<(f32, f32)> = piece
        .rows
        .iter()
        .flat_map(|row| &row.words)
        .map(|word| (word.x0, word.x1))
        .collect();
    let crossing = piece.rows.len() / 20;
    let first = words.iter().map(|w| w.0).fold(f32::MAX, f32::min);
    let last = words.iter().map(|w| w.1).fold(0.0, f32::max);
    let mut borders = Vec::new();
    let mut free = 0.0;
    let mut x = first;
    while x < last {
        if words.iter().filter(|w| w.0 <= x && x < w.1).count() <= crossing {
            free += 2.0;
        } else {
            if free > size * 0.6 && x > first + size {
                borders.push(x - size * 0.2);
            }
            free = 0.0;
        }
        x += 2.0;
    }
    borders
}

fn parts<'a>(piece: &'a Piece, borders: &[f32], skew: f32) -> Vec<Part<'a>> {
    let mut parts = Vec::new();
    for row in &piece.rows {
        let column = |word: &Word| {
            let center = (word.x0 + word.x1) / 2.0;
            borders.iter().filter(|&&border| border < center).count()
        };
        for words in row.words.chunk_by(|a, b| column(a) == column(b)) {
            let shift = skew * row.rect.center().0;
            parts.push(Part {
                top: row.rect.y0 - shift,
                bottom: row.rect.y1 - shift,
                column: column(&words[0]),
                words,
            });
        }
    }
    parts.sort_by(|a, b| a.top.total_cmp(&b.top));
    parts
}

fn cut<'a>(
    parts: Vec<Part<'a>>,
    starts: impl Fn(&[Part<'a>], &Part<'a>) -> bool,
) -> Vec<Vec<Part<'a>>> {
    let mut groups: Vec<Vec<Part<'a>>> = Vec::new();
    for part in parts {
        match groups.last_mut() {
            Some(group) if !starts(group, &part) => group.push(part),
            _ => groups.push(vec![part]),
        }
    }
    groups
}

pub(crate) fn grid(piece: &Piece, skew: f32) -> Option<Grid<'_>> {
    let mut heights: Vec<f32> = piece.rows.iter().map(|r| r.rect.y1 - r.rect.y0).collect();
    heights.sort_by(f32::total_cmp);
    let size = *heights.get(heights.len() / 2)?;
    let borders = borders(piece, size);
    let next_line = |group: &[Part], part: &Part| part.top > group[0].top + size * 0.5;
    let mut bands = cut(parts(piece, &borders, skew), |group, part| {
        let bottom = group.iter().map(|p| p.bottom).fold(0.0, f32::max);
        part.top > bottom + size * 0.3
    });
    if bands.len() <= 2 {
        bands = bands
            .into_iter()
            .flat_map(|band| cut(band, next_line))
            .collect();
    }
    let mut header = false;
    if !bands.is_empty() {
        let mut lines = cut(bands.remove(0), next_line);
        let stub = |line: &[Part]| line.iter().any(|part| part.column == 0);
        header = !stub(&lines[0]);
        let from = match header {
            true => lines
                .iter()
                .position(|line| stub(line))
                .unwrap_or(lines.len()),
            false => 0,
        };
        let rest: Vec<Part> = lines.drain(from..).flatten().collect();
        let head: Vec<Part> = lines.into_iter().flatten().collect();
        for band in [rest, head] {
            if !band.is_empty() {
                bands.insert(0, band);
            }
        }
    }
    (!borders.is_empty() && bands.len() > 1).then(|| Grid {
        rows: bands
            .into_iter()
            .map(|band| {
                let mut cells = vec![Vec::new(); borders.len() + 1];
                for part in band {
                    cells[part.column].push(part.words);
                }
                cells
            })
            .collect(),
        header,
    })
}
