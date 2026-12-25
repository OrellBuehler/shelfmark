use std::io::Cursor;

use blitz_dom::{Attribute, BaseDocument, LocalName, Node, NodeId, QualName, ns};
use image::{DynamicImage, ImageFormat};
use kurbo::Affine;

use crate::chapter::Area;
use crate::fixes::{all, custom, name};
use crate::settings::{Margins, Screen};
use crate::xml;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    RightToLeft,
    LeftToRight,
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-right", "bottom-left"];
const SIZES: &[(&str, &str)] = &[
    ("width", "height"),
    ("min-width", "min-height"),
    ("max-width", "max-height"),
    ("overflow-x", "overflow-y"),
];

impl Turn {
    pub fn of(mode: &str) -> Option<Self> {
        match mode {
            "vertical-rl" | "sideways-rl" | "tb-rl" | "tb" => Some(Turn::RightToLeft),
            "vertical-lr" | "sideways-lr" | "tb-lr" => Some(Turn::LeftToRight),
            _ => None,
        }
    }

    pub fn find(doc: &BaseDocument) -> Option<Self> {
        let mode = |node: &Node| Self::of(&custom(&*node.primary_styles()?, "writing-mode")?.to_ascii_lowercase());
        let mut node = doc.find_body_node()?;
        loop {
            if let Some(turn) = mode(node) {
                return Some(turn);
            }
            let filled = |child: &&Node| child.text_data().is_none_or(|text| !text.content.trim().is_empty());
            let mut children = node.children.iter().filter_map(|id| doc.get_node(*id)).filter(filled);
            node = children.next().filter(|node| node.is_element())?;
            if children.next().is_some() {
                return None;
            }
        }
    }

    pub fn screen(self, screen: Screen) -> Screen {
        Screen {
            width: screen.height,
            height: screen.width,
            ..screen
        }
    }

    pub fn margins(self, margins: Margins) -> Margins {
        let Margins {
            top,
            right,
            bottom,
            left,
        } = margins;
        let [top, right, bottom, left] = self.sides([top, right, bottom, left]);
        Margins {
            top,
            right,
            bottom,
            left,
        }
    }

    fn sides<T>(self, [top, right, bottom, left]: [T; 4]) -> [T; 4] {
        match self {
            Turn::RightToLeft => [right, bottom, left, top],
            Turn::LeftToRight => [left, bottom, right, top],
        }
    }

    fn corners<T>(self, [a, b, c, d]: [T; 4]) -> [T; 4] {
        match self {
            Turn::RightToLeft => [b, c, d, a],
            Turn::LeftToRight => [a, d, c, b],
        }
    }

    pub fn back(self, height: f64) -> Affine {
        match self {
            Turn::RightToLeft => Affine::new([0.0, 1.0, -1.0, 0.0, height, 0.0]),
            Turn::LeftToRight => Affine::new([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]),
        }
    }

    pub fn area(self, area: Area, height: f32) -> Area {
        Area {
            x: match self {
                Turn::RightToLeft => height - area.y - area.height,
                Turn::LeftToRight => area.y,
            },
            y: area.x,
            width: area.height,
            height: area.width,
        }
    }

    pub fn point(self, x: f32, y: f32, height: f32) -> (f32, f32) {
        match self {
            Turn::RightToLeft => (y, height - x),
            Turn::LeftToRight => (y, x),
        }
    }

    pub fn picture(self, picture: DynamicImage) -> DynamicImage {
        match self {
            Turn::RightToLeft => picture.rotate270(),
            Turn::LeftToRight => picture.rotate90().fliph(),
        }
    }

    fn drawing(self, [x, y, width]: [f32; 3]) -> String {
        match self {
            Turn::RightToLeft => format!("matrix(0 -1 1 0 {} {})", -y, x + width),
            Turn::LeftToRight => format!("matrix(0 1 1 0 {} {})", -y, -x),
        }
    }

    pub fn property(self, name: &str, value: &str) -> Option<(String, String)> {
        let places = |names: [&str; 4], turned: [&str; 4]| {
            let at = names
                .iter()
                .position(|side| name.split('-').any(|part| part == *side))?;
            let to = turned.iter().position(|from| *from == names[at])?;
            Some(name.replacen(names[at], names[to], 1))
        };
        if let Some(corner) = CORNERS.iter().position(|corner| name.contains(corner)) {
            let to = self.corners(CORNERS).iter().position(|from| *from == CORNERS[corner])?;
            return Some((name.replacen(CORNERS[corner], CORNERS[to], 1), value.to_string()));
        }
        let swapped = SIZES.iter().find_map(|(a, b)| match name {
            _ if name == *a => Some(*b),
            _ if name == *b => Some(*a),
            _ => None,
        });
        if let Some(name) = swapped {
            return Some((name.to_string(), swap_units(value)));
        }
        let base = name.split('-').next().unwrap_or_default();
        match name {
            "margin" | "padding" | "border-width" | "border-style" | "border-color" | "inset" => {
                Some((name.to_string(), self.shorthand(value, Self::sides)?))
            }
            "box-shadow" | "text-shadow" => {
                let layers: Vec<_> = split(value, |c| c == ',').map(|layer| self.shadow(layer)).collect();
                Some((name.to_string(), layers.join(",")))
            }
            "border-radius" => Some((name.to_string(), self.shorthand(value, Self::corners)?)),
            _ if matches!(base, "margin" | "padding" | "border") || SIDES.contains(&name) => {
                Some((places(SIDES, self.sides(SIDES))?, swap_units(value)))
            }
            _ => None,
        }
    }

    fn shadow(self, layer: &str) -> String {
        let mut parts: Vec<_> = words(layer).into_iter().map(str::to_string).collect();
        let is_length = |part: &String| part.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c));
        let Some(at) = parts.iter().position(is_length).filter(|at| at + 1 < parts.len()) else {
            return layer.to_string();
        };
        parts.swap(at, at + 1);
        if self == Turn::RightToLeft {
            let across = parts[at + 1].trim_start_matches('+');
            parts[at + 1] = across
                .strip_prefix('-')
                .map_or_else(|| format!("-{across}"), str::to_string);
        }
        parts.join(" ")
    }

    fn shorthand(self, value: &str, order: impl Fn(Self, [String; 4]) -> [String; 4]) -> Option<String> {
        let value = swap_units(value);
        let (value, important) = match value.split_once('!') {
            Some((value, important)) => (value, format!("!{important}")),
            None => (value.as_str(), String::new()),
        };
        let parts = words(value);
        let [a, b, c, d] = match parts[..] {
            [a] => [a, a, a, a],
            [a, b] => [a, b, a, b],
            [a, b, c] => [a, b, c, b],
            [a, b, c, d] if !parts.contains(&"/") => [a, b, c, d],
            _ => return None,
        };
        let parts = order(self, [a, b, c, d].map(str::to_string));
        Some(parts.join(" ") + &important)
    }
}

fn split(value: &str, ends: impl Fn(char) -> bool) -> impl Iterator<Item = &str> {
    let mut depth = 0;
    value.split(move |c: char| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth == 0 && ends(c)
    })
}

pub fn words(value: &str) -> Vec<&str> {
    split(value, |c| c.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
        .collect()
}

fn swap_units(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut digit = false;
    let mut rest = value;
    while let Some(c) = rest.chars().next() {
        let unit = rest.get(..2).map(str::to_ascii_lowercase);
        let swapped = match unit.as_deref() {
            Some("vw") => Some("vh"),
            Some("vh") => Some("vw"),
            _ => None,
        };
        if let Some(swapped) = swapped.filter(|_| digit) {
            out.push_str(swapped);
            rest = &rest[2..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        digit = c.is_ascii_digit() || c == '.';
    }
    out
}

pub fn attributes(doc: &mut BaseDocument) {
    for id in all(doc, "[width], [height]") {
        let Some(element) = doc.get_node(id).and_then(|node| node.element_data()) else {
            continue;
        };
        if element.name.ns == ns!(svg) {
            continue;
        }
        let value = |local: &str| element.attr(LocalName::from(local)).map(str::to_string);
        let (width, height) = (value("width"), value("height"));
        swap(doc, id, width, height);
    }
}

fn swap(doc: &mut BaseDocument, id: NodeId, width: Option<String>, height: Option<String>) {
    let mut mutator = doc.mutate();
    for (local, value) in [("width", height), ("height", width)] {
        match value {
            Some(value) => mutator.set_attribute(id, name(local), &value),
            None => mutator.clear_attribute(id, name(local)),
        }
    }
}

fn length(value: &str) -> Option<f32> {
    let number = value.trim().trim_end_matches("px").trim();
    number.parse::<f32>().ok().filter(|number| *number > 0.0)
}

fn frame(view_box: Option<&str>, width: Option<&str>, height: Option<&str>) -> Option<[f32; 4]> {
    let numbers = view_box.map(|view_box| {
        let numbers = view_box.split([' ', ',', '\n', '\t']).filter(|part| !part.is_empty());
        numbers.filter_map(|number| number.parse().ok()).collect::<Vec<f32>>()
    });
    match numbers.as_deref() {
        Some([x, y, width, height]) if *width > 0.0 && *height > 0.0 => Some([*x, *y, *width, *height]),
        _ => Some([0.0, 0.0, length(width?)?, length(height?)?]),
    }
}

pub fn drawings(doc: &mut BaseDocument, turn: Turn) {
    for id in crate::drawings::outer(doc) {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        let value = |local: &str| {
            let attributes = node
                .element_data()
                .into_iter()
                .flat_map(|element| element.attrs().iter());
            let mut found = attributes.filter(|a| str::eq_ignore_ascii_case(&a.name.local, local));
            found.next().map(|a| (a.name.clone(), a.value.to_string()))
        };
        let text = |found: &Option<(QualName, String)>| found.as_ref().map(|(_, value)| value.clone());
        let view_box = value("viewBox");
        let (width, height) = (text(&value("width")), text(&value("height")));
        let Some([x, y, w, h]) = frame(text(&view_box).as_deref(), width.as_deref(), height.as_deref()) else {
            continue;
        };
        let children = node.children.to_vec();
        let mut mutator = doc.mutate();
        let transform = Attribute {
            name: name("transform"),
            value: turn.drawing([x, y, w]),
        };
        let group = mutator.create_element(QualName::new(None, ns!(svg), "g".into()), vec![transform]);
        mutator.append_children(group, &children);
        mutator.append_children(id, &[group]);
        if let Some((name, _)) = view_box {
            mutator.set_attribute(id, name, &format!("0 0 {h} {w}"));
        }
        drop(mutator);
        swap(doc, id, width, height);
    }
}

fn drawing(text: &str, turn: Turn) -> Option<String> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let tree = roxmltree::Document::parse_with_options(text, options).ok()?;
    let root = tree.root_element();
    if root.tag_name().name() != "svg" || text.contains("<!ENTITY") {
        return None;
    }
    let value = |local| root.attribute(local);
    let [x, y, w, h] = frame(value("viewBox"), value("width"), value("height"))?;
    let mut inner = text[root.range()].to_string();
    let mut sizes: Vec<_> = root
        .attributes()
        .filter(|a| a.namespace().is_none() && matches!(a.name(), "width" | "height"))
        .map(|a| a.range())
        .collect();
    sizes.sort_by_key(|range| std::cmp::Reverse(range.start));
    for range in sizes {
        inner.replace_range(range.start - root.range().start..range.end - root.range().start, "");
    }
    let at = inner.find("svg")? + 3;
    inner.insert_str(at, &format!(" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" "));
    let transform = turn.drawing([x, y, w]);
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{h}\" height=\"{w}\" viewBox=\"0 0 {h} {w}\">\
         <g transform=\"{transform}\">{inner}</g></svg>"
    ))
}

pub fn picture(bytes: Vec<u8>, turn: Turn) -> Vec<u8> {
    if let Ok(format) = image::guess_format(&bytes) {
        let mut out = Cursor::new(Vec::new());
        let turned = image::load_from_memory_with_format(&bytes, format)
            .is_ok_and(|picture| turn.picture(picture).write_to(&mut out, ImageFormat::Png).is_ok());
        return if turned { out.into_inner() } else { bytes };
    }
    let head = &bytes[..bytes.len().min(2048)];
    match head.windows(4).any(|part| part == b"<svg" || part == b":svg") {
        true => drawing(&xml::decode(&bytes), turn).map_or(bytes, String::into_bytes),
        false => bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_properties_to_the_other_direction() {
        let turned = |turn: Turn, name: &str, value: &str| {
            turn.property(name, value)
                .map(|(name, value)| format!("{name}:{value}"))
        };
        for (name, value, right_to_left, left_to_right) in [
            ("margin-top", "1em", "margin-left:1em", "margin-left:1em"),
            ("margin-right", "2vw", "margin-top:2vh", "margin-bottom:2vh"),
            (
                "border-left-color",
                "red",
                "border-bottom-color:red",
                "border-top-color:red",
            ),
            (
                "padding",
                "1px 2px 3px 4px",
                "padding:2px 3px 4px 1px",
                "padding:4px 3px 2px 1px",
            ),
            (
                "margin",
                "0 calc(1px + 2px)!important",
                "margin:calc(1px + 2px) 0 calc(1px + 2px) 0!important",
                "margin:calc(1px + 2px) 0 calc(1px + 2px) 0!important",
            ),
            ("max-width", "50vw", "max-height:50vh", "max-height:50vh"),
            (
                "border-top-right-radius",
                "3px",
                "border-top-left-radius:3px",
                "border-bottom-left-radius:3px",
            ),
            ("left", "0", "bottom:0", "top:0"),
            (
                "text-shadow",
                "1px 2px 3px rgb(0, 0, 0), red -1px 0",
                "text-shadow:2px -1px 3px rgb(0, 0, 0),red 0 1px",
                "text-shadow:2px 1px 3px rgb(0, 0, 0),red 0 -1px",
            ),
        ] {
            assert_eq!(turned(Turn::RightToLeft, name, value).as_deref(), Some(right_to_left));
            assert_eq!(turned(Turn::LeftToRight, name, value).as_deref(), Some(left_to_right));
        }
        for name in ["color", "border", "margin-inline-start", "text-align"] {
            assert_eq!(turned(Turn::RightToLeft, name, "x"), None);
        }
    }

    #[test]
    fn areas_go_where_the_painter_puts_them() {
        let area = Area {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 40.0,
        };
        for turn in [Turn::RightToLeft, Turn::LeftToRight] {
            let corner = turn.back(300.0) * kurbo::Point::new(10.0, 20.0);
            let other = turn.back(300.0) * kurbo::Point::new(40.0, 60.0);
            let turned = turn.area(area, 300.0);
            assert_eq!(turned.x as f64, corner.x.min(other.x));
            assert_eq!(turned.y as f64, corner.y.min(other.y));
            assert_eq!(turn.point(corner.x as f32, corner.y as f32, 300.0), (10.0, 20.0));
        }
    }
}
