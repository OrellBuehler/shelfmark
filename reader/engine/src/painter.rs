use std::sync::Arc;

use anyrender::filters::FilterEffect;
use anyrender::{
    AntiAliasing, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode, NonUniformRoundedRect, NormalizedCoord,
    Paint, PaintRef, PaintScene, RenderContext,
};
use kurbo::{Affine, Shape, Stroke, Vec2};
use peniko::color::DynamicColor;
use peniko::{BlendMode, Blob, Color, Fill, FontData, Gradient, ImageAlphaType, ImageData, ImageFormat, StyleRef};

use crate::upright::{Upright, is_sideways};

type Matrix = [f32; 20];

pub struct Painter<'a, S> {
    scene: &'a mut S,
    upright: &'a Upright,
    base: Affine,
    layers: Vec<Option<Matrix>>,
}

enum Changed {
    Gradient(Gradient),
    Image(ImageData),
}

fn matrix(filter: &Filter) -> Option<Matrix> {
    let mut result: Option<Matrix> = None;
    for node in filter.nodes() {
        let FilterEffect::ColorMatrix(next) = &node.effect else {
            return None;
        };
        result = Some(result.map_or(next.0, |first| join(&first, &next.0)));
    }
    result
}

fn join(first: &Matrix, second: &Matrix) -> Matrix {
    std::array::from_fn(|index| {
        let (row, column) = (index / 5 * 5, index % 5);
        let sum: f32 = (0..4).map(|n| second[row + n] * first[n * 5 + column]).sum();
        sum + if column == 4 { second[row + 4] } else { 0.0 }
    })
}

fn apply(matrix: &Matrix, color: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|channel| {
        let row = &matrix[channel * 5..channel * 5 + 5];
        let sum: f32 = (0..4).map(|n| row[n] * color[n]).sum();
        (sum + row[4]).clamp(0.0, 1.0)
    })
}

fn tint_image(matrix: &Matrix, image: &ImageData) -> ImageData {
    let mut pixels = image.data.data().to_vec();
    let premultiplied = image.alpha_type == ImageAlphaType::AlphaPremultiplied;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if image.format == ImageFormat::Bgra8 {
            pixel.swap(0, 2);
        }
        let mut color = [0, 1, 2, 3].map(|n| pixel[n] as f32 / 255.0);
        let alpha = color[3];
        if premultiplied && alpha > 0.0 {
            color = [color[0] / alpha, color[1] / alpha, color[2] / alpha, alpha];
        }
        let color = apply(matrix, color);
        for (value, channel) in pixel.iter_mut().zip(color) {
            *value = (channel * 255.0).round() as u8;
        }
    }
    ImageData {
        data: Blob::new(Arc::new(pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        ..*image
    }
}

impl<'a, S: PaintScene> Painter<'a, S> {
    pub fn new(scene: &'a mut S, upright: &'a Upright, height: u32) -> Self {
        Self {
            scene,
            upright,
            base: upright.turn.map_or(Affine::IDENTITY, |turn| turn.back(height as f64)),
            layers: Vec::new(),
        }
    }

    fn matrix(&self) -> Option<Matrix> {
        self.layers.last().copied().flatten()
    }

    fn color(&self, color: Color) -> Color {
        self.matrix()
            .map_or(color, |matrix| Color::new(apply(&matrix, color.components)))
    }

    fn change(&self, paint: &PaintRef<'_>) -> Option<Changed> {
        let matrix = self.matrix()?;
        match paint {
            Paint::Gradient(gradient) => {
                let mut gradient = (*gradient).clone();
                for stop in gradient.stops.0.iter_mut() {
                    let color: Color = stop.color.to_alpha_color();
                    stop.color = DynamicColor::from_alpha_color(self.color(color));
                }
                Some(Changed::Gradient(gradient))
            }
            Paint::Image(brush) => Some(Changed::Image(tint_image(&matrix, brush.image))),
            _ => None,
        }
    }

    fn paint<'b>(&self, paint: PaintRef<'b>, changed: &'b Option<Changed>) -> PaintRef<'b> {
        match (paint, changed) {
            (Paint::Solid(color), _) => Paint::Solid(self.color(color)),
            (_, Some(Changed::Gradient(gradient))) => Paint::Gradient(gradient),
            (Paint::Image(mut brush), Some(Changed::Image(image))) => {
                brush.image = image;
                Paint::Image(brush)
            }
            (paint, _) => paint,
        }
    }
}

impl<S: PaintScene> RenderContext for Painter<'_, S> {}

impl<S: PaintScene> PaintScene for Painter<'_, S> {
    fn reset(&mut self) {
        self.layers.clear();
        self.scene.reset();
    }

    fn push_layer(
        &mut self,
        fill: Fill,
        blend: impl Into<BlendMode>,
        alpha: f32,
        transform: Affine,
        clip: &impl Shape,
        filter: Option<Arc<Filter>>,
        backdrop_filter: Option<Arc<Filter>>,
    ) {
        let own = filter.as_deref().and_then(matrix);
        let outer = self.matrix();
        self.layers.push(match (own, outer) {
            (Some(own), Some(outer)) => Some(join(&own, &outer)),
            (own, outer) => own.or(outer),
        });
        let filter = filter.filter(|_| own.is_none());
        self.scene
            .push_layer(fill, blend, alpha, self.base * transform, clip, filter, backdrop_filter);
    }

    fn push_clip_layer(&mut self, fill: Fill, transform: Affine, clip: &impl Shape) {
        self.layers.push(self.matrix());
        self.scene.push_clip_layer(fill, self.base * transform, clip);
    }

    fn push_mask_layer(&mut self, fill: Fill, mode: MaskMode, transform: Affine, clip: &impl Shape) {
        self.layers.push(None);
        self.scene.push_mask_layer(fill, mode, self.base * transform, clip);
    }

    fn pop_layer(&mut self) {
        self.layers.pop();
        self.scene.pop_layer();
    }

    fn stroke<'a>(
        &mut self,
        style: &Stroke,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        let brush = brush.into();
        let changed = self.change(&brush);
        let brush = self.paint(brush, &changed);
        self.scene.stroke(
            style,
            self.base * transform,
            brush,
            brush_transform,
            shape,
            anti_aliasing,
        );
    }

    fn fill<'a>(
        &mut self,
        style: Fill,
        transform: Affine,
        brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>,
        shape: &impl Shape,
        anti_aliasing: AntiAliasing,
    ) {
        let brush = brush.into();
        let changed = self.change(&brush);
        let brush = self.paint(brush, &changed);
        self.scene.fill(
            style,
            self.base * transform,
            brush,
            brush_transform,
            shape,
            anti_aliasing,
        );
    }

    fn draw_glyphs<'a, 's: 'a>(
        &'s mut self,
        font: &'a FontData,
        font_size: f32,
        pixel_snap: GlyphPixelSnap,
        normalized_coords: &'a [NormalizedCoord],
        embolden: Vec2,
        style: impl Into<StyleRef<'a>>,
        brush: impl Into<PaintRef<'a>>,
        brush_alpha: f32,
        transform: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        anti_aliasing: AntiAliasing,
    ) {
        let brush = match brush.into() {
            Paint::Solid(color) => Paint::Solid(self.color(color)),
            brush => brush,
        };
        if self.upright.turn.is_none() {
            return self.scene.draw_glyphs(
                font,
                font_size,
                pixel_snap,
                normalized_coords,
                embolden,
                style,
                brush,
                brush_alpha,
                transform,
                glyph_transform,
                glyphs,
                anti_aliasing,
            );
        }
        let style: StyleRef<'a> = style.into();
        let sideways = matches!(brush, Paint::Solid(color) if is_sideways(color));
        for (turned, glyphs) in self.upright.sort(font, font_size, sideways, glyphs) {
            self.scene.draw_glyphs(
                font,
                font_size,
                pixel_snap,
                normalized_coords,
                embolden,
                style,
                brush.clone(),
                brush_alpha,
                self.base * transform * turned,
                glyph_transform,
                glyphs.iter().copied(),
                anti_aliasing,
            );
        }
    }

    fn draw_box_shadow(
        &mut self,
        transform: Affine,
        box_shape: &NonUniformRoundedRect,
        offset: Vec2,
        spread: f64,
        std_dev: f64,
        color: Color,
        kind: BoxShadowKind,
    ) {
        let color = self.color(color);
        self.scene
            .draw_box_shadow(self.base * transform, box_shape, offset, spread, std_dev, color, kind);
    }
}
