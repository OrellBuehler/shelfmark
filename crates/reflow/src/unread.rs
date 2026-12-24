use image::RgbImage;

use crate::pictures::Picture;
use crate::text::{Area, Kind, Line, Rect};

const CELLS: u32 = 280;
const BUSY: u8 = 48;
const SURE: f32 = 0.5;
const REACH: usize = 2;
const TALL: std::ops::RangeInclusive<usize> = 4..=40;
const WIDE: usize = 8;
const FILLED: f32 = 0.35;
const EDGE: f32 = 0.1;
const STROKES: usize = 5;

fn strokes(image: &RgbImage, rect: &Rect, least: usize) -> usize {
    let light = |x: u32, y: u32| image.get_pixel(x, y).0[1];
    let row = |part: u32| {
        let (top, bottom) = (rect.y0 as u32, rect.y1 as u32);
        let y = top + (bottom - top) * part / 6;
        let row = (rect.x0 as u32..rect.x1 as u32).map(move |x| light(x, y));
        let (low, high) = row
            .clone()
            .fold((u8::MAX, 0), |(low, high), v| (low.min(v), high.max(v)));
        let middle = low / 2 + high / 2;
        let row: Vec<bool> = row.map(|v| v > middle).collect();
        match high - low > BUSY {
            true => row
                .chunk_by(|a, b| a == b)
                .filter(|run| run.len() >= least)
                .count(),
            false => 0,
        }
    };
    let mut rows = [1, 2, 3, 4, 5].map(row);
    rows.sort_unstable();
    rows[2]
}

pub(crate) fn unread(
    image: &RgbImage,
    lines: &[Line],
    areas: &[Area],
    pictures: &[Picture],
) -> Vec<Rect> {
    let cell = (image.width().min(image.height()) / CELLS).max(1);
    let (width, height) = (
        (image.width() / cell) as usize,
        (image.height() / cell) as usize,
    );
    let busy = |x: u32, y: u32| {
        let (mut low, mut high) = (u8::MAX, 0);
        for y in y * cell..=((y + 1) * cell).min(image.height() - 1) {
            for x in x * cell..=((x + 1) * cell).min(image.width() - 1) {
                let light = image.get_pixel(x, y).0[1];
                (low, high) = (low.min(light), high.max(light));
            }
        }
        high - low > BUSY
    };
    let mut open: Vec<bool> = (0..height as u32)
        .flat_map(|y| (0..width as u32).map(move |x| (x, y)))
        .map(|(x, y)| busy(x, y))
        .collect();
    let cells = |rect: &Rect, pad: f32| {
        let side = |at: f32, most: usize| ((at / cell as f32).max(0.0) as usize).min(most);
        let across = side(rect.x0 - pad, width)..side(rect.x1 + pad + cell as f32, width);
        let down = side(rect.y0 - pad, height)..side(rect.y1 + pad + cell as f32, height);
        down.flat_map(move |y| across.clone().map(move |x| y * width + x))
    };
    let says = |area: &&Area| !area.kind.is_picture() && area.kind != Kind::Number;
    let text = || areas.iter().filter(says);
    let mut shown = vec![false; open.len()];
    for picture in pictures {
        cells(&picture.rect, cell as f32).for_each(|at| shown[at] = true);
    }
    for area in text() {
        cells(&area.rect, 0.0).for_each(|at| shown[at] = false);
    }
    for line in lines.iter().filter(|line| line.confidence >= SURE) {
        cells(&line.rect, cell as f32).for_each(|at| shown[at] = true);
    }
    for (open, shown) in open.iter_mut().zip(shown) {
        *open &= !shown;
    }
    let mut found: Vec<(Option<usize>, Rect)> = Vec::new();
    for start in 0..open.len() {
        if !std::mem::take(&mut open[start]) {
            continue;
        }
        let mut cells = vec![(start % width, start / width)];
        let mut at = 0;
        while at < cells.len() {
            let (x, y) = cells[at];
            for y in y.saturating_sub(REACH)..(y + REACH + 1).min(height) {
                for x in x.saturating_sub(REACH)..(x + REACH + 1).min(width) {
                    if std::mem::take(&mut open[y * width + x]) {
                        cells.push((x, y));
                    }
                }
            }
            at += 1;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0, 0);
        for &(x, y) in &cells {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
        let filled = cells.len() as f32 / ((x1 - x0) * (y1 - y0)) as f32;
        if TALL.contains(&(y1 - y0)) && x1 - x0 >= WIDE && filled >= FILLED {
            let side = |cells: usize| (cells as u32 * cell) as f32;
            let rect = Rect {
                x0: side(x0),
                y0: side(y0),
                x1: side(x1),
                y1: side(y1),
            };
            let strokes = strokes(image, &rect, cell as usize / 2);
            if strokes >= STROKES && strokes * (y1 - y0) >= x1 - x0 {
                let (_, y) = rect.center();
                let side = image.height() as f32;
                let edge = y < side * EDGE || y > side * (1.0 - EDGE);
                let home = text().position(|area| area.rect.contains(rect.center()));
                let same = |other: &&mut (Option<usize>, Rect)| home.is_some() && other.0 == home;
                match found.iter_mut().find(same) {
                    Some((_, other)) => *other = other.union(&rect),
                    None if home.is_none() && edge => {}
                    None => found.push((home, rect)),
                }
            }
        }
    }
    found.into_iter().map(|(_, rect)| rect).collect()
}
