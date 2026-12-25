use std::io::Read;
use std::sync::Once;

use avif_decode::{Decoder, Image};
use avif_parse::AvifData;
use image::error::{DecodingError, ImageFormatHint};
use image::hooks::{register_decoding_hook, register_format_detection_hook};
use image::{ColorType, ImageDecoder, ImageError, ImageFormat, ImageResult};

struct Avif {
    bytes: Vec<u8>,
    size: (u32, u32),
}

fn broken(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ImageError {
    ImageError::Decoding(DecodingError::new(ImageFormatHint::Exact(ImageFormat::Avif), error))
}

impl Avif {
    fn new(mut reader: impl Read) -> ImageResult<Self> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        let picture = AvifData::from_reader(&mut bytes.as_slice()).map_err(broken)?;
        let about = picture.primary_item_metadata().map_err(broken)?;
        let size = (about.max_frame_width.get(), about.max_frame_height.get());
        Ok(Self { bytes, size })
    }
}

fn fill<P: Copy>(pixels: imgref::ImgVec<P>, buffer: &mut [u8], rgba: impl Fn(P) -> [u8; 4]) {
    for (pixel, out) in pixels.pixels().zip(buffer.as_chunks_mut().0) {
        *out = rgba(pixel);
    }
}

impl ImageDecoder for Avif {
    fn dimensions(&self) -> (u32, u32) {
        self.size
    }

    fn color_type(&self) -> ColorType {
        ColorType::Rgba8
    }

    fn read_image(self, buffer: &mut [u8]) -> ImageResult<()> {
        let decoder = Decoder::from_avif(&self.bytes).map_err(|error| broken(error.to_string()))?;
        let image = decoder.to_image().map_err(|error| broken(error.to_string()))?;
        let (width, height) = match &image {
            Image::Rgb8(pixels) => (pixels.width(), pixels.height()),
            Image::Rgba8(pixels) => (pixels.width(), pixels.height()),
            Image::Rgb16(pixels) => (pixels.width(), pixels.height()),
            Image::Rgba16(pixels) => (pixels.width(), pixels.height()),
            Image::Gray8(pixels) => (pixels.width(), pixels.height()),
            Image::Gray16(pixels) => (pixels.width(), pixels.height()),
        };
        if (width as u32, height as u32) != self.size {
            return Err(broken("the picture has another size than it says"));
        }
        let high = |value: u16| (value >> 8) as u8;
        match image {
            Image::Rgb8(pixels) => fill(pixels, buffer, |p| [p.r, p.g, p.b, 255]),
            Image::Rgba8(pixels) => fill(pixels, buffer, |p| [p.r, p.g, p.b, p.a]),
            Image::Rgb16(pixels) => fill(pixels, buffer, |p| [high(p.r), high(p.g), high(p.b), 255]),
            Image::Rgba16(pixels) => fill(pixels, buffer, |p| [high(p.r), high(p.g), high(p.b), high(p.a)]),
            Image::Gray8(pixels) => fill(pixels, buffer, |p| [p.value(), p.value(), p.value(), 255]),
            Image::Gray16(pixels) => fill(pixels, buffer, |p| {
                [high(p.value()), high(p.value()), high(p.value()), 255]
            }),
        }
        Ok(())
    }

    fn read_image_boxed(self: Box<Self>, buffer: &mut [u8]) -> ImageResult<()> {
        (*self).read_image(buffer)
    }
}

pub fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        jxl_oxide::integration::register_image_decoding_hook();
        register_decoding_hook("avif".into(), Box::new(|reader| Ok(Box::new(Avif::new(reader)?))));
        for start in [b"\0\0\0\0ftypavif", b"\0\0\0\0ftypavis", b"\0\0\0\0ftypmif1"] {
            register_format_detection_hook("avif".into(), start, Some(b"\0\0\0\0"));
        }
    });
}
