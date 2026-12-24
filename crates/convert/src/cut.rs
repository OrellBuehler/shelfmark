use ::image::{DynamicImage, GrayImage, RgbImage};

use crate::image;

const SAMPLE: usize = 24;
const MIN_HEIGHT: u32 = 400;
const WIDEST: f32 = 0.85;
const FEWEST_RUNS: usize = 4;
const INK: u8 = 200;
const TARGET_WIDTH: f32 = 1200.0;
const MAX_ENLARGE: f32 = 2.5;
const TALLEST: f32 = 1.2;
const QUALITY: u8 = 85;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    top: u32,
    bottom: u32,
    left: u32,
    right: u32,
}

impl Run {
    fn width(&self) -> u32 {
        self.right - self.left
    }

    fn height(&self) -> u32 {
        self.bottom - self.top
    }

    fn join(&self, other: &Run) -> Run {
        Run {
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
            left: self.left.min(other.left),
            right: self.right.max(other.right),
        }
    }
}

pub struct Shape {
    left: f32,
    width: f32,
    number_row: Option<f32>,
}

pub struct Piece {
    pub data: Vec<u8>,
    pub ext: &'static str,
    pub percent: u32,
}

#[derive(Default)]
pub struct Page {
    pub pieces: Vec<Piece>,
    pub starts_low: bool,
    pub ends_high: bool,
}

struct Sampled {
    width: f32,
    height: f32,
    runs: Vec<Run>,
    content: Run,
    columns: bool,
}

pub fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let share = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work = &work;
        let running: Vec<_> = items
            .chunks(share)
            .map(|part| scope.spawn(move || part.iter().map(work).collect::<Vec<R>>()))
            .collect();
        running
            .into_iter()
            .flat_map(|thread| match thread.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    })
}

fn runs(img: &GrayImage) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut open = false;
    for (y, row) in img.rows().enumerate() {
        let ink = |p: &::image::Luma<u8>| p.0[0] < INK;
        let mut inked = row
            .enumerate()
            .filter(|(_, p)| ink(p))
            .map(|(x, _)| x as u32);
        let Some(left) = inked.next() else {
            open = false;
            continue;
        };
        let line = Run {
            top: y as u32,
            bottom: y as u32 + 1,
            left,
            right: inked.last().unwrap_or(left) + 1,
        };
        match out.last_mut() {
            Some(last) if open => *last = last.join(&line),
            _ => out.push(line),
        }
        open = true;
    }
    out
}

fn extent(runs: &[Run]) -> Option<Run> {
    runs.iter().copied().reduce(|a, b| a.join(&b))
}

fn quantile<T: Copy + PartialOrd>(mut values: Vec<T>, at: f32) -> Option<T> {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let last = values.len().checked_sub(1)?;
    values.get((last as f32 * at).round() as usize).copied()
}

fn has_columns(img: &GrayImage, content: &Run) -> bool {
    let third = content.width() / 3;
    let (from, to) = (content.left + third, content.right - third);
    let least = (img.width() / 60).max(4);
    let few = content.height() / 50;
    let mut blank = 0;
    (from..to).any(|x| {
        let inked = (content.top..content.bottom)
            .filter(|&y| img.get_pixel(x, y).0[0] < INK)
            .count();
        blank = if inked as u32 <= few { blank + 1 } else { 0 };
        blank >= least
    })
}

fn is_page_number(runs: &[Run], width: f32, height: f32) -> bool {
    runs.len() > 1
        && runs.last().is_some_and(|last| {
            last.height() as f32 <= height * 0.03
                && last.width() as f32 <= width * 0.08
                && last.top as f32 >= height * 0.8
        })
}

pub fn sample(count: usize) -> Vec<usize> {
    let taken = SAMPLE.min(count);
    (0..taken)
        .map(|i| (2 * i + 1) * count / (2 * taken))
        .collect()
}

fn look(data: &[u8]) -> Option<Option<Sampled>> {
    let img = image::flatten(image::decode(data)?).to_luma8();
    let runs = runs(&img);
    Some(extent(&runs).map(|content| Sampled {
        width: img.width() as f32,
        height: img.height() as f32,
        columns: has_columns(&img, &content),
        content,
        runs,
    }))
}

pub fn shape(pages: &[Vec<u8>]) -> Option<Shape> {
    let looked: Vec<Option<Sampled>> = in_parallel(pages, |data| look(data))
        .into_iter()
        .collect::<Option<_>>()?;
    let pages: Vec<Sampled> = looked.into_iter().flatten().collect();
    let median = |of: &dyn Fn(&Sampled) -> f32| quantile(pages.iter().map(of).collect(), 0.5);
    if median(&|p| p.height / p.width)? < 1.05
        || median(&|p| p.height)? < MIN_HEIGHT as f32
        || median(&|p| p.runs.len() as f32)? < FEWEST_RUNS as f32
        || median(&|p| p.content.width() as f32 / p.width)? > WIDEST
        || pages.iter().filter(|p| p.columns).count() * 3 > pages.len()
    {
        return None;
    }
    let wide: Vec<(f32, f32)> = pages
        .iter()
        .flat_map(|p| {
            p.runs
                .iter()
                .map(|r| (r.left as f32 / p.width, r.width() as f32 / p.width))
        })
        .filter(|(_, width)| *width > 0.4)
        .collect();
    let rows: Vec<f32> = pages
        .iter()
        .filter(|p| is_page_number(&p.runs, p.width, p.height))
        .filter_map(|p| Some(p.runs.last()?.bottom as f32 / p.height))
        .collect();
    let number_row = quantile(rows.clone(), 0.5).filter(|row| {
        let same = rows.iter().filter(|r| (*r - row).abs() < 0.01).count();
        same >= 3 && same * 5 >= pages.len()
    });
    Some(Shape {
        left: quantile(wide.iter().map(|w| w.0).collect(), 0.25)?,
        width: quantile(wide.iter().map(|w| w.1).collect(), 0.9)?,
        number_row,
    })
}

fn blocks(runs: &[Run], left: u32, width: u32) -> Vec<Run> {
    let inset = left + width / 30;
    let mut joined: Vec<Run> = Vec::new();
    for run in runs {
        match joined.last_mut() {
            Some(last)
                if last.left > inset
                    && run.left > inset
                    && run.top - last.bottom < width / 12
                    && run.bottom - last.top <= width =>
            {
                *last = last.join(run)
            }
            _ => joined.push(*run),
        }
    }
    let mut out: Vec<Run> = Vec::new();
    for run in joined {
        match out.last_mut() {
            Some(last) if run.bottom - last.top <= width / 5 => *last = last.join(&run),
            _ => out.push(run),
        }
    }
    out
}

fn four_bit_png(img: &GrayImage) -> Option<Vec<u8>> {
    let level = |v: u8| ((v as u16 * 15 + 127) / 255) as u8;
    let packed: Vec<u8> = img
        .as_raw()
        .chunks_exact(img.width() as usize)
        .flat_map(|row| row.chunks(2))
        .map(|pair| level(pair[0]) << 4 | pair.get(1).map_or(0, |&v| level(v)))
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, img.width(), img.height());
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Four);
    encoder.set_compression(png::Compression::Balanced);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&packed).ok()?;
    writer.finish().ok()?;
    Some(out)
}

fn is_gray(img: &DynamicImage) -> bool {
    !img.color().has_color()
        || img.to_rgb8().pixels().all(|p| {
            let [r, g, b] = p.0;
            r.max(g).max(b) - r.min(g).min(b) <= 24
        })
}

fn is_line_art(img: &GrayImage) -> bool {
    let shaded = img.pixels().filter(|p| (48..208).contains(&p.0[0])).count();
    shaded * 4 < img.as_raw().len()
}

fn taps(from: u32, to: u32) -> Vec<([usize; 4], [f32; 4])> {
    let last = from as isize - 1;
    (0..to)
        .map(|i| {
            let at = ((i as f32 + 0.5) * from as f32 / to as f32 - 0.5).max(0.0);
            let base = at.floor();
            let t = at - base;
            let near = [-1, 0, 1, 2].map(|d| (base as isize + d).clamp(0, last) as usize);
            let weights = [
                ((2.0 - t) * t - 1.0) * t / 2.0,
                ((3.0 * t - 5.0) * t * t + 2.0) / 2.0,
                ((4.0 - 3.0 * t) * t + 1.0) * t / 2.0,
                (t - 1.0) * t * t / 2.0,
            ];
            (near, weights)
        })
        .collect()
}

fn enlarge(raw: &[u8], from: (u32, u32), to: (u32, u32), channels: usize) -> Vec<u8> {
    let across = taps(from.0, to.0);
    let stride = to.0 as usize * channels;
    let mut wide = Vec::with_capacity(stride * from.1 as usize);
    for row in raw.chunks_exact(from.0 as usize * channels) {
        for (near, weights) in &across {
            for c in 0..channels {
                let value = |i: usize| row[near[i] * channels + c] as f32 * weights[i];
                wide.push(value(0) + value(1) + value(2) + value(3));
            }
        }
    }
    let mut out = Vec::with_capacity(stride * to.1 as usize);
    for (near, w) in taps(from.1, to.1) {
        let [a, b, c, d] = near.map(|y| &wide[y * stride..(y + 1) * stride]);
        let rows = a.iter().zip(b).zip(c).zip(d);
        out.extend(
            rows.map(|(((a, b), c), d)| (a * w[0] + b * w[1] + c * w[2] + d * w[3] + 0.5) as u8),
        );
    }
    out
}

fn enlarged(img: DynamicImage, scale: f32) -> Option<DynamicImage> {
    let from = (img.width(), img.height());
    let grown = |side: u32| (side as f32 * scale).round() as u32;
    let to = (grown(from.0), grown(from.1));
    Some(match img {
        DynamicImage::ImageLuma8(gray) => {
            GrayImage::from_raw(to.0, to.1, enlarge(gray.as_raw(), from, to, 1))?.into()
        }
        other => {
            let rgb = other.to_rgb8();
            RgbImage::from_raw(to.0, to.1, enlarge(rgb.as_raw(), from, to, 3))?.into()
        }
    })
}

fn piece(cut: DynamicImage, scale: f32) -> Option<Piece> {
    let percent = 100.0 * TALLEST * cut.width() as f32 / cut.height() as f32;
    let cut = if scale > 1.05 {
        enlarged(cut, scale)?
    } else {
        cut
    };
    let (data, ext) = match &cut {
        DynamicImage::ImageLuma8(gray) if is_line_art(gray) => (four_bit_png(gray)?, "png"),
        other => (image::encode_jpeg(other, QUALITY)?, "jpg"),
    };
    Some(Piece {
        data,
        ext,
        percent: percent.clamp(1.0, 100.0) as u32,
    })
}

pub fn cut_page(data: &[u8], shape: &Shape) -> Option<Page> {
    let img = image::flatten(image::decode(data)?);
    let gray = img.to_luma8();
    let (w, h) = gray.dimensions();
    let (wide, high) = (w as f32, h as f32);
    let mut runs = runs(&gray);
    if let (Some(row), Some(last)) = (shape.number_row, runs.last())
        && is_page_number(&runs, wide, high)
        && (last.bottom as f32 / high - row).abs() < 0.01
    {
        runs.pop();
    }
    let Some(content) = extent(&runs) else {
        return Some(Page::default());
    };
    let img = if is_gray(&img) {
        DynamicImage::ImageLuma8(gray)
    } else {
        img
    };
    let pad = (wide * 0.01).ceil() as u32;
    let width = ((shape.width * wide) as u32 + 2 * pad).min(w);
    let lefts: Vec<u32> = runs
        .iter()
        .filter(|r| r.width() * 4 > width * 3)
        .map(|r| r.left)
        .collect();
    let usual = (shape.left * wide) as u32;
    let left = if lefts.len() > 1 {
        quantile(lefts, 0.25).unwrap_or(usual)
    } else {
        usual
    };
    let from = left.saturating_sub(pad).min(w - width);
    let scale = (TARGET_WIDTH / width as f32).clamp(1.0, MAX_ENLARGE);
    let blocks = blocks(&runs, left, width);
    let pieces = blocks.iter().enumerate().map(|(i, block)| {
        let above = i.checked_sub(1).map_or(0, |i| blocks[i].bottom);
        let below = blocks.get(i + 1).map_or(h, |next| next.top);
        let edge = |gap: u32| (gap / 2).min(2);
        let top = block.top - edge(block.top - above);
        let bottom = below - edge(below - block.bottom);
        let bottom = bottom.min(block.bottom + width / 12);
        let start = from.min(block.left.saturating_sub(pad));
        let end = (from + width).max(block.right + pad).min(w);
        piece(img.crop_imm(start, top, end - start, bottom - top), scale)
    });
    Some(Page {
        pieces: pieces.collect::<Option<_>>()?,
        starts_low: content.top as f32 > high * 0.25,
        ends_high: (content.bottom as f32) < high * 0.6,
    })
}
