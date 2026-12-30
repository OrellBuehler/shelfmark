use std::io::Cursor;
use std::path::Path;

use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::{self, LoadPdfError};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, crop_imm, resize};

use crate::digital::{self, Fonts, Text};
use crate::outline::{Mark, outline};
use crate::{Error, Result};

const DPI: f32 = 300.0;
const MAX_SIDE: f32 = 4000.0;
const COVER_HEIGHT: u32 = 1400;
const PREVIEW_HEIGHT: u32 = 2000;
const MARGIN: (f32, f32) = (0.05, 0.02);
const SHARP: u32 = 1200;

pub(crate) struct Pdf(hayro_syntax::Pdf);

fn scale(width: f32, height: f32) -> f32 {
    (DPI / 72.0).min(MAX_SIDE / width.max(height).max(1.0))
}

impl Pdf {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        match hayro_syntax::Pdf::new(std::fs::read(path)?) {
            Ok(pdf) if pdf.pages().is_empty() => Err(Error::Damaged),
            Ok(pdf) => Ok(Pdf(pdf)),
            Err(LoadPdfError::Decryption(_)) => Err(Error::Encrypted),
            Err(LoadPdfError::Invalid) => Err(Error::Damaged),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.0.pages().len()
    }

    pub(crate) fn outline(&self) -> Vec<Mark> {
        outline(&self.0)
    }

    pub(crate) fn fonts(&self) -> Fonts {
        Fonts::new(&self.0)
    }

    pub(crate) fn text(&self, index: usize, fonts: &Fonts, image: &RgbImage) -> Text {
        let page = &self.0.pages()[index];
        let (width, height) = page.render_dimensions();
        digital::text(digital::letters(page, scale(width, height), fonts), image)
    }

    pub(crate) fn plain(&self) -> Vec<String> {
        let cache = InterpreterCache::new();
        let pages = self.0.pages().iter();
        pages.map(|page| digital::plain(page, &cache)).collect()
    }

    pub(crate) fn render(&self, index: usize) -> RgbImage {
        let page = &self.0.pages()[index];
        let (width, height) = page.render_dimensions();
        let scale = scale(width, height);
        let pixmap = hayro::render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let data = pixmap.data();
        let width = u32::from(pixmap.width());
        RgbImage::from_fn(width, u32::from(pixmap.height()), |x, y| {
            let pixel = data[(y * width + x) as usize];
            image::Rgb([pixel.r, pixel.g, pixel.b])
        })
    }

    pub(crate) fn preview(&self, index: usize) -> Result<Vec<u8>> {
        jpeg(&self.render(index), PREVIEW_HEIGHT)
    }
}

pub(crate) fn cover(image: &RgbImage) -> Result<Vec<u8>> {
    jpeg(image, COVER_HEIGHT)
}

pub(crate) fn closeup(image: &RgbImage, [x0, y0, x1, y1]: &[f32; 4]) -> Result<Vec<u8>> {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let place = |at: f32, side: f32| (at.clamp(0.0, 1.0) * side) as u32;
    let (left, top) = (
        place(x0 - MARGIN.0, width).min(image.width() - 1),
        place(y0 - MARGIN.1, height).min(image.height() - 1),
    );
    let wide = place(x1 + MARGIN.0, width).saturating_sub(left).max(1);
    let high = place(y1 + MARGIN.1, height).saturating_sub(top).max(1);
    let part = crop_imm(image, left, top, wide, high).to_image();
    let part = match wide.max(high) < SHARP {
        true => resize(&part, wide * 2, high * 2, FilterType::CatmullRom),
        false => part,
    };
    jpeg(&part, SHARP)
}

pub(crate) fn jpeg(image: &RgbImage, height: u32) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    let small;
    let image = if image.height() > height {
        let width = (image.width() * height / image.height()).max(1);
        small = resize(image, width, height, FilterType::Triangle);
        &small
    } else {
        image
    };
    JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(image)
        .map_err(std::io::Error::other)?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_render_at_300_dpi_unless_they_are_huge() {
        assert_eq!(scale(612.0, 792.0), 300.0 / 72.0);
        assert_eq!(scale(2550.0, 4000.0), 1.0);
        assert!(scale(0.0, 0.0).is_finite());
    }
}
