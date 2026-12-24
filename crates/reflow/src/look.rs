use image::RgbImage;

use crate::digital::Face;
use crate::text::Rect;

const CONTRAST: i32 = 60;
const SPACE: f32 = 0.28;
const MARKS: usize = 8;
const FAINT: [i32; 4] = [36, 50, 80, 140];
const SHEARS: std::ops::RangeInclusive<i32> = -4..=10;
const SHEAR: f32 = 0.04;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) x0: f32,
    pub(crate) x1: f32,
    pub(crate) size: f32,
    pub(crate) weight: f32,
    pub(crate) slant: f32,
    pub(crate) base: f32,
    pub(crate) color: [u8; 3],
    pub(crate) seams: Vec<(f32, f32)>,
    pub(crate) source: usize,
    pub(crate) face: Option<Face>,
    pub(crate) glued: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub(crate) words: Vec<Word>,
    pub(crate) paper: [u8; 3],
}

struct Crop {
    left: f32,
    top: f32,
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
    ink: Vec<bool>,
    depth: Vec<i32>,
    paper: [u8; 3],
}

fn median(mut values: Vec<u8>) -> u8 {
    let middle = values.len() / 2;
    match values.is_empty() {
        true => 0,
        false => *values.select_nth_unstable(middle).1,
    }
}

fn middle(colors: &[[u8; 3]]) -> [u8; 3] {
    [0, 1, 2].map(|channel| median(colors.iter().map(|color| color[channel]).collect()))
}

pub(crate) fn distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|i| i32::from(a[i].abs_diff(b[i]))).sum()
}

pub(crate) fn paper(image: &RgbImage) -> [u8; 3] {
    let (width, height) = image.dimensions();
    let inset = width.min(height) * 3 / 100;
    let (right, bottom) = (width - 1 - inset, height - 1 - inset);
    let across = (inset..=right).flat_map(|x| [(x, inset), (x, bottom)]);
    let down = (inset..=bottom).flat_map(|y| [(inset, y), (right, y)]);
    let ring: Vec<[u8; 3]> = across
        .chain(down)
        .map(|(x, y)| image.get_pixel(x, y).0)
        .collect();
    middle(&ring)
}

pub(crate) fn paper_at(image: &RgbImage, rect: &Rect) -> [u8; 3] {
    Crop::new(image, rect).map_or([255; 3], |crop| crop.paper)
}

impl Crop {
    fn new(image: &RgbImage, rect: &Rect) -> Option<Self> {
        let x0 = rect.x0.max(0.0) as u32;
        let y0 = rect.y0.max(0.0) as u32;
        let x1 = (rect.x1.ceil() as u32).min(image.width());
        let y1 = (rect.y1.ceil() as u32).min(image.height());
        if x1 < x0 + 4 || y1 < y0 + 8 {
            return None;
        }
        let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let pixels: Vec<[u8; 3]> = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| image.get_pixel(x, y).0))
            .collect();
        let edge = [&pixels[..width], &pixels[width * (height - 1)..]].concat();
        let paper = middle(&edge);
        let depth: Vec<i32> = pixels.iter().map(|&p| distance(p, paper)).collect();
        let mut sorted = depth.clone();
        let strong = sorted.len() * 98 / 100;
        let strong = *sorted.select_nth_unstable(strong).1;
        let least = CONTRAST.max(strong / 2);
        Some(Crop {
            left: x0 as f32,
            top: y0 as f32,
            width,
            height,
            ink: depth.iter().map(|&d| d > least).collect(),
            pixels,
            depth,
            paper,
        })
    }

    fn spans(&self) -> Vec<(usize, usize)> {
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for x in 0..self.width {
            if (0..self.height).any(|y| self.ink[y * self.width + x]) {
                match spans.last_mut() {
                    Some(span) if span.1 == x => span.1 = x + 1,
                    _ => spans.push((x, x + 1)),
                }
            }
        }
        spans
    }

    fn top(&self, span: &(usize, usize)) -> usize {
        let inked = |y: &usize| (span.0..span.1).any(|x| self.ink[y * self.width + x]);
        (0..self.height).find(inked).unwrap_or(self.height)
    }

    fn letters(&self, tokens: &[&str]) -> Vec<(usize, usize)> {
        let spans = self.spans();
        if tokens.is_empty() || spans.len() < 2 {
            return spans;
        }
        let unit = self.height as f32;
        let apart = |a: usize, b: usize| {
            let least = if a == 0 { 0.1 } else { 0.18 };
            (spans[b].0 - spans[a].1) as f32 > unit * least
        };
        let is_loose = |&index: &usize| {
            let span = &spans[index];
            let near = match index + 1 < spans.len() {
                true => index + 1..(index + 6).min(spans.len()),
                false => index.saturating_sub(5)..index,
            };
            let high = spans[near].iter().map(|span| self.top(span)).min();
            (0.1..0.5).contains(&((span.1 - span.0) as f32 / unit))
                && (index == 0 || apart(index - 1, index))
                && (index + 1 == spans.len() || apart(index, index + 1))
                && high.is_some_and(|high| self.top(span) as f32 > high as f32 + unit * 0.07)
        };
        let loose: Vec<usize> = (0..spans.len()).filter(is_loose).take(MARKS).collect();
        let without = |set: usize| -> Vec<(usize, usize)> {
            let gone = |index| {
                loose
                    .iter()
                    .position(|&at| at == index)
                    .is_some_and(|bit| set >> bit & 1 == 1)
            };
            let kept = (0..spans.len()).filter(|&index| !gone(index));
            kept.map(|index| spans[index]).collect()
        };
        let cost = |set: usize| {
            let kept = without(set);
            let words = split(tokens, &kept, unit);
            let gap = |pair: &[(usize, usize)]| (pair[1].0.saturating_sub(pair[0].1)) as f32;
            let wide = |pair: &&[(usize, usize)]| gap(pair) > unit * 0.18;
            let inside = kept.windows(2).filter(wide).filter(|pair| {
                words
                    .iter()
                    .any(|word| word.0 <= pair[0].0 && pair[1].1 <= word.1)
            });
            let tight = words.windows(2).filter(|pair| !wide(pair)).count();
            let fits = loose.iter().enumerate().all(|(bit, &index)| {
                let next = words.iter().position(|word| word.0 >= spans[index].1);
                set >> bit & 1 == 0 || next.is_none_or(|next| opens(tokens[next]))
            });
            let marks = set.count_ones() as f32 * 0.1;
            let misses = (inside.count() + tight) as f32;
            fits.then(|| misses + marks + misfit(tokens, &kept, &words) * 0.3)
        };
        (0..1 << loose.len())
            .filter_map(|set: usize| Some((cost(set)?, set)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(Vec::new(), |(_, set)| without(set))
    }

    fn word(&self, text: &str, from: usize, to: usize) -> Option<Word> {
        let at = |x: usize, y: usize| self.ink[y * self.width + x];
        let rows: Vec<usize> = (0..self.height)
            .map(|y| (from..to).filter(|&x| at(x, y)).count())
            .collect();
        let (top, bottom) = band(&rows)?;
        let mut stems: Vec<f32> = Vec::new();
        for y in top..bottom {
            let row = y * self.width;
            let mut x = from;
            while x < to {
                if !self.ink[row + x] {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < to && self.ink[row + x] {
                    x += 1;
                }
                let reach = start.saturating_sub(1)..(x + 1).min(self.width);
                let full = reach.clone().map(|x| self.depth[row + x]).max()?;
                let run: i32 = reach.map(|x| self.depth[row + x]).sum();
                stems.push(run as f32 / full as f32);
            }
        }
        let half = stems.len() / 2;
        let stem = *stems.select_nth_unstable_by(half, f32::total_cmp).1;
        let mut deep: Vec<usize> = (top..bottom)
            .flat_map(|y| (from..to).map(move |x| y * self.width + x))
            .filter(|&i| self.ink[i])
            .collect();
        deep.sort_unstable_by_key(|&i| -self.depth[i]);
        deep.truncate(deep.len() * 2 / 5 + 1);
        let color = middle(&deep.iter().map(|&i| self.pixels[i]).collect::<Vec<_>>());
        let size = (bottom - top) as f32 / extent(text);
        Some(Word {
            text: text.to_string(),
            x0: self.left + from as f32,
            x1: self.left + to as f32,
            size,
            weight: stem,
            slant: self.slant(from, to, top, bottom),
            base: self.top + bottom as f32 - if is_deep(text) { size * 0.2 } else { 0.0 },
            color,
            ..Word::default()
        })
    }

    fn slant(&self, from: usize, to: usize, top: usize, bottom: usize) -> f32 {
        let best = SHEARS
            .map(|step| {
                let shear = step as f32 * SHEAR;
                let reach = (bottom - top) / 2 + 1;
                let mut columns = vec![0u64; to - from + reach * 2];
                for y in top..bottom {
                    let shift = (shear * (y as f32 - (top + bottom) as f32 / 2.0)).round() as i64;
                    for x in from..to {
                        if self.ink[y * self.width + x] {
                            columns[((x - from + reach) as i64 + shift) as usize] += 1;
                        }
                    }
                }
                let score: u64 = columns.iter().map(|c| c * c).sum();
                (score, step)
            })
            .max_by_key(|&(score, step)| (score, -step.abs()));
        best.map_or(0.0, |(_, step)| step as f32 * SHEAR)
    }
}

fn own(word: f32, line: f32) -> f32 {
    match (0.75..1.33).contains(&(word / line)) {
        true => word,
        false => line,
    }
}

fn band(rows: &[usize]) -> Option<(usize, usize)> {
    let mut parts: Vec<(usize, usize)> = Vec::new();
    for y in (0..rows.len()).filter(|&y| rows[y] > 0) {
        match parts.last_mut() {
            Some(part) if part.1 == y => part.1 = y + 1,
            _ => parts.push((y, y + 1)),
        }
    }
    let height = rows.len();
    let central = |part: &(usize, usize)| part.0 < height * 7 / 10 && part.1 > height * 3 / 10;
    let ink = |part: &(usize, usize)| rows[part.0..part.1].iter().sum::<usize>();
    let main = (0..parts.len())
        .filter(|&index| central(&parts[index]))
        .max_by_key(|&index| ink(&parts[index]))?;
    let (mut top, mut bottom) = parts[main];
    let tall = bottom - top;
    if let Some(&(from, to)) = main.checked_sub(1).and_then(|index| parts.get(index))
        && from > 0
        && (top - to) * 3 < tall
    {
        top = from;
    }
    if let Some(&(from, to)) = parts.get(main + 1)
        && to < height
        && (from - bottom) * 5 < tall
        && (to - from) * 3 < tall
    {
        bottom = to;
    }
    Some((top, bottom))
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Inner,
    Right,
}

struct Blob {
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
    count: usize,
}

fn opens(text: &str) -> bool {
    text.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit() || "\"“‘(".contains(c))
}

fn is_deep(text: &str) -> bool {
    text.contains(|c| "gjpqy,;()[]Q$/".contains(c))
}

fn extent(text: &str) -> f32 {
    let top = text
        .chars()
        .map(|c| match c {
            't' | 'i' | 'j' => 0.62,
            c if "bdfhklß".contains(c) => 0.74,
            c if c.is_lowercase() || ".,:;-–—•·".contains(c) => 0.48,
            _ => 0.7,
        })
        .fold(0.0, f32::max);
    top + if is_deep(text) { 0.2 } else { 0.0 }
}

pub(crate) fn breadth(c: char) -> f32 {
    match c {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | '’' | '‘' => 0.3,
        'f' | 'r' | 't' | '(' | ')' | '-' | '"' | '“' | '”' | '•' => 0.4,
        'm' | 'w' | 'M' | 'W' | '—' => 0.9,
        c if c.is_uppercase() => 0.7,
        _ => 0.55,
    }
}

fn split(tokens: &[&str], spans: &[(usize, usize)], height: f32) -> Vec<(usize, usize)> {
    let widths: Vec<f32> = tokens
        .iter()
        .map(|t| t.chars().map(breadth).sum())
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + SPACE * (tokens.len() - 1) as f32;
    let (start, end) = (spans[0].0 as f32, spans[spans.len() - 1].1 as f32);
    let unit = (end - start) / total;
    let gaps: Vec<(f32, f32)> = spans
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0].1 as f32, pair[1].0 as f32);
            ((a + b) / 2.0, b - a)
        })
        .collect();
    let cuts = tokens.len() - 1;
    if cuts == 0 || gaps.len() < cuts {
        let mut x = start;
        return widths
            .iter()
            .map(|w| {
                let from = x;
                x += (w + SPACE) * unit;
                (
                    from as usize,
                    ((from + w * unit).ceil() as usize).min(end as usize),
                )
            })
            .collect();
    }
    let mut wanted = Vec::with_capacity(cuts);
    let mut x = start;
    for w in &widths[..cuts] {
        x += w * unit;
        wanted.push(x + 0.14 * unit);
        x += SPACE * unit;
    }
    let cost = |cut: usize, gap: usize| {
        let (at, wide) = gaps[gap];
        (at - wanted[cut]).abs() / height - 4.0 * (wide / height).min(0.4)
    };
    let mut best: Vec<Vec<(f32, usize)>> = Vec::with_capacity(cuts);
    for cut in 0..cuts {
        let mut row = vec![(f32::INFINITY, 0); gaps.len()];
        let mut least = (if cut == 0 { 0.0 } else { f32::INFINITY }, 0);
        for gap in 0..gaps.len() {
            if cut > 0 && gap > 0 && best[cut - 1][gap - 1].0 < least.0 {
                least = (best[cut - 1][gap - 1].0, gap - 1);
            }
            row[gap] = (least.0 + cost(cut, gap), least.1);
        }
        best.push(row);
    }
    let mut chosen = vec![0; cuts];
    let mut gap = (0..gaps.len())
        .min_by(|&a, &b| best[cuts - 1][a].0.total_cmp(&best[cuts - 1][b].0))
        .unwrap_or(0);
    for cut in (0..cuts).rev() {
        chosen[cut] = gap;
        gap = best[cut][gap].1;
    }
    let mut from = 0;
    chosen
        .into_iter()
        .chain([spans.len() - 1])
        .map(|to| {
            let word = (spans[from].0, spans[to].1);
            from = to + 1;
            word
        })
        .collect()
}

fn misfit(tokens: &[&str], spans: &[(usize, usize)], words: &[(usize, usize)]) -> f32 {
    let widths: Vec<f32> = tokens
        .iter()
        .map(|t| t.chars().map(breadth).sum())
        .collect();
    let total = widths.iter().sum::<f32>() + SPACE * (tokens.len() - 1) as f32;
    let unit = (spans[spans.len() - 1].1 - spans[0].0) as f32 / total;
    let away = |((from, to), width): (&(usize, usize), &f32)| {
        (to.saturating_sub(*from) as f32 / unit - width).abs()
    };
    words.iter().zip(&widths).map(away).sum()
}

pub(crate) fn breaks(chars: &[char], index: usize) -> bool {
    let joins = |c: char| "'’-–—".contains(c);
    let (left, right) = (chars[index - 1], chars[index]);
    !joins(left)
        && !joins(right)
        && !".,:;!?".contains(right)
        && (index > 1 || !left.is_uppercase())
        && (index + 1 < chars.len() || !right.is_alphabetic())
}

fn seam(token: &str, spans: &[(usize, usize)], size: f32) -> Option<(usize, usize)> {
    let chars: Vec<char> = token.chars().collect();
    let mut gaps: Vec<(usize, usize)> = spans
        .windows(2)
        .enumerate()
        .map(|(index, pair)| (pair[1].0 - pair[0].1, index + 1))
        .collect();
    if chars.len() < 5 || gaps.len() < 3 {
        return None;
    }
    gaps.sort_unstable();
    let usual = gaps[gaps.len() / 2].0 as f32;
    let (gap, left) = gaps[gaps.len() - 1];
    let capitals = chars.iter().filter(|c| c.is_uppercase()).count() * 2 > chars.len();
    let (times, least) = if capitals { (3.0, 0.22) } else { (2.0, 0.17) };
    if (gap as f32) < (usual * times).max(size * least) {
        return None;
    }
    if spans.len() == chars.len() && breaks(&chars, left) {
        return Some((left, left));
    }
    let (start, end) = (spans[0].0 as f32, spans[spans.len() - 1].1 as f32);
    let at = (spans[left].0 as f32 - start) / (end - start);
    let total: f32 = chars.iter().copied().map(breadth).sum();
    let mut before = 0.0;
    let mut near: Option<(f32, usize)> = None;
    for index in 1..chars.len() {
        before += breadth(chars[index - 1]);
        let (a, b) = (chars[index - 1], chars[index]);
        let border = (a.is_lowercase() && !b.is_lowercase() && b.is_alphanumeric())
            || (".,:;!?)&".contains(a) && b.is_alphanumeric())
            || (a.is_alphanumeric() && "(&".contains(b));
        let miss = (before / total - at).abs() * chars.len() as f32;
        if border
            && breaks(&chars, index)
            && miss < 1.6
            && near.is_none_or(|(least, _)| miss < least)
        {
            near = Some((miss, index));
        }
    }
    near.map(|(_, index)| (index, left))
}

fn seams(spans: &[(usize, usize)], from: usize, to: usize) -> Vec<(f32, f32)> {
    let inside: Vec<&(usize, usize)> = spans.iter().filter(|s| s.0 >= from && s.1 <= to).collect();
    let gaps: Vec<(f32, f32)> = inside
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0].1 as f32, pair[1].0 as f32);
            (b - a, ((a + b) / 2.0 - from as f32) / (to - from) as f32)
        })
        .collect();
    let mut widths: Vec<f32> = gaps.iter().map(|gap| gap.0).collect();
    widths.sort_by(f32::total_cmp);
    let usual = widths.get(widths.len() / 2).copied().unwrap_or(0.0);
    gaps.into_iter()
        .filter(|gap| gap.0 > usual * 1.3)
        .map(|gap| (gap.1, gap.0 / usual.max(1.0)))
        .collect()
}

fn separate(
    token: &str,
    spans: &[(usize, usize)],
    size: f32,
    out: &mut Vec<(String, usize, usize)>,
) {
    match seam(token, spans, size) {
        Some((letter, span)) => {
            let (left, right): (String, String) = (
                token.chars().take(letter).collect(),
                token.chars().skip(letter).collect(),
            );
            separate(&left, &spans[..span], size, out);
            separate(&right, &spans[span..], size, out);
        }
        None => out.push((token.to_string(), spans[0].0, spans[spans.len() - 1].1)),
    }
}

fn is_mark(least: i32, image: &RgbImage, (from, to): (f32, f32), near: &Word, side: Side) -> bool {
    let (base, size) = (near.base, near.size);
    let (from, to) = (from + size * 0.06, to - size * 0.06);
    let (x0, x1) = (from.max(1.0) as u32, (to as u32).min(image.width() - 1));
    let y0 = (base - size * 0.65).max(1.0) as u32;
    let y1 = ((base + size * 0.05) as u32).min(image.height() - 1);
    let area = (y0..y1).flat_map(|y| (x0..x1).map(move |x| image.get_pixel(x, y).0));
    let paper = middle(&area.collect::<Vec<_>>());
    let deep = |x: u32, y: u32| {
        let near = (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).map(move |x| (x, y)));
        near.map(|(x, y)| distance(image.get_pixel(x, y).0, paper))
            .sum::<i32>()
            > least * 9
    };
    let mut blobs: Vec<Blob> = Vec::new();
    for x in x0..x1 {
        let rows: Vec<u32> = (y0..y1).filter(|&y| deep(x, y)).collect();
        let (Some(&top), Some(&last)) = (rows.first(), rows.last()) else {
            continue;
        };
        let near = |blob: &&mut Blob| (x - blob.right) as f32 <= size * 0.05;
        match blobs.last_mut().filter(near) {
            Some(blob) => {
                blob.right = x + 1;
                blob.top = blob.top.min(top);
                blob.bottom = blob.bottom.max(last + 1);
                blob.count += rows.len();
            }
            None => blobs.push(Blob {
                left: x,
                right: x + 1,
                top,
                bottom: last + 1,
                count: rows.len(),
            }),
        }
    }
    blobs.retain(|blob| blob.count as f32 > size * size * 0.004);
    let (blob, next) = match side {
        Side::Left => (blobs.pop(), blobs.last().map(|blob| blob.right)),
        Side::Right if blobs.is_empty() => (None, None),
        Side::Right => (Some(blobs.remove(0)), blobs.first().map(|blob| blob.left)),
        Side::Inner => (blobs.pop().filter(|_| blobs.is_empty()), None),
    };
    blob.is_some_and(|blob| {
        let width = (blob.right - blob.left) as f32 / size;
        let height = (blob.bottom - blob.top) as f32 / size;
        let middle = (base - (blob.top + blob.bottom) as f32 / 2.0) / size;
        let alone = next
            .is_none_or(|x| x.abs_diff(blob.left).min(x.abs_diff(blob.right)) as f32 > size * 0.15);
        (0.12..0.6).contains(&width)
            && (0.12..0.6).contains(&height)
            && (0.1..0.5).contains(&middle)
            && alone
            && blob.left as f32 - from > size * 0.04
            && to - blob.right as f32 > size * 0.04
            && blob.count as f32 > width * height * size * size * 0.4
    })
}

fn marked(image: &RgbImage, words: Vec<Word>) -> Vec<Word> {
    let found = |from: f32, to: f32, near: &Word, side: Side, ends: bool| {
        let least = if ends {
            &FAINT[..]
        } else {
            &FAINT[FAINT.len() - 1..]
        };
        let sized = near.size > 0.0 && to - from > near.size * 0.5;
        let seen = |&least: &i32| is_mark(least, image, (from, to), near, side);
        (sized && least.iter().any(seen)).then(|| Word {
            text: "•".to_string(),
            x0: from,
            x1: to,
            size: near.size,
            seams: Vec::new(),
            ..near.clone()
        })
    };
    if !words
        .iter()
        .any(|word| word.text.contains(char::is_lowercase))
    {
        return words;
    }
    let sign =
        |word: &Word| !word.text.contains(char::is_alphanumeric) || word.text.ends_with(['•', '>']);
    let ends = |word: &Word| word.text.ends_with(['.', '!', '?', ':', '…', '"', '”']);
    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    for word in words {
        let (from, side, ends) = match out.last() {
            Some(last) => (last.x1, Side::Inner, ends(last)),
            None => (word.x0 - word.size * 1.4, Side::Left, true),
        };
        if opens(&word.text) && !sign(&word) && !out.last().is_some_and(sign) {
            out.extend(found(from, word.x0, &word, side, ends));
        }
        out.push(word);
    }
    if let Some(last) = out.last().filter(|last| !sign(last)) {
        let to = last.x1 + last.size * 1.4;
        out.extend(found(last.x1, to, last, Side::Right, ends(last)));
    }
    out
}

pub(crate) fn plain(text: &str) -> Vec<Word> {
    text.split_whitespace()
        .map(|text| Word {
            text: text.to_string(),
            ..Word::default()
        })
        .collect()
}

pub(crate) fn look(image: &RgbImage, rect: &Rect, text: &str) -> Look {
    let text = &text.replace('•', " • ");
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let crop = Crop::new(image, rect);
    let spans = crop
        .as_ref()
        .map(|crop| crop.letters(&tokens))
        .unwrap_or_default();
    let (Some(crop), false, false) = (crop, tokens.is_empty(), spans.is_empty()) else {
        return Look {
            words: plain(text),
            ..Look::default()
        };
    };
    let measured: Vec<(usize, usize, f32)> = split(&tokens, &spans, crop.height as f32)
        .into_iter()
        .zip(&tokens)
        .map(|((from, to), text)| (from, to, crop.word(text, from, to).map_or(0.0, |w| w.size)))
        .collect();
    let mut sizes: Vec<f32> = measured.iter().map(|m| m.2).filter(|&s| s > 0.0).collect();
    let half = sizes.len() / 2;
    let size = match sizes.is_empty() {
        true => 0.0,
        false => *sizes.select_nth_unstable_by(half, f32::total_cmp).1,
    };
    let mut pieces = Vec::new();
    for ((from, to, _), token) in measured.into_iter().zip(&tokens) {
        let inside: Vec<(usize, usize)> = spans
            .iter()
            .copied()
            .filter(|span| span.0 >= from && span.1 <= to)
            .collect();
        match inside.is_empty() || size == 0.0 {
            true => pieces.push((token.to_string(), from, to)),
            false => separate(token, &inside, size, &mut pieces),
        }
    }
    let words: Vec<Word> = pieces
        .into_iter()
        .map(|(text, from, to)| match crop.word(&text, from, to) {
            Some(word) if size > 0.0 => Word {
                size,
                weight: word.weight / own(word.size, size),
                seams: seams(&spans, from, to),
                ..word
            },
            _ => Word {
                text,
                x0: crop.left + from as f32,
                x1: crop.left + to as f32,
                ..Word::default()
            },
        })
        .collect();
    Look {
        words: marked(image, words),
        paper: crop.paper,
    }
}
