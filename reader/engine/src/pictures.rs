use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use blitz_dom::node::{ImageData, RasterImageData, SpecialElementData};
use blitz_dom::{BaseDocument, LocalName, NodeId};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};
use url::Url;

use crate::book::Book;
use crate::container;
use crate::embeds::DENSITY;
use crate::fixes::all;
use crate::settings::Screen;
use crate::turn::Turn;

const MAX_PIXELS: u64 = 50_000_000;
const KEEP: usize = 64 * 1024 * 1024;

#[derive(Default)]
pub struct Pictures {
    turn: Option<Turn>,
    nodes: Vec<(NodeId, String)>,
    decoded: Vec<(String, RasterImageData)>,
}

fn decoder(bytes: &[u8]) -> Option<(impl ImageDecoder + '_, Orientation)> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Some((decoder, orientation))
}

pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let (decoder, orientation) = decoder(bytes)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width as u64 * height as u64 > MAX_PIXELS {
        return None;
    }
    let turned = matches!(
        orientation,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    Some(if turned { (height, width) } else { (width, height) })
}

pub fn decode(bytes: &[u8], screen: Screen, turn: Option<Turn>) -> Option<RasterImageData> {
    let (decoder, orientation) = decoder(bytes)?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    if let Some(turn) = turn {
        picture = turn.picture(picture);
    }
    let factor = (picture.width() / screen.width.max(1)).min(picture.height() / screen.height.max(1));
    if factor >= 2 {
        picture = picture.thumbnail(picture.width() / factor, picture.height() / factor);
    }
    let picture = picture.into_rgba8();
    Some(RasterImageData::new(
        picture.width(),
        picture.height(),
        Arc::new(picture.into_raw()),
    ))
}

fn set(doc: &mut BaseDocument, node: NodeId, image: ImageData) {
    if let Some(element) = doc.get_node_mut(node).and_then(|node| node.element_data_mut()) {
        element.special_data = SpecialElementData::Image(Box::new(image));
    }
}

fn source(doc: &BaseDocument, id: NodeId) -> Option<Url> {
    let element = doc.get_node(id)?.element_data()?;
    let attribute = element
        .attrs()
        .iter()
        .find(|a| matches!(&*a.name.local, "src" | "href" | "xlink:href"))?;
    container::resolve(&container::path(doc.base_url()).unwrap_or_default(), &attribute.value)
}

pub fn drawn(doc: &BaseDocument) -> HashSet<String> {
    let nodes = all(doc, "image, feImage").into_iter();
    nodes
        .filter_map(|id| source(doc, id).map(|url| url.to_string()))
        .collect()
}

impl Pictures {
    pub fn find(doc: &mut BaseDocument, book: &Book, turn: Option<Turn>) -> (Self, HashSet<String>) {
        let drawings = drawn(doc);
        let mut sizes: HashMap<String, Option<(u32, u32)>> = HashMap::new();
        let mut found = Vec::new();
        for id in all(doc, "img") {
            let Some(url) = source(doc, id).filter(|url| !drawings.contains(url.as_str())) else {
                continue;
            };
            let Some(path) = container::path(&url).map(|path| book.package.replacement(path)) else {
                continue;
            };
            let size = *sizes
                .entry(url.to_string())
                .or_insert_with(|| size(&book.container.read(&path).ok()?));
            if let Some((width, height)) = size {
                let (width, height) = if turn.is_some() {
                    (height, width)
                } else {
                    (width, height)
                };
                let density = doc
                    .get_node(id)
                    .and_then(|node| node.element_data()?.attr_parsed(LocalName::from(DENSITY)));
                let scaled = |size: u32| (size as f32 / density.unwrap_or(1.0)).round().max(1.0) as u32;
                found.push((id, path, (scaled(width), scaled(height))));
            }
        }
        let mut nodes = Vec::new();
        for (id, path, (width, height)) in found {
            let empty = RasterImageData::new(width, height, Arc::new(Vec::new()));
            set(doc, id, ImageData::Raster(empty));
            nodes.push((id, path));
        }
        let known = sizes.into_iter().filter(|(_, size)| size.is_some()).map(|(url, _)| url);
        let pictures = Self {
            turn,
            nodes,
            decoded: Vec::new(),
        };
        (pictures, known.collect())
    }

    pub fn hide_all(&self, doc: &mut BaseDocument) {
        for (id, _) in &self.nodes {
            set(doc, *id, ImageData::None);
        }
    }

    pub fn hide(doc: &mut BaseDocument, shown: Vec<NodeId>) {
        for id in shown {
            set(doc, id, ImageData::None);
        }
    }

    pub fn show(&mut self, doc: &mut BaseDocument, book: &Book, screen: Screen, top: f32, bottom: f32) -> Vec<NodeId> {
        let mut shown = Vec::new();
        for (id, path) in &self.nodes {
            let Some(node) = doc.get_node(*id) else {
                continue;
            };
            let from = node.absolute_position(0.0, 0.0).y;
            if from >= bottom || from + node.final_layout().size.height <= top {
                continue;
            }
            let image = match self.decoded.iter().position(|(known, _)| known == path) {
                Some(index) => self.decoded.remove(index).1,
                None => {
                    let bytes = book.container.read(path).ok();
                    let Some(image) = bytes.and_then(|bytes| decode(&bytes, screen, self.turn)) else {
                        continue;
                    };
                    image
                }
            };
            self.decoded.insert(0, (path.clone(), image.clone()));
            set(doc, *id, ImageData::Raster(image));
            shown.push(*id);
        }
        let mut size = 0;
        let mut count = 0;
        self.decoded.retain(|(_, image)| {
            size += image.data.data().len();
            count += 1;
            count <= shown.len() || size <= KEEP
        });
        shown
    }
}

pub fn shrink(pixels: Vec<u8>, from: usize, to: usize) -> Vec<u8> {
    if to >= from {
        return pixels;
    }
    let height = pixels.len() / 4 / from;
    let rows = (height * to / from).max(1);
    let parts = |count: usize, scale: f32, last: usize| -> Vec<(usize, f32, f32)> {
        let part = |at: usize| {
            let (start, end) = (at as f32 * scale, (at + 1) as f32 * scale);
            let first = (start as usize).min(last);
            let over = (end - (first + 1) as f32).max(0.0);
            (first, scale - over, over)
        };
        (0..count).map(part).collect()
    };
    let columns = parts(from, to as f32 / from as f32, to - 1);
    let lines = parts(height, rows as f32 / height as f32, rows - 1);
    let mut sums = vec![0.0f32; (to + 1) * (rows + 1) * 4];
    let mut line = vec![[0.0f32; 4]; to + 1];
    for (row, (first, here, over)) in pixels.chunks_exact(from * 4).zip(lines) {
        line.fill([0.0; 4]);
        for (pixel, (column, here, over)) in row.as_chunks::<4>().0.iter().zip(&columns) {
            for channel in 0..4 {
                let value = f32::from(pixel[channel]);
                line[*column][channel] += value * here;
                line[*column + 1][channel] += value * over;
            }
        }
        let (above, below) = sums[first * (to + 1) * 4..].split_at_mut((to + 1) * 4);
        for (index, value) in line.as_flattened().iter().enumerate() {
            above[index] += value * here;
            below[index] += value * over;
        }
    }
    let rows = sums.chunks_exact((to + 1) * 4).take(rows);
    rows.flat_map(|row| &row[..to * 4])
        .map(|value| (value + 0.5) as u8)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_by_averaging() {
        let pixels: Vec<u8> = [0, 100, 200, 100, 200, 0]
            .iter()
            .flat_map(|v| [*v, *v, *v, 255])
            .collect();
        assert_eq!(shrink(pixels.clone(), 3, 3), pixels);
        let small = shrink([pixels.clone(), pixels].concat(), 3, 1);
        assert_eq!(small, [100, 100, 100, 255]);
        let even = shrink([40, 80, 120, 255].repeat(107 * 251), 107, 33);
        assert_eq!(even, [40, 80, 120, 255].repeat(33 * 77));
    }
}
