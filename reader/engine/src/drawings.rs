use std::collections::HashMap;
use std::ops::Range;

use blitz_dom::node::{ImageData, SvgImageData};
use blitz_dom::{Attribute, BaseDocument, CopyStyleGetters, LocalName, Node, NodeId, QualName, local_name, ns};
use kurbo::{Affine, Point, Rect};
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use style::computed_values::object_fit;

use crate::chapter::place;
use crate::fixes::{all, element, name, rename, tag};
use crate::text::ChapterText;

pub const OVERLAY: &str = "drawing-content";

#[derive(Default)]
pub struct Drawings {
    letters: Vec<(Range<usize>, Rect)>,
    links: Vec<(NodeId, Rect)>,
}

fn is_drawn(node: &Node, local: &str) -> bool {
    node.element_data()
        .is_some_and(|element| element.name.ns == ns!(svg) && &*element.name.local == local)
}

fn has_ancestor(node: &Node, local: &str) -> bool {
    std::iter::successors(node.parent_node(), |node| node.parent_node()).any(|node| is_drawn(node, local))
}

pub fn outer(doc: &BaseDocument) -> Vec<NodeId> {
    let mut found = all(doc, "svg");
    found.retain(|id| {
        doc.get_node(*id)
            .is_some_and(|node| is_drawn(node, "svg") && !has_ancestor(node, "svg"))
    });
    found
}

fn id_of(node: &Node) -> Option<&str> {
    node.attr(local_name!("id")).filter(|id| !id.is_empty())
}

pub fn prepare(doc: &mut BaseDocument) {
    let drawings = outer(doc);
    if drawings.is_empty() {
        return;
    }
    let mut count = 0;
    let mut next = || {
        count += 1;
        format!("drawn-{count}")
    };
    for id in all(doc, "text") {
        if doc
            .get_node(id)
            .is_some_and(|node| is_drawn(node, "text") && id_of(node).is_none())
        {
            doc.mutate().set_attribute(id, name("id"), &next());
        }
    }
    for id in all(doc, "a") {
        let Some(node) = doc.get_node(id).filter(|node| is_drawn(node, "a")) else {
            continue;
        };
        if has_ancestor(node, "text") {
            continue;
        }
        let children = node.children.to_vec();
        let attribute = Attribute {
            name: name("id"),
            value: next(),
        };
        let mut mutator = doc.mutate();
        let group = mutator.create_element(QualName::new(None, ns!(svg), "g".into()), vec![attribute]);
        mutator.append_children(group, &children);
        mutator.append_children(id, &[group]);
    }
    for drawing in drawings {
        let inside = doc.query_selector_all_in(drawing, "*").map(|found| found.to_vec());
        for id in inside.unwrap_or_default() {
            let Some(node) = doc.get_node(id).filter(|node| is_drawn(node, "foreignObject")) else {
                continue;
            };
            let children = node.children.to_vec();
            let key = next();
            rename(doc, id, "rect");
            let mut mutator = doc.mutate();
            mutator.set_attribute(id, name("id"), &key);
            mutator.set_attribute(id, name("style"), "fill:none!important;stroke:none!important");
            let attributes = [("data-for", key.as_str()), ("style", "position:absolute;left:0;top:0")];
            let attributes = attributes.map(|(key, value)| Attribute {
                name: name(key),
                value: value.into(),
            });
            let overlay = mutator.create_element(element(OVERLAY), attributes.to_vec());
            mutator.append_children(overlay, &children);
            mutator.insert_nodes_after(drawing, &[overlay]);
        }
    }
}

fn frame<'a>(doc: &BaseDocument, node: &'a Node) -> Option<(Affine, &'a SvgImageData)> {
    let ImageData::Svg(svg) = node.element_data()?.image_data()? else {
        return None;
    };
    let layout = node.final_layout();
    let (left, top) = (
        layout.border.left + layout.padding.left,
        layout.border.top + layout.padding.top,
    );
    let mut width = layout.content_box_width();
    let mut height = layout.content_box_height();
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (mut x, mut y) = (left, top);
    if node.primary_styles()?.clone_object_fit() == object_fit::T::Contain {
        let size = svg.tree.size();
        let scale = (width / size.width()).min(height / size.height());
        x += (width - size.width() * scale) / 2.0;
        y += (height - size.height() * scale) / 2.0;
        (width, height) = (size.width() * scale, size.height() * scale);
    }
    let inner = affine(svg.viewport_transform(width, height));
    Some((place(doc, node) * Affine::translate((x as f64, y as f64)) * inner, svg))
}

fn affine(t: usvg::Transform) -> Affine {
    Affine::new([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from))
}

fn rect(r: usvg::Rect) -> Rect {
    Rect::new(r.left() as f64, r.top() as f64, r.right() as f64, r.bottom() as f64)
}

fn visit<'a>(group: &'a usvg::Group, groups: &mut Vec<&'a str>, found: &mut dyn FnMut(&'a usvg::Node, &[&'a str])) {
    for node in group.children() {
        match node {
            usvg::Node::Group(inner) => {
                groups.push(inner.id());
                visit(inner, groups, found);
                groups.pop();
            }
            _ => found(node, groups),
        }
    }
}

pub fn place_overlays(doc: &mut BaseDocument) -> bool {
    let overlays = all(doc, OVERLAY);
    let mut styles = Vec::new();
    for drawing in outer(doc).into_iter().filter(|_| !overlays.is_empty()) {
        let Some((transform, svg)) = doc.get_node(drawing).and_then(|node| frame(doc, node)) else {
            continue;
        };
        let mut boxes: HashMap<&str, (Affine, Rect)> = HashMap::new();
        visit(svg.tree.root(), &mut Vec::new(), &mut |node, _| {
            if let usvg::Node::Path(path) = node {
                let size = path.bounding_box().map(rect);
                boxes.extend(size.map(|size| (path.id(), (affine(path.abs_transform()), size))));
            }
        });
        for id in &overlays {
            let Some(node) = doc.get_node(*id) else {
                continue;
            };
            let key = node.attr(LocalName::from("data-for")).unwrap_or_default();
            let Some((inner, size)) = boxes.get(key) else {
                continue;
            };
            let from = place(doc, node).translation();
            let [a, b, c, d, x, y] = (transform * *inner * Affine::translate((size.x0, size.y0))).as_coeffs();
            let (x, y) = (x - from.x, y - from.y);
            let (width, height) = (size.width(), size.height());
            styles.push((
                *id,
                format!(
                    "position:absolute;left:0;top:0;margin:0;width:{width}px;height:{height}px;transform-origin:0 0;transform:matrix({a},{b},{c},{d},{x},{y})"
                ),
            ));
        }
    }
    for (id, style) in &styles {
        doc.mutate().set_attribute(*id, name("style"), style);
    }
    !styles.is_empty()
}

struct Metrics {
    ascent: f64,
    descent: f64,
    advances: HashMap<u32, f64>,
}

impl Metrics {
    fn of(tree: &usvg::Tree, key: usvg::FontKey, glyphs: impl Iterator<Item = u32>) -> Option<Self> {
        let data = tree.font(key)?;
        let font = skrifa::FontRef::from_index(data.as_bytes(), data.index).ok()?;
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        let widths = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let advance = |id: u32| Some((id, widths.advance_width(skrifa::GlyphId::new(id))? as f64));
        Some(Self {
            ascent: metrics.ascent as f64,
            descent: metrics.descent as f64,
            advances: glyphs.filter_map(advance).collect(),
        })
    }
}

fn read_letters(tree: &usvg::Tree, text: &usvg::Text, raw: &str, transform: Affine) -> Vec<(Range<usize>, Rect)> {
    let base = transform * affine(text.abs_transform());
    let mut free: Vec<(usize, char)> = raw.char_indices().filter(|(_, c)| !c.is_whitespace()).collect();
    let mut letters = Vec::new();
    for span in text.layouted() {
        let mut fonts: HashMap<u64, Option<Metrics>> = HashMap::new();
        for glyph in &span.positioned_glyphs {
            let chars: Vec<char> = glyph.text.chars().filter(|c| !c.is_whitespace()).collect();
            let metrics = fonts.entry(glyph.font.0).or_insert_with(|| {
                let same = span.positioned_glyphs.iter().filter(|other| other.font == glyph.font);
                Metrics::of(tree, glyph.font, same.map(|glyph| glyph.id.0))
            });
            let Some(metrics) = metrics.as_ref().filter(|_| !chars.is_empty()) else {
                continue;
            };
            let same = |part: &[(usize, char)]| part.iter().map(|(_, c)| c).eq(&chars);
            let Some(at) = free.windows(chars.len()).position(same) else {
                continue;
            };
            let (start, end) = (free[at], free[at + chars.len() - 1]);
            free.drain(at..at + chars.len());
            let advance = metrics.advances.get(&glyph.id.0).copied().unwrap_or_default();
            let area = Rect::new(0.0, -metrics.ascent, advance, -metrics.descent);
            let area = (base * affine(glyph.transform())).transform_rect_bbox(area);
            letters.push((start.0..end.0 + end.1.len_utf8(), area));
        }
    }
    letters
}

impl Drawings {
    pub fn find(doc: &BaseDocument, text: &ChapterText) -> Self {
        let mut found = Self::default();
        let mut inside = Vec::new();
        for drawing in outer(doc) {
            let parts = doc
                .query_selector_all_in(drawing, "text, a")
                .map(|parts| parts.to_vec());
            let parts = parts.unwrap_or_default();
            if parts.is_empty() {
                continue;
            }
            let Some((transform, svg)) = doc.get_node(drawing).and_then(|node| frame(doc, node)) else {
                continue;
            };
            let mut texts: HashMap<&str, NodeId> = HashMap::new();
            let mut links: HashMap<&str, NodeId> = HashMap::new();
            for node in parts.into_iter().filter_map(|id| doc.get_node(id)) {
                if is_drawn(node, "text") {
                    texts.extend(id_of(node).map(|id| (id, node.id)));
                } else if has_ancestor(node, "text") {
                    inside.push(node.id);
                } else if node.element_data().is_some_and(|element| element.svg_href().is_some()) {
                    let group = node.children.first().and_then(|id| doc.get_node(*id));
                    links.extend(group.and_then(id_of).map(|id| (id, node.id)));
                }
            }
            visit(svg.tree.root(), &mut Vec::new(), &mut |node, groups| {
                if let Some(area) = node.abs_stroke_bounding_box()
                    && let Some(link) = groups.iter().rev().find_map(|id| links.get(id))
                {
                    found.links.push((*link, transform.transform_rect_bbox(rect(area))));
                }
                if let usvg::Node::Text(drawn) = node
                    && let Some(range) = texts.get(drawn.id()).and_then(|id| text.element(*id))
                {
                    let letters = read_letters(&svg.tree, drawn, &text.raw[range.clone()], transform);
                    let letters = letters.into_iter();
                    found
                        .letters
                        .extend(letters.map(|(at, area)| (range.start + at.start..range.start + at.end, area)));
                }
            });
        }
        found.letters.sort_by_key(|(range, _)| range.start);
        for link in inside {
            let areas = text.element(link).map(|range| found.areas(&range).collect::<Vec<_>>());
            found.links.extend(areas.into_iter().flatten().map(|area| (link, area)));
        }
        found
    }

    pub fn areas(&self, range: &Range<usize>) -> impl Iterator<Item = Rect> {
        let start = self.letters.partition_point(|(letter, _)| letter.end <= range.start);
        let end = range.end;
        self.letters[start..]
            .iter()
            .take_while(move |(letter, _)| letter.start < end)
            .map(|(_, area)| *area)
    }

    pub fn links(&self) -> impl Iterator<Item = Rect> {
        self.links.iter().map(|(_, area)| *area)
    }

    pub fn link_at(&self, point: Point) -> Option<NodeId> {
        let found = self.links.iter().rev().find(|(_, area)| area.contains(point));
        found.map(|(link, _)| *link)
    }

    pub fn offset_at(&self, point: Point) -> Option<usize> {
        let found = self.letters.iter().rev().find(|(_, area)| area.contains(point));
        found.map(|(range, _)| range.start)
    }
}

pub fn is_overlay(node: &Node) -> bool {
    tag(node) == OVERLAY
}
