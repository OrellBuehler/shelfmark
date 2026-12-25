use std::collections::HashMap;

use blitz_dom::{BaseDocument, CopyStyleGetters, LocalName, Node, NodeId};
use kurbo::{Affine, BezPath, Circle, Point, Shape, Vec2};
use peniko::color::parse_color;
use peniko::{Color, FontData};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use style::values::specified::text::{TextDecorationLine, TextTransformCase, TextUnderlinePosition};

use crate::chapter::{language, text_color};
use crate::fixes::{all, custom, name};
use crate::text::ChapterText;
use crate::turn::Turn;
use crate::upright::{SIDEWAYS, counter};

pub const COMBINED: &str = "data-combined";

fn value(node: &Node, property: &str) -> Option<String> {
    let value = custom(&*node.primary_styles()?, property)?;
    Some(value.to_ascii_lowercase())
}

pub fn is_combined(doc: &BaseDocument, node: NodeId) -> bool {
    doc.get_node(node)
        .is_some_and(|node| node.attr(LocalName::from(COMBINED)).is_some())
}

pub fn apply(doc: &mut BaseDocument, text: &mut ChapterText, turn: Option<Turn>) {
    if turn.is_some() {
        combine(doc, text);
        underline(doc, turn);
        orient(doc, text);
    }
    for ruby in all(doc, "span[data-ruby]") {
        let position = doc.get_node(ruby).and_then(|node| value(node, "ruby-position"));
        let under = position.is_some_and(|position| position.contains("under") || position.contains("after"));
        if under != (turn == Some(Turn::LeftToRight)) {
            doc.mutate().set_attribute(ruby, name("data-under"), "");
        }
    }
}

fn combine(doc: &mut BaseDocument, text: &mut ChapterText) {
    let mut whole = Vec::new();
    let mut digits = Vec::new();
    for segment in text.segments.iter().filter(|segment| !segment.drawn) {
        let parent = doc.get_node(segment.node).and_then(Node::parent_node);
        let Some((parent, value)) = parent.and_then(|node| Some((node.id, value(node, "text-combine")?))) else {
            continue;
        };
        if matches!(value.as_str(), "all" | "horizontal") {
            whole.push(parent);
            continue;
        }
        let Some(most) = value.strip_prefix("digits") else {
            continue;
        };
        let most = most.trim().parse().unwrap_or(2).clamp(2, 4);
        let content = &text.raw[segment.start..segment.start + segment.len];
        let mut start = None;
        for (at, c) in content.char_indices().chain([(content.len(), ' ')]) {
            if c.is_ascii_digit() {
                start.get_or_insert(at);
            } else if let Some(from) = start.take()
                && at - from <= most
            {
                digits.push(segment.start + from..segment.start + at);
            }
        }
    }
    whole.dedup();
    whole.extend(text.wrap(doc, &digits, "span").into_iter().map(|(wrapper, _)| wrapper));
    for node in whole {
        doc.mutate().set_attribute(node, name(COMBINED), "");
    }
}

fn underline(doc: &mut BaseDocument, turn: Option<Turn>) {
    let mut languages = HashMap::new();
    let mut found = Vec::new();
    for id in all(doc, "*") {
        let Some(styles) = doc.get_node(id).and_then(|node| node.primary_styles()) else {
            continue;
        };
        let line = styles.get_text().text_decoration_line;
        if !line.contains(TextDecorationLine::UNDERLINE) {
            continue;
        }
        let position = styles.get_inherited_text().text_underline_position;
        let sides = TextUnderlinePosition::LEFT | TextUnderlinePosition::RIGHT;
        let is_right = match position.intersects(sides) {
            true => position.contains(TextUnderlinePosition::RIGHT),
            false => language(doc, id, &mut languages).is_some_and(|l| l.starts_with("ja") || l.starts_with("ko")),
        };
        found.push((id, line, is_right == (turn == Some(Turn::RightToLeft))));
    }
    for (id, line, over) in found {
        doc.set_style_property(id, "text-underline-position", "under");
        if over && !line.contains(TextDecorationLine::OVERLINE) {
            let through = match line.contains(TextDecorationLine::LINE_THROUGH) {
                true => "overline line-through",
                false => "overline",
            };
            doc.set_style_property(id, "text-decoration-line", through);
        }
    }
}

fn orient(doc: &mut BaseDocument, text: &ChapterText) {
    let mut found = HashMap::new();
    for segment in text.segments.iter().filter(|segment| !segment.drawn) {
        let Some(parent) = doc.get_node(segment.node).and_then(Node::parent_node) else {
            continue;
        };
        found.entry(parent.id).or_insert_with(|| {
            let orientation = value(parent, "text-orientation")?;
            if orientation == "upright" && !is_combined(doc, parent.id) {
                let case = match parent.primary_styles()?.clone_text_transform().case() {
                    TextTransformCase::Uppercase => "uppercase",
                    TextTransformCase::Lowercase => "lowercase",
                    TextTransformCase::Capitalize => "capitalize",
                    _ => "",
                };
                return Some(("text-transform", format!("{case} full-width")));
            }
            let [r, g, b, _] = text_color(parent)?.to_rgba8().to_u8_array();
            let color = format!("rgba({r},{g},{b},{SIDEWAYS})");
            orientation.starts_with("sideways").then_some(("color", color))
        });
    }
    for (node, style) in found {
        if let Some((property, value)) = style {
            doc.set_style_property(node, property, &value);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Dot,
    Circle,
    DoubleCircle,
    Triangle,
    Sesame,
    Letter(char),
}

pub struct Emphasis {
    form: Form,
    filled: bool,
    under: bool,
    pub color: Color,
}

struct Outline {
    path: BezPath,
    scale: f64,
}

impl Outline {
    fn point(&self, x: f32, y: f32) -> Point {
        Point::new(x as f64 * self.scale, -y as f64 * self.scale)
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.point(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.point(x, y));
    }

    fn quad_to(&mut self, ax: f32, ay: f32, x: f32, y: f32) {
        self.path.quad_to(self.point(ax, ay), self.point(x, y));
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path
            .curve_to(self.point(ax, ay), self.point(bx, by), self.point(x, y));
    }

    fn close(&mut self) {
        self.path.close_path();
    }
}

fn letter(c: char, font: &FontData) -> Option<BezPath> {
    let font = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
    let glyph = font.charmap().map(c)?;
    let mut outline = Outline {
        path: BezPath::new(),
        scale: 0.5,
    };
    let settings = DrawSettings::unhinted(Size::new(1.0), LocationRef::default());
    font.outline_glyphs().get(glyph)?.draw(settings, &mut outline).ok()?;
    let center = outline.path.bounding_box().center().to_vec2();
    Some(Affine::translate(-center) * outline.path)
}

impl Emphasis {
    pub fn of(node: &Node, turn: Option<Turn>) -> Option<Self> {
        let styles = node.primary_styles()?;
        let style = custom(&styles, "text-emphasis-style")?;
        let mut filled = true;
        let mut form = None;
        for word in style.split_ascii_whitespace() {
            match word.to_ascii_lowercase().as_str() {
                "none" => return None,
                "filled" => {}
                "open" => filled = false,
                "dot" => form = Some(Form::Dot),
                "circle" => form = Some(Form::Circle),
                "double-circle" => form = Some(Form::DoubleCircle),
                "triangle" => form = Some(Form::Triangle),
                "sesame" => form = Some(Form::Sesame),
                word => {
                    let c = word.trim_matches(['"', '\'']).chars().next()?;
                    form = Some(Form::Letter(c));
                }
            }
        }
        let position = custom(&styles, "text-emphasis-position").unwrap_or_default();
        let under = match turn {
            None => position.contains("under"),
            Some(turn) => position.contains("left") == (turn == Turn::RightToLeft),
        };
        let color = custom(&styles, "text-emphasis-color").and_then(|color| parse_color(&color).ok());
        Some(Self {
            form: form.unwrap_or(if turn.is_some() { Form::Sesame } else { Form::Circle }),
            filled,
            under,
            color: color.map(|color| color.to_alpha_color()).or_else(|| text_color(node))?,
        })
    }

    pub fn marks(c: char) -> bool {
        c.is_alphanumeric() || matches!(c, '#' | '%' | '&' | '@' | '＃' | '％' | '＆' | '＠')
    }

    pub fn path(&self, font: &FontData, size: f64, turn: Option<Turn>) -> BezPath {
        let ring = |radius: f64, width: f64| {
            let mut path = Circle::new(Point::ZERO, radius).to_path(0.001);
            path.extend(
                Circle::new(Point::ZERO, radius - width)
                    .to_path(0.001)
                    .reverse_subpaths(),
            );
            path
        };
        let disc = |radius: f64| Circle::new(Point::ZERO, radius).to_path(0.001);
        let triangle = |radius: f64| {
            let mut path = BezPath::new();
            path.move_to((0.0, -radius));
            path.line_to((radius, radius * 0.75));
            path.line_to((-radius, radius * 0.75));
            path.close_path();
            path
        };
        let sesame = |size: f64| {
            let mut path = BezPath::new();
            path.move_to((-0.7 * size, -size));
            path.curve_to((0.3 * size, -0.8 * size), (size, 0.0), (0.7 * size, 0.7 * size));
            path.curve_to((0.5 * size, 1.1 * size), (-0.1 * size, size), (-0.2 * size, 0.4 * size));
            path.curve_to(
                (-0.3 * size, -0.2 * size),
                (-0.4 * size, -0.6 * size),
                (-0.7 * size, -size),
            );
            path.close_path();
            path
        };
        let hollow = |mut path: BezPath, inner: BezPath| {
            path.extend(inner.reverse_subpaths());
            path
        };
        let path = match (self.form, self.filled) {
            (Form::Dot, true) => disc(0.085),
            (Form::Dot, false) => ring(0.09, 0.03),
            (Form::Circle, true) => disc(0.14),
            (Form::Circle, false) => ring(0.14, 0.03),
            (Form::DoubleCircle, filled) => {
                let mut path = ring(0.15, 0.03);
                path.extend(if filled { disc(0.08) } else { ring(0.08, 0.03) });
                path
            }
            (Form::Triangle, true) => triangle(0.15),
            (Form::Triangle, false) => hollow(triangle(0.15), triangle(0.08)),
            (Form::Sesame, true) => sesame(0.11),
            (Form::Sesame, false) => hollow(sesame(0.12), sesame(0.07)),
            (Form::Letter(c), _) => letter(c, font).unwrap_or_else(|| disc(0.085)),
        };
        let height = path.bounding_box().height() / 2.0;
        let center = match self.under {
            true => 0.28 + height,
            false => -0.9 - height,
        };
        Affine::translate(Vec2::new(0.0, center * size)) * Affine::scale(size) * counter(turn) * path
    }
}
