use std::collections::HashMap;

use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, resize, thumbnail};

use crate::Result;
use crate::look::{Word, distance};
use crate::text::{Area, Kind, Line, Place, Rect};

const CELLS: u32 = 280;
const REACH: usize = 2;
const DIFFERENT: i32 = 45;
const SAME: i32 = 40;
const ALIKE: i32 = 60;
const SHADES: u8 = 24;
const FLAT: f32 = 0.85;
const SMALLEST: f32 = 0.05;
const LONG: f32 = 0.1;
const WHITE: f32 = 0.95;
const READ: f32 = 0.8;
const PLAUSIBLE: f32 = 0.5;
const RING: u32 = 4;
const KEPT: u8 = 95;
const FINISHED: u8 = 82;
const LARGEST: u32 = 1600;
const SIMPLE: u32 = 800;
const LOST: f32 = 9.0;
const CAPTION: usize = 3;
const TOUCHING: usize = 3;
const EDGE: usize = 5;
const TINY: usize = 40;
const PANEL: usize = 3;
const LABEL: usize = 3;
const LONGEST: usize = 20;
const FAINT: i32 = 80;
const LIGHT: u8 = 120;
const CLEAN: u8 = 250;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picture {
    pub(crate) rect: Rect,
    pub(crate) whole: bool,
    pub(crate) white: Option<[u8; 3]>,
    mark: [u8; 64],
    data: Vec<u8>,
}

struct Grid {
    cell: u32,
    width: usize,
    height: usize,
    colors: Vec<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

#[derive(Clone, Debug)]
struct Part {
    bounds: Bounds,
    cells: Vec<usize>,
}

impl Bounds {
    fn width(&self) -> usize {
        self.x1 - self.x0
    }

    fn height(&self) -> usize {
        self.y1 - self.y0
    }

    fn size(&self) -> usize {
        self.width() * self.height()
    }

    fn union(&self, other: &Bounds) -> Bounds {
        Bounds {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    fn shared(&self, other: &Bounds) -> usize {
        let across = self.x1.min(other.x1).saturating_sub(self.x0.max(other.x0));
        let down = self.y1.min(other.y1).saturating_sub(self.y0.max(other.y0));
        across * down
    }
}

impl Grid {
    fn new(image: &RgbImage) -> Self {
        let cell = (image.width().min(image.height()) / CELLS).max(1);
        let (width, height) = (image.width() / cell, image.height() / cell);
        let count = cell * cell;
        let color = |x: u32, y: u32| {
            let mut sum = [0u32; 3];
            for y in y * cell..(y + 1) * cell {
                for x in x * cell..(x + 1) * cell {
                    for (sum, value) in sum.iter_mut().zip(image.get_pixel(x, y).0) {
                        *sum += u32::from(value);
                    }
                }
            }
            sum.map(|sum| (sum / count) as u8)
        };
        Grid {
            cell,
            width: width as usize,
            height: height as usize,
            colors: (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .map(|(x, y)| color(x, y))
                .collect(),
        }
    }

    fn bounds(&self, rect: &Rect, pad: f32) -> Bounds {
        let cell = self.cell as f32;
        let low = |v: f32| ((v - pad) / cell).max(0.0) as usize;
        let high = |v: f32| ((v + pad) / cell).ceil().max(0.0) as usize;
        let (x1, y1) = (
            high(rect.x1).min(self.width),
            high(rect.y1).min(self.height),
        );
        Bounds {
            x0: low(rect.x0).min(x1),
            y0: low(rect.y0).min(y1),
            x1,
            y1,
        }
    }

    fn cells(&self, bounds: Bounds) -> impl Iterator<Item = usize> {
        let width = self.width;
        (bounds.y0..bounds.y1).flat_map(move |y| (bounds.x0..bounds.x1).map(move |x| y * width + x))
    }

    fn parts(&self, mask: &[bool], reach: usize) -> Vec<Part> {
        let mut seen = vec![false; mask.len()];
        let mut parts = Vec::new();
        for start in 0..mask.len() {
            if !mask[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut cells = vec![start];
            let (x, y) = (start % self.width, start / self.width);
            let mut bounds = Bounds {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            };
            let mut at = 0;
            while at < cells.len() {
                let (x, y) = (cells[at] % self.width, cells[at] / self.width);
                bounds = bounds.union(&Bounds {
                    x0: x,
                    y0: y,
                    x1: x + 1,
                    y1: y + 1,
                });
                let near = Bounds {
                    x0: x.saturating_sub(reach),
                    y0: y.saturating_sub(reach),
                    x1: (x + reach + 1).min(self.width),
                    y1: (y + reach + 1).min(self.height),
                };
                for next in self.cells(near) {
                    if mask[next] && !seen[next] {
                        seen[next] = true;
                        cells.push(next);
                    }
                }
                at += 1;
            }
            parts.push(Part { bounds, cells });
        }
        parts
    }

    fn erase_bars(&self, mask: &mut [bool]) {
        let mut runs = Vec::new();
        for y in 0..self.height {
            let mut x = 0;
            while x < self.width {
                let from = x;
                let at = |x: usize| y * self.width + x;
                while x < self.width
                    && mask[at(x)]
                    && distance(self.colors[at(x)], self.colors[at((from + x) / 2)]) < SAME
                {
                    x += 1;
                }
                if (x - from) * 2 > self.width {
                    runs.push(Bounds {
                        x0: from,
                        y0: y,
                        x1: x,
                        y1: y + 1,
                    });
                }
                x = x.max(from + 1);
            }
        }
        let shade = |run: &Bounds| self.colors[run.y0 * self.width + (run.x0 + run.x1) / 2];
        let alike =
            |a: &Bounds, b: &Bounds| b.y0 <= a.y1 + EDGE && distance(shade(a), shade(b)) < SAME * 2;
        for group in runs.chunk_by(alike) {
            let mut bar = group.iter().fold(group[0], |all, run| all.union(run));
            let color = shade(&group[group.len() / 2]);
            let same = |x: usize| {
                let column = (bar.y0..bar.y1).map(|y| self.colors[y * self.width + x]);
                column.filter(|&c| distance(c, color) < SAME * 2).count() * 3 > bar.height() * 2
            };
            let x0 = (0..bar.x0).rev().take_while(|&x| same(x)).last();
            let x1 = (bar.x1..self.width).take_while(|&x| same(x)).last();
            bar.x0 = x0.unwrap_or(bar.x0).saturating_sub(1);
            bar.x1 = (x1.map_or(bar.x1, |x| x + 1) + 1).min(self.width);
            let rows = |from: usize, to: usize| {
                let to = to.min(self.height);
                let row = Bounds {
                    y0: from.min(to),
                    y1: to,
                    ..bar
                };
                self.cells(row)
            };
            let (above, below) = (bar.y0.saturating_sub(EDGE)..bar.y0, bar.y1..bar.y1 + EDGE);
            let open = |side: &std::ops::Range<usize>| {
                let painted = |y| rows(y, y + 1).filter(|&cell| mask[cell]).count();
                side.clone().any(|y| painted(y) * 3 < bar.width())
            };
            let sides = [above, below];
            let goes_on = |side: &std::ops::Range<usize>| {
                let ends = [bar.x0 + 2..bar.x0 + 6, bar.x1 - 6..bar.x1 - 2];
                let near = |x: usize, y: usize| {
                    y < self.height && distance(self.colors[y * self.width + x], color) < SAME * 2
                };
                ends.into_iter().all(|mut end| {
                    end.all(|x| side.clone().filter(|&y| near(x, y)).count() * 2 > EDGE)
                })
            };
            if bar.height() * 16 > self.height || sides.iter().any(goes_on) {
                continue;
            }
            let open: Vec<_> = sides.into_iter().filter(open).collect();
            if open.is_empty() {
                continue;
            }
            for cell in rows(bar.y0.saturating_sub(1), bar.y1 + 1) {
                mask[cell] = false;
            }
            for side in open {
                let far = if side.start < bar.y0 {
                    side.start
                } else {
                    side.end - 1
                };
                for x in bar.x0..bar.x1 {
                    if far >= self.height || !mask[far * self.width + x] {
                        for y in side.start..side.end.min(self.height) {
                            mask[y * self.width + x] = false;
                        }
                    }
                }
            }
        }
    }

    fn erase_rules(&self, mask: &mut [bool], drawn: &[bool]) {
        let least = (self.height.min(self.width) as f32 * LONG) as usize;
        for (step, limit) in [(1, self.width), (self.width, self.height)] {
            let thin: Vec<bool> = (0..mask.len())
                .map(|cell| {
                    let at = if step == 1 {
                        cell % self.width
                    } else {
                        cell / self.width
                    };
                    let before = at < 2 || !mask[cell - 2 * step];
                    let after = at + 2 >= limit || !mask[cell + 2 * step];
                    mask[cell] && before && after
                })
                .collect();
            let spans = self.parts(&thin, 1).into_iter().filter_map(|part| {
                let Bounds { x0, y0, x1, y1 } = part.bounds;
                let (across, along) = if step == 1 {
                    (x0..x1, y1 - y0)
                } else {
                    (y0..y1, x1 - x0)
                };
                (across.len() <= 4).then_some((across, along, part.cells))
            });
            let spans: Vec<_> = spans.collect();
            let rules: Vec<_> = spans
                .iter()
                .filter(|(_, along, cells)| {
                    *along > least && cells.iter().any(|&cell| !drawn[cell])
                })
                .collect();
            for (across, along, cells) in &spans {
                let level = |rule: &std::ops::Range<usize>| {
                    across.start < rule.end + 2 && rule.start < across.end + 2
                };
                if *along > 4 && rules.iter().any(|(rule, ..)| level(rule)) {
                    for &cell in cells {
                        mask[cell] = false;
                    }
                }
            }
        }
    }

    fn erase_panels(&self, mask: &mut [bool], paper: [u8; 3], lines: &[Line], areas: &[Area]) {
        for area in areas.iter().filter(|area| !area.kind.is_picture()) {
            let read = |line: &&Line| {
                area.rect.contains(line.rect.center())
                    && is_clear(line)
                    && distance(line.paper, paper) > DIFFERENT
            };
            let read: Vec<&Line> = lines.iter().filter(read).collect();
            let words = read.iter().map(|line| line.words.len()).sum::<usize>();
            if read.len() < PANEL || words < read.len() * 2 {
                continue;
            }
            let color = read[read.len() / 2].paper;
            let near = |&shade: &[u8; 3]| distance(shade, color) < SAME;
            let mut panel: Vec<bool> = self.colors.iter().map(near).collect();
            let text = || {
                read.iter()
                    .flat_map(|line| self.cells(self.bounds(&line.rect, 0.0)))
            };
            text().for_each(|cell| panel[cell] = true);
            let first = text().next();
            for part in self.parts(&panel, 1) {
                let Bounds { x0, y0, x1, y1 } = part.bounds;
                let filled = |&(x, y): &(usize, usize)| {
                    let near = |&&cell: &&usize| {
                        let (across, down) = (cell % self.width, cell / self.width);
                        across.abs_diff(x) < EDGE && down.abs_diff(y) < EDGE
                    };
                    part.cells.iter().filter(near).count() > EDGE
                };
                let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
                if first.is_none_or(|first| !part.cells.contains(&first))
                    || corners.iter().filter(|&corner| filled(corner)).count() < 3
                {
                    continue;
                }
                part.cells.iter().for_each(|&cell| mask[cell] = false);
                let panel = self.rect(&part.bounds);
                for area in areas.iter().filter(|area| !area.kind.is_picture()) {
                    if panel.contains(area.rect.center()) {
                        for cell in self.cells(self.bounds(&area.rect, 0.0)) {
                            mask[cell] = false;
                        }
                    }
                }
            }
        }
    }

    fn part(&self, cells: Vec<usize>) -> Part {
        let one = |cell: usize| Bounds {
            x0: cell % self.width,
            y0: cell / self.width,
            x1: cell % self.width + 1,
            y1: cell / self.width + 1,
        };
        let bounds = cells.iter().map(|&cell| one(cell));
        let bounds = bounds.reduce(|a, b| a.union(&b)).unwrap_or(one(0));
        Part { bounds, cells }
    }

    fn rect(&self, bounds: &Bounds) -> Rect {
        let side = |cells: usize| (cells as u32 * self.cell) as f32;
        Rect {
            x0: side(bounds.x0),
            y0: side(bounds.y0),
            x1: side(bounds.x1),
            y1: side(bounds.y1),
        }
    }

    fn least(&self) -> usize {
        (self.width.min(self.height) as f32 * SMALLEST) as usize
    }

    fn is_flat(&self, part: &Part) -> bool {
        let mut shades: HashMap<[u8; 3], usize> = HashMap::new();
        for &cell in &part.cells {
            *shades
                .entry(self.colors[cell].map(|c| c / SHADES))
                .or_default() += 1;
        }
        let main = shades
            .into_iter()
            .max_by_key(|&(shade, count)| (count, shade));
        let main = main.map_or([0; 3], |(shade, _)| shade.map(|c| c * SHADES + SHADES / 2));
        let near = |&&cell: &&usize| distance(self.colors[cell], main) < ALIKE;
        part.cells.iter().filter(near).count() as f32 > part.cells.len() as f32 * FLAT
    }
}

fn is_clear(line: &Line) -> bool {
    let short = |word: &Word| word.text.chars().count() <= LONGEST;
    line.confidence >= READ && line.words.iter().all(short)
}

fn tidied(grid: &Grid, part: Part, paper: [u8; 3]) -> Part {
    let Bounds { x0, y0, x1, y1 } = part.bounds;
    let mut rows = vec![(0, 0); y1 - y0];
    let mut columns = vec![(0, 0); x1 - x0];
    for &cell in &part.cells {
        let clear = distance(grid.colors[cell], paper) > FAINT;
        let (x, y) = (cell % grid.width - x0, cell / grid.width - y0);
        for (count, strong) in [&mut rows[y], &mut columns[x]] {
            *count += 1;
            *strong += usize::from(clear);
        }
    }
    let kept = |counts: &[(usize, usize)], other: usize| {
        let full = |&(count, strong): &(usize, usize)| strong > 0 || count * 10 > other;
        let from = counts.iter().position(full).unwrap_or(0);
        from..counts
            .iter()
            .rposition(full)
            .map_or(counts.len(), |at| at + 1)
    };
    let (rows, columns) = (kept(&rows, x1 - x0), kept(&columns, y1 - y0));
    let inside = |cell: &usize| {
        columns.contains(&(cell % grid.width - x0)) && rows.contains(&(cell / grid.width - y0))
    };
    grid.part(part.cells.into_iter().filter(inside).collect())
}

fn merged(mut parts: Vec<Part>) -> Vec<Part> {
    let mut index = 0;
    while index < parts.len() {
        let bounds = parts[index].bounds;
        let other = (index + 1..parts.len()).find(|&at| parts[at].bounds.shared(&bounds) > 0);
        match other {
            Some(at) => {
                let other = parts.remove(at);
                parts[index].bounds = bounds.union(&other.bounds);
                parts[index].cells.extend(other.cells);
                index = 0;
            }
            None => index += 1,
        }
    }
    parts
}

fn cut(
    grid: &Grid,
    image: &RgbImage,
    part: &Part,
    erased: &[bool],
    written: &[bool],
    paper: [u8; 3],
) -> Result<Picture> {
    let Bounds { x0, y0, x1, y1 } = part.bounds;
    let pad = usize::from(is_light(paper));
    let near = Bounds {
        x0: x0.saturating_sub(pad),
        y0: y0.saturating_sub(pad),
        x1: (x1 + pad).min(grid.width),
        y1: (y1 + pad).min(grid.height),
    };
    let (width, height) = (near.width(), near.height());
    let mut kept = vec![false; width * height];
    let mut blank: Vec<bool> = grid.cells(near).map(|cell| written[cell]).collect();
    for cell in &part.cells {
        let (x, y) = (cell % grid.width - near.x0, cell / grid.width - near.y0);
        for y in y.saturating_sub(1)..(y + 2).min(height) {
            for x in x.saturating_sub(1)..(x + 2).min(width) {
                kept[y * width + x] |= !erased[(near.y0 + y) * grid.width + near.x0 + x];
            }
        }
        kept[y * width + x] = true;
        blank[y * width + x] = false;
    }
    let edge = (0..width * height).filter(|&at| {
        let (x, y) = (at % width, at / width);
        x == 0 || y == 0 || x + 1 == width || y + 1 == height
    });
    let mut outside = vec![false; width * height];
    let mut open: Vec<usize> = edge.filter(|&at| !kept[at]).collect();
    while let Some(at) = open.pop() {
        if kept[at] || std::mem::replace(&mut outside[at], true) {
            continue;
        }
        let (x, y) = (at % width, at / width);
        let next = [
            (x > 0).then(|| at - 1),
            (x + 1 < width).then(|| at + 1),
            (y > 0).then(|| at - width),
            (y + 1 < height).then(|| at + width),
        ];
        open.extend(
            next.into_iter()
                .flatten()
                .filter(|&at| !outside[at] && !kept[at]),
        );
    }
    let framed = outside.iter().filter(|&&out| out).count() * 7 < outside.len();
    let cell = grid.cell;
    let (left, top) = (near.x0 as u32 * cell, near.y0 as u32 * cell);
    let image = RgbImage::from_fn(width as u32 * cell, height as u32 * cell, |x, y| {
        let at = (y / cell) as usize * width + (x / cell) as usize;
        match !framed && outside[at] || blank[at] {
            true => image::Rgb(paper),
            false => *image.get_pixel(left + x, top + y),
        }
    });
    Ok(Picture {
        white: is_light(paper).then_some(paper),
        ..Picture::new(&image, left as f32, top as f32)?
    })
}

pub(crate) fn is_light(paper: [u8; 3]) -> bool {
    paper.iter().all(|&c| c > LIGHT)
}

impl Picture {
    fn new(image: &RgbImage, x0: f32, y0: f32) -> Result<Self> {
        let small = thumbnail(image, 8, 8);
        Ok(Picture {
            rect: Rect {
                x0,
                y0,
                x1: x0 + image.width() as f32,
                y1: y0 + image.height() as f32,
            },
            whole: false,
            white: None,
            mark: std::array::from_fn(|at| {
                let [r, g, b] = small
                    .get_pixel(at as u32 % 8, at as u32 / 8)
                    .0
                    .map(u16::from);
                ((r + g + b) / 3) as u8
            }),
            data: encoded(image, KEPT)?,
        })
    }

    pub(crate) fn repeats(&self, other: &Picture) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < (self.rect.x1 - self.rect.x0).max(100.0) * 0.1;
        let (a, b) = (&self.rect, &other.rect);
        let away = self
            .mark
            .iter()
            .zip(&other.mark)
            .map(|(a, b)| u32::from(a.abs_diff(*b)));
        near(a.x0, b.x0)
            && near(a.y0, b.y0)
            && near(a.x1, b.x1)
            && near(a.y1, b.y1)
            && away.sum::<u32>() < 64 * 12
    }

    pub(crate) fn finished(&self) -> Result<Vec<u8>> {
        let mut image = decoded(&self.data)?;
        let white = self.white.unwrap_or([255; 3]);
        let clean = white.iter().all(|&c| c > CLEAN);
        let tables = white.map(|white| {
            let top = if clean {
                255.0
            } else {
                f32::from(white) * WHITE
            };
            std::array::from_fn::<u8, 256, _>(|value| (value as f32 * 255.0 / top).min(255.0) as u8)
        });
        for pixel in image.pixels_mut() {
            for (value, table) in pixel.0.iter_mut().zip(&tables) {
                *value = table[usize::from(*value)];
            }
        }
        let side = image.width().max(image.height());
        if side > LARGEST {
            let sized = |length: u32| (length * LARGEST / side).max(1);
            image = resize(
                &image,
                sized(image.width()),
                sized(image.height()),
                FilterType::Triangle,
            );
        }
        let (width, height) = image.dimensions();
        if side > SIMPLE {
            let half = resize(&image, width / 2, height / 2, FilterType::Triangle);
            let back = resize(&half, width, height, FilterType::Triangle);
            let away = image
                .pixels()
                .zip(back.pixels())
                .map(|(a, b)| distance(a.0, b.0) as u64);
            let lost = away.sum::<u64>() as f32 / (width * height) as f32;
            if lost < LOST {
                image = half;
            }
        }
        encoded(&image, FINISHED)
    }
}

fn encoded(image: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(image)
        .map_err(std::io::Error::other)?;
    Ok(out)
}

fn decoded(data: &[u8]) -> Result<RgbImage> {
    let image = image::load_from_memory_with_format(data, image::ImageFormat::Jpeg);
    Ok(image.map_err(std::io::Error::other)?.into_rgb8())
}

fn slotted(grid: &Grid, mut parts: Vec<Part>, rows: &[Vec<usize>], lines: &[Line]) -> Vec<Part> {
    for row in rows {
        let first = &lines[row[0]].rect;
        let over = |part: &Part| under(&grid.rect(&part.bounds), first);
        let (above, rest): (Vec<Part>, Vec<Part>) = parts.into_iter().partition(over);
        parts = rest;
        let middle = |&line: &usize| (lines[line].rect.center().0 / grid.cell as f32) as usize;
        let middles: Vec<usize> = row.iter().map(middle).collect();
        let mut found: Vec<Vec<usize>> = vec![Vec::new(); row.len()];
        for part in above {
            let Bounds { x0, x1, .. } = part.bounds;
            let mut counts = vec![0; grid.width];
            for cell in &part.cells {
                counts[cell % grid.width] += 1;
            }
            let edges: Vec<usize> = middles
                .windows(2)
                .map(|pair| {
                    let slot = (pair[0] + pair[1]) / 2;
                    let near = slot.saturating_sub(4)..(slot + 5).min(grid.width);
                    let gap = near.min_by_key(|&x| (counts[x], x.abs_diff(slot)));
                    let wide = x0 < pair[0] && pair[1] < x1;
                    match gap.filter(|&x| wide && counts[x] * 3 < part.bounds.height()) {
                        Some(gap) => gap,
                        None if (x0 + x1) / 2 >= slot => 0,
                        None => usize::MAX,
                    }
                })
                .collect();
            for cell in part.cells {
                let x = cell % grid.width;
                found[edges.iter().filter(|&&edge| edge <= x).count()].push(cell);
            }
        }
        let filled = found.into_iter().filter(|cells| !cells.is_empty());
        parts.extend(filled.map(|cells| grid.part(cells)));
    }
    parts
}

fn under(picture: &Rect, line: &Rect) -> bool {
    let height = line.y1 - line.y0;
    (-height * 0.7..height * 3.0).contains(&(line.y0 - picture.y1))
}

fn captions(lines: &[Line], areas: &[Area]) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let charted =
            |area: &Area| area.kind == Kind::Chart && area.rect.contains(line.rect.center());
        if line.words.len() > CAPTION || line.confidence < READ || areas.iter().any(charted) {
            continue;
        }
        let level = |row: &&mut Vec<usize>| {
            let (a, b) = (&line.rect, &lines[row[0]].rect);
            let height = (a.y1 - a.y0).min(b.y1 - b.y0);
            (a.center().1 - b.center().1).abs() < height * 0.8
        };
        match rows.iter_mut().find(level) {
            Some(row) => row.push(index),
            None => rows.push(vec![index]),
        }
    }
    for row in &mut rows {
        row.sort_by(|&a, &b| lines[a].rect.x0.total_cmp(&lines[b].rect.x0));
    }
    rows.retain(|row| {
        let mut pairs = row.windows(2);
        row.len() > 1 && pairs.all(|pair| lines[pair[0]].rect.x1 < lines[pair[1]].rect.x0)
    });
    rows
}

fn places(
    parts: &[Rect],
    rows: &[Vec<usize>],
    painted: &[bool],
    lines: &[Line],
    areas: &[Area],
) -> Vec<Place> {
    let mut places = vec![Place::Text; lines.len()];
    for row in rows {
        let home = |&line: &usize| {
            let rect = &lines[line].rect;
            let over =
                |part: &Rect| under(part, rect) && (part.x0..part.x1).contains(&rect.center().0);
            Some((line, parts.iter().position(over)?))
        };
        let homes: Vec<(usize, usize)> = row.iter().filter_map(home).collect();
        if homes.iter().any(|(_, home)| *home != homes[0].1) {
            for (line, home) in homes {
                places[line] = Place::Caption(home);
            }
        }
    }
    for title in areas.iter().filter(|area| area.kind == Kind::Caption) {
        let gap = |part: &Rect| (title.rect.y0 - part.y1).max(part.y0 - title.rect.y1);
        let near = (0..parts.len()).filter(|&at| parts[at].shares_column(&title.rect));
        let near = near.min_by(|&a, &b| gap(&parts[a]).total_cmp(&gap(&parts[b])));
        for (line, place) in lines.iter().zip(&mut places) {
            if let Some(near) = near
                && *place == Place::Text
                && title.rect.contains(line.rect.center())
                && gap(&parts[near]) < (line.rect.y1 - line.rect.y0) * 3.0
            {
                *place = Place::Caption(near);
            }
        }
    }
    for ((line, painted), place) in lines.iter().zip(painted).zip(&mut places) {
        let center = line.rect.center();
        if let Some(home) = parts.iter().position(|part| part.contains(center))
            && (*painted || framed(line, areas))
        {
            *place = Place::Inside(home);
        }
    }
    places
}

fn framed(line: &Line, areas: &[Area]) -> bool {
    let holds = |area: &&Area| area.rect.contains(line.rect.center());
    let mut homes = areas.iter().filter(holds).peekable();
    homes.peek().is_some() && homes.all(|area| area.kind.is_picture())
}

fn candidates(grid: &Grid, mask: &[bool], written: &[&Line], areas: &[Area]) -> Vec<Part> {
    let least = grid.least();
    let tables: Vec<Bounds> = areas
        .iter()
        .filter(|area| area.kind == Kind::Table)
        .map(|area| grid.bounds(&area.rect, 0.0))
        .collect();
    let mut flat = Vec::new();
    let mut parts = Vec::new();
    for part in grid.parts(mask, REACH) {
        let (width, height) = (part.bounds.width(), part.bounds.height());
        let covered = |table: &Bounds| table.shared(&part.bounds) * 2 > part.bounds.size();
        let at_edge = part.bounds.x0 == 0
            || part.bounds.y0 == 0
            || part.bounds.x1 == grid.width
            || part.bounds.y1 == grid.height;
        let shadow = at_edge && part.bounds.size() * 40 < grid.width * grid.height;
        let named = width > height * 3
            && written.iter().any(|line| {
                let line = grid.bounds(&line.rect, 0.0);
                line.shared(&part.bounds) * 2 > line.size()
            });
        if width.min(height) < least
            || width.max(height) > width.min(height) * 5
            || part.cells.len() * 12 < part.bounds.size()
            || tables.iter().any(covered)
            || shadow
            || named
        {
            continue;
        }
        match grid.is_flat(&part) {
            true => flat.push(part),
            false => parts.push(part),
        }
    }
    let mut parts = merged(parts);
    for part in flat {
        let inside = |home: &&mut Part| home.bounds.shared(&part.bounds) * 2 > part.bounds.size();
        if let Some(home) = parts.iter_mut().find(inside) {
            home.bounds = home.bounds.union(&part.bounds);
            home.cells.extend(part.cells);
        }
    }
    parts
}

fn missed(grid: &Grid, parts: &mut Vec<Part>, mask: &[bool], lines: &[Line], areas: &[Area]) {
    let least = grid.least();
    for area in areas.iter().filter(|area| area.kind == Kind::Picture) {
        let bounds = grid.bounds(&area.rect, 0.0);
        let inside = |part: &Part| part.bounds.shared(&bounds) * 2 > part.bounds.size();
        let found = parts
            .iter()
            .filter(|part| inside(part))
            .map(|part| part.bounds);
        let found = found.reduce(|a, b| a.union(&b)).map_or(0, |all| all.size());
        let other = parts
            .iter()
            .any(|part| !inside(part) && part.bounds.shared(&bounds) > 0);
        let named = lines.iter().any(|line| {
            let line_bounds = grid.bounds(&line.rect, 0.0);
            line.confidence >= READ && line_bounds.shared(&bounds) * 4 > bounds.size()
        });
        let (width, height) = (bounds.width(), bounds.height());
        let part = Part {
            cells: grid.cells(bounds).filter(|&cell| mask[cell]).collect(),
            bounds,
        };
        if found * 5 < bounds.size() * 3
            && !named
            && !other
            && width.min(height) >= least
            && width.max(height) <= width.min(height) * 5
            && part.cells.len() * 30 > bounds.size()
            && !grid.is_flat(&part)
        {
            parts.retain(|part| !inside(part));
            parts.push(part);
        }
    }
}

fn widened(mut areas: Vec<Area>, lines: &[Line]) -> Vec<Area> {
    let loose = |line: &&Line| {
        let holds = |area: &Area| area.rect.contains(line.rect.center());
        line.words.len() <= LABEL && !areas.iter().any(holds)
    };
    let loose: Vec<Rect> = lines.iter().filter(loose).map(|line| line.rect).collect();
    for area in areas.iter_mut().filter(|area| area.kind == Kind::Chart) {
        for label in &loose {
            let (a, b) = (area.rect, label);
            if a.x0.max(b.x0) < a.x1.min(b.x1) && a.y0.max(b.y0) < a.y1.min(b.y1) {
                area.rect = a.union(b);
            }
        }
    }
    areas
}

fn chart(grid: &Grid, parts: &mut Vec<Part>, ground: &[bool], area: &Area) {
    let bounds = grid.bounds(&area.rect, 0.0);
    parts.retain(|part| part.bounds.shared(&bounds) * 2 <= part.bounds.size());
    let cells = grid.cells(bounds).filter(|&cell| ground[cell]).collect();
    parts.push(Part { bounds, cells });
}

fn on_paint(grid: &Grid, ground: &[bool], lines: &[Line]) -> Vec<bool> {
    let mut read = vec![false; ground.len()];
    for line in lines {
        for cell in grid.cells(grid.bounds(&line.rect, 0.0)) {
            read[cell] = true;
        }
    }
    let around = |line: &Line| {
        let around = grid.bounds(&line.rect, (RING * grid.cell) as f32);
        let ring: Vec<usize> = grid.cells(around).filter(|&cell| !read[cell]).collect();
        ring.iter().filter(|&&cell| ground[cell]).count() * 2 > ring.len()
    };
    lines.iter().map(around).collect()
}

fn painted(
    grid: &Grid,
    parts: &mut [Part],
    ground: &[bool],
    on_paint: &[bool],
    lines: &[Line],
    areas: &[Area],
) -> Vec<bool> {
    let area = |line: &Line| {
        areas
            .iter()
            .position(|area| area.rect.contains(line.rect.center()))
    };
    let mut homes: Vec<(usize, usize, Option<usize>)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let bounds = grid.bounds(&line.rect, 0.0);
        let inside = |part: &Part| part.bounds.shared(&bounds) * 2 > bounds.size();
        if line.confidence > PLAUSIBLE
            && !framed(line, areas)
            && let Some(home) = parts.iter().position(inside)
        {
            homes.push((index, home, area(line)));
        }
    }
    let mut painted = vec![false; lines.len()];
    for &(index, home, area_index) in &homes {
        let alone = area_index.is_none();
        let around = lines.iter().filter(|line| area(line) == area_index).count();
        let inside = homes
            .iter()
            .filter(|other| other.1 == home && other.2 == area_index);
        let inside = inside.filter(|other| on_paint[other.0]).count();
        painted[index] = if alone {
            on_paint[index]
        } else {
            inside * 2 > around
        };
        if painted[index] {
            let bounds = grid.bounds(&lines[index].rect, 0.0);
            let part = &mut parts[home];
            part.cells
                .extend(grid.cells(bounds).filter(|&cell| ground[cell]));
            part.bounds = part.bounds.union(&bounds);
        }
    }
    painted
}

fn restored(grid: &Grid, parts: &mut [Part], hidden: &[bool]) {
    let mut homes = vec![None; hidden.len()];
    for (index, part) in parts.iter().enumerate() {
        for &cell in &part.cells {
            homes[cell] = Some(index);
        }
    }
    let loose = hidden
        .iter()
        .zip(&homes)
        .map(|(hidden, home)| *hidden && home.is_none());
    let hidden: Vec<bool> = loose.collect();
    for piece in grid.parts(&hidden, 1) {
        let near = |&cell: &usize| {
            let (x, y) = (cell % grid.width, cell / grid.width);
            let around = Bounds {
                x0: x.saturating_sub(1),
                y0: y.saturating_sub(1),
                x1: (x + 2).min(grid.width),
                y1: (y + 2).min(grid.height),
            };
            grid.cells(around).find_map(|cell| homes[cell])
        };
        let touched: Vec<usize> = piece.cells.iter().filter_map(near).collect();
        if touched.len() < TOUCHING {
            continue;
        }
        let part = &mut parts[touched[0]];
        if piece.bounds.width() * 2 < part.bounds.width() {
            part.bounds = part.bounds.union(&piece.bounds);
            part.cells.extend(piece.cells);
        }
    }
}

pub(crate) fn find(
    image: &RgbImage,
    paper: [u8; 3],
    lines: &mut [Line],
    areas: &[Area],
) -> Result<Vec<Picture>> {
    let grid = Grid::new(image);
    if grid.width.min(grid.height) < TINY {
        return Ok(Vec::new());
    }
    let ground: Vec<bool> = grid
        .colors
        .iter()
        .map(|&color| distance(color, paper) > DIFFERENT)
        .collect();
    let mut mask = ground.clone();
    let areas = &widened(areas.to_vec(), lines);
    let mut drawn = vec![false; mask.len()];
    for area in areas.iter().filter(|area| area.kind.is_picture()) {
        for cell in grid.cells(grid.bounds(&area.rect, -2.0 * grid.cell as f32)) {
            drawn[cell] = ground[cell];
        }
    }
    grid.erase_bars(&mut mask);
    grid.erase_rules(&mut mask, &drawn);
    grid.erase_panels(&mut mask, paper, lines, areas);
    let on_paint = on_paint(&grid, &ground, lines);
    let mut hidden = vec![false; mask.len()];
    let mut written: Vec<&Line> = Vec::new();
    for (line, on_paint) in lines.iter().zip(&on_paint) {
        if line.confidence <= PLAUSIBLE || framed(line, areas) {
            continue;
        }
        written.push(line);
        let pad = (line.rect.y1 - line.rect.y0) * 0.12;
        for cell in grid.cells(grid.bounds(&line.rect, pad)) {
            hidden[cell] |= mask[cell] && !on_paint;
            mask[cell] = false;
        }
    }
    grid.erase_rules(&mut mask, &drawn);
    let mut parts = candidates(&grid, &mask, &written, areas);
    let rows = captions(lines, areas);
    missed(&grid, &mut parts, &mask, lines, areas);
    let parts = parts.into_iter().map(|part| tidied(&grid, part, paper));
    let mut parts = slotted(&grid, parts.collect(), &rows, lines);
    for area in areas.iter().filter(|area| area.kind == Kind::Chart) {
        chart(&grid, &mut parts, &ground, area);
    }
    parts.sort_by_key(|part| (part.bounds.y0, part.bounds.x0));
    let painted = painted(&grid, &mut parts, &ground, &on_paint, lines, areas);
    restored(&grid, &mut parts, &hidden);
    let page = grid.width * grid.height;
    let silent = !lines.iter().any(|line| line.confidence >= READ);
    let all = parts
        .iter()
        .map(|part| part.bounds)
        .reduce(|a, b| a.union(&b));
    let dark = paper.iter().all(|&c| c < 110);
    let whole = all.is_some_and(|all| {
        let wide = |share: usize| all.size() * 100 > page * share;
        wide(90) && parts.len() == 1 || silent && (wide(60) || dark && wide(20))
    });
    if whole {
        for line in lines {
            line.place = Place::Inside(0);
        }
        return Ok(vec![Picture {
            whole: true,
            ..Picture::new(image, 0.0, 0.0)?
        }]);
    }
    let rects: Vec<Rect> = parts.iter().map(|part| grid.rect(&part.bounds)).collect();
    let places = places(&rects, &rows, &painted, lines, areas);
    for (line, place) in lines.iter_mut().zip(places) {
        line.place = place;
    }
    let erased: Vec<bool> = ground.iter().zip(&mask).map(|(a, b)| *a && !b).collect();
    let mut written = vec![false; mask.len()];
    for line in lines.iter() {
        if !matches!(line.place, Place::Inside(_)) {
            for cell in grid.cells(grid.bounds(&line.rect, 0.0)) {
                written[cell] = line.confidence > PLAUSIBLE || written[cell];
            }
        }
    }
    let cuts = parts
        .iter()
        .map(|part| cut(&grid, image, part, &erased, &written, paper));
    cuts.collect()
}
