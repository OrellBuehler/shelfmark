use std::collections::HashMap;

use blitz_dom::{Attribute, BaseDocument, CopyStyleGetters, Node, NodeId, local_name};
use style::computed_values::{direction, list_style_position};
use style::counter_style::{CounterStyle, Symbol};
use style::properties::{ComputedValues, LonghandId};
use style::values::computed::{Content, ContentItem, Image};
use style::values::specified::Quotes;
use style::values::specified::box_::{DisplayInside, DisplayOutside};
use url::Url;

use crate::book::Book;
use crate::boxes::Edges;
use crate::container;
use crate::fixes::{element, name, tag};
use crate::pictures;

const ITEMS: &str = "list-item";

const COPIED: &[(&str, LonghandId)] = &[
    ("display", LonghandId::Display),
    ("float", LonghandId::Float),
    ("clear", LonghandId::Clear),
    ("position", LonghandId::Position),
    ("top", LonghandId::Top),
    ("right", LonghandId::Right),
    ("bottom", LonghandId::Bottom),
    ("left", LonghandId::Left),
    ("width", LonghandId::Width),
    ("height", LonghandId::Height),
    ("margin-top", LonghandId::MarginTop),
    ("margin-right", LonghandId::MarginRight),
    ("margin-bottom", LonghandId::MarginBottom),
    ("margin-left", LonghandId::MarginLeft),
    ("padding-top", LonghandId::PaddingTop),
    ("padding-right", LonghandId::PaddingRight),
    ("padding-bottom", LonghandId::PaddingBottom),
    ("padding-left", LonghandId::PaddingLeft),
    ("border-top-width", LonghandId::BorderTopWidth),
    ("border-top-style", LonghandId::BorderTopStyle),
    ("border-top-color", LonghandId::BorderTopColor),
    ("border-right-width", LonghandId::BorderRightWidth),
    ("border-right-style", LonghandId::BorderRightStyle),
    ("border-right-color", LonghandId::BorderRightColor),
    ("border-bottom-width", LonghandId::BorderBottomWidth),
    ("border-bottom-style", LonghandId::BorderBottomStyle),
    ("border-bottom-color", LonghandId::BorderBottomColor),
    ("border-left-width", LonghandId::BorderLeftWidth),
    ("border-left-style", LonghandId::BorderLeftStyle),
    ("border-left-color", LonghandId::BorderLeftColor),
    ("text-align", LonghandId::TextAlign),
    ("alignment-baseline", LonghandId::AlignmentBaseline),
    ("baseline-shift", LonghandId::BaselineShift),
    ("line-height", LonghandId::LineHeight),
    ("color", LonghandId::Color),
    ("background-color", LonghandId::BackgroundColor),
    ("opacity", LonghandId::Opacity),
    ("text-transform", LonghandId::TextTransform),
    ("letter-spacing", LonghandId::LetterSpacing),
    ("font-family", LonghandId::FontFamily),
    ("font-size", LonghandId::FontSize),
    ("font-weight", LonghandId::FontWeight),
    ("font-style", LonghandId::FontStyle),
];

const DIGITS: &[(&str, char)] = &[
    ("arabic-indic", '\u{660}'),
    ("persian", '\u{6f0}'),
    ("devanagari", '\u{966}'),
    ("bengali", '\u{9e6}'),
    ("gurmukhi", '\u{a66}'),
    ("gujarati", '\u{ae6}'),
    ("tamil", '\u{be6}'),
    ("telugu", '\u{c66}'),
    ("kannada", '\u{ce6}'),
    ("malayalam", '\u{d66}'),
    ("thai", '\u{e50}'),
    ("lao", '\u{ed0}'),
    ("tibetan", '\u{f20}'),
    ("myanmar", '\u{1040}'),
    ("khmer", '\u{17e0}'),
];

enum Part {
    Text(String),
    Picture(Url),
}

enum Edit {
    Text(NodeId, &'static str, String),
    Box(NodeId, &'static str, Vec<Part>, String),
    Marker(NodeId, String),
    PictureMarker(NodeId, Url, &'static str),
}

struct Walk<'a> {
    doc: &'a BaseDocument,
    book: &'a Book,
    counters: HashMap<String, Vec<(NodeId, i32)>>,
    quotes: usize,
    pictures: HashMap<Url, bool>,
    edits: Vec<Edit>,
}

pub fn apply(doc: &mut BaseDocument, book: &Book) {
    let mut walk = Walk {
        doc,
        book,
        counters: HashMap::new(),
        quotes: 0,
        pictures: HashMap::new(),
        edits: Vec::new(),
    };
    walk.visit(doc.root_element(), "");
    let edits = walk.edits;
    for edit in edits {
        write(doc, edit);
    }
}

fn write(doc: &mut BaseDocument, edit: Edit) {
    let first = |doc: &BaseDocument, node| {
        doc.get_node(node)
            .and_then(|node: &Node| node.children.first().copied())
    };
    let picture = |doc: &mut BaseDocument, url: &Url| {
        let source = Attribute {
            name: name("src"),
            value: url.as_str().into(),
        };
        doc.mutate().create_element(element("img"), vec![source])
    };
    match edit {
        Edit::Text(node, side, text) => doc.mutate().set_attribute(node, name(side), &text),
        Edit::Marker(node, text) => {
            let text = text.replace('\\', "\\\\").replace('"', "\\\"");
            doc.set_style_property(node, "list-style-type", &format!("\"{text}\""));
        }
        Edit::Box(node, side, parts, style) => {
            let children: Vec<NodeId> = parts
                .iter()
                .map(|part| match part {
                    Part::Text(text) => doc.mutate().create_text_node(text),
                    Part::Picture(url) => picture(doc, url),
                })
                .collect();
            let first = first(doc, node).filter(|_| side == "data-before");
            let mut mutator = doc.mutate();
            let style = Attribute {
                name: name("style"),
                value: style.as_str().into(),
            };
            let content = mutator.create_element(element("generated-content"), vec![style]);
            mutator.append_children(content, &children);
            match first {
                Some(first) => mutator.insert_nodes_before(first, &[content]),
                None => mutator.append_children(node, &[content]),
            }
            mutator.set_attribute(node, name(&format!("{side}-box")), "");
        }
        Edit::PictureMarker(node, url, kind) => {
            let first = first(doc, node);
            let image = picture(doc, &url);
            let mut mutator = doc.mutate();
            let kind = Attribute {
                name: name(kind),
                value: "".into(),
            };
            let marker = mutator.create_element(element("list-marker"), vec![kind]);
            mutator.append_children(marker, &[image]);
            match first {
                Some(first) => mutator.insert_nodes_before(first, &[marker]),
                None => mutator.append_children(node, &[marker]),
            }
            mutator.set_attribute(node, name("data-marked"), "");
        }
    }
}

impl Walk<'_> {
    fn visit(&mut self, node: &Node, language: &str) {
        let Some(styles) = node.primary_styles() else {
            return;
        };
        let display = styles.clone_display();
        if display.is_none() {
            return;
        }
        let language = node.attr(local_name!("lang")).unwrap_or(language);
        let parent = node.parent.unwrap_or(node.id);
        let number = |name| node.attr(name).and_then(|value| value.trim().parse::<i32>().ok());
        if display.is_list_item() {
            let is_reversed = |list: &Node| list.attr(local_name!("reversed")).is_some();
            let step = if node.parent_node().is_some_and(is_reversed) {
                -1
            } else {
                1
            };
            *self.counter(ITEMS, parent) += step;
            if let Some(value) = number(local_name!("value")) {
                *self.counter(ITEMS, parent) = value;
            }
        }
        self.count(parent, &styles);
        if matches!(tag(node), "ol" | "ul" | "menu") {
            let start = number(local_name!("start"));
            let first = if node.attr(local_name!("reversed")).is_some() {
                let items = node.children.iter().filter_map(|id| self.doc.get_node(*id));
                start.unwrap_or_else(|| items.filter(|item| tag(item) == "li").count() as i32) + 1
            } else {
                start.unwrap_or(1) - 1
            };
            self.reset(ITEMS, parent, first);
        }
        if display.is_list_item() {
            self.mark(node, parent, &styles);
        }
        let pseudo = |index: usize| {
            let data = node.try_stylo_element_data().and_then(|data| data.get())?;
            data.styles.pseudos.as_array()[index].clone()
        };
        if let Some(styles) = pseudo(1) {
            self.generate(node, "data-before", &styles, language);
        }
        for child in node.children.iter().filter_map(|id| self.doc.get_node(*id)) {
            self.visit(child, language);
        }
        if let Some(styles) = pseudo(0) {
            self.generate(node, "data-after", &styles, language);
        }
        for values in self.counters.values_mut() {
            while values.last().is_some_and(|(owner, _)| *owner == node.id) {
                values.pop();
            }
        }
    }

    fn reset(&mut self, name: &str, owner: NodeId, value: i32) {
        let values = self.counters.entry(name.to_string()).or_default();
        values.pop_if(|(known, _)| *known == owner);
        values.push((owner, value));
    }

    fn counter(&mut self, name: &str, owner: NodeId) -> &mut i32 {
        let values = self.counters.entry(name.to_string()).or_default();
        if values.is_empty() {
            values.push((owner, 0));
        }
        let last = values.len() - 1;
        &mut values[last].1
    }

    fn count(&mut self, owner: NodeId, styles: &ComputedValues) {
        let counters = styles.get_counters();
        for pair in counters.counter_reset.iter() {
            self.reset(&pair.name.0, owner, pair.value);
        }
        for pair in counters.counter_increment.iter() {
            let value = self.counter(&pair.name.0, owner);
            *value = value.saturating_add(pair.value);
        }
        for pair in counters.counter_set.iter() {
            *self.counter(&pair.name.0, owner) = pair.value;
        }
    }

    fn mark(&mut self, node: &Node, parent: NodeId, styles: &ComputedValues) {
        let list = styles.get_list();
        if let Some(url) = self.picture(&list.list_style_image) {
            let kind = if list.list_style_position == list_style_position::T::Inside {
                "data-inside"
            } else if styles.clone_direction() == direction::T::Rtl {
                "data-right"
            } else {
                "data-left"
            };
            self.edits.push(Edit::PictureMarker(node.id, url, kind));
            return;
        }
        let style = &list.list_style_type.0;
        if let CounterStyle::Name(name) = style
            && bullet(&name.0).is_none()
        {
            let value = *self.counter(ITEMS, parent);
            let number = format_number(style, value);
            self.edits.push(Edit::Marker(
                node.id,
                match styles.clone_direction() {
                    _ if &*name.0 == "cjk-decimal" => format!("{number}、"),
                    direction::T::Rtl => format!(" .{number}"),
                    direction::T::Ltr => format!("{number}. "),
                },
            ));
        }
    }

    fn picture(&mut self, image: &Image) -> Option<Url> {
        let Image::Url(url) = image else {
            return None;
        };
        let url: Url = (**url.url()?).clone();
        let book = self.book;
        let known = *self.pictures.entry(url.clone()).or_insert_with(|| {
            let read = |path: String| book.container.read(&book.package.replacement(path)).ok();
            url.scheme() == "data"
                || container::path(&url)
                    .and_then(read)
                    .is_some_and(|bytes| pictures::size(&bytes).is_some() || bytes.windows(4).any(|w| w == b"<svg"))
        });
        known.then_some(url)
    }

    fn generate(&mut self, node: &Node, side: &'static str, styles: &ComputedValues, language: &str) {
        if styles.clone_display().is_none() {
            return;
        }
        self.count(node.id, styles);
        let Content::Items(content) = &styles.get_counters().content else {
            return;
        };
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut known = true;
        for item in &content.items[..content.alt_start] {
            known &= matches!(item, ContentItem::String(_));
            match item {
                ContentItem::String(string) => text.push_str(string),
                ContentItem::Counter(name, style) => {
                    let value = *self.counter(&name.0, node.id);
                    text.push_str(&format_number(style, value));
                }
                ContentItem::Counters(name, between, style) => {
                    self.counter(&name.0, node.id);
                    let values = self.counters[&*name.0].iter();
                    let values: Vec<String> = values.map(|(_, value)| format_number(style, *value)).collect();
                    text.push_str(&values.join(between));
                }
                ContentItem::OpenQuote => {
                    text.push_str(&quote(styles, language, self.quotes).0);
                    self.quotes += 1;
                }
                ContentItem::CloseQuote if self.quotes > 0 => {
                    self.quotes -= 1;
                    text.push_str(&quote(styles, language, self.quotes).1);
                }
                ContentItem::NoOpenQuote => self.quotes += 1,
                ContentItem::CloseQuote => {}
                ContentItem::NoCloseQuote => self.quotes = self.quotes.saturating_sub(1),
                ContentItem::Image(image) => {
                    if let Some(url) = self.picture(image) {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                        parts.push(Part::Picture(url));
                    }
                }
            }
        }
        let edges = Edges::of(styles);
        if parts.is_empty() && !is_nested(node) && edges.is_none() {
            if !known {
                self.edits.push(Edit::Text(node.id, side, text));
            }
            return;
        }
        parts.push(Part::Text(text));
        parts.retain(|part| !matches!(part, Part::Text(text) if text.is_empty()));
        let mut style = String::new();
        for (name, property) in COPIED {
            style.push_str(name);
            style.push(':');
            let _ = styles.computed_or_resolved_value(*property, None, &mut style);
            style.push(';');
        }
        if let Some(edges) = edges {
            style.push_str(&edges.style());
        }
        self.edits.push(Edit::Box(node.id, side, parts, style));
    }
}

fn is_nested(node: &Node) -> bool {
    let is_inline = |node: &Node| {
        node.primary_styles().is_some_and(|styles| {
            let display = styles.clone_display();
            display.outside() == DisplayOutside::Inline && display.inside() == DisplayInside::Flow
        })
    };
    is_inline(node) && node.parent_node().is_some_and(is_inline)
}

fn quote(styles: &ComputedValues, language: &str, depth: usize) -> (String, String) {
    let Quotes::QuoteList(list) = &styles.get_list().quotes else {
        let marks = match language.get(..2).unwrap_or_default().to_ascii_lowercase().as_str() {
            "de" | "cs" | "bg" => [("„", "“"), ("‚", "‘")],
            "fr" => [("«\u{a0}", "\u{a0}»"), ("“", "”")],
            "it" | "es" | "pt" | "ru" | "uk" | "el" => [("«", "»"), ("“", "”")],
            "ja" => [("「", "」"), ("『", "』")],
            _ => [("“", "”"), ("‘", "’")],
        };
        let (open, close) = marks[depth % 2];
        return (open.to_string(), close.to_string());
    };
    let pair = list.0.get(depth).or(list.0.last());
    pair.map(|pair| (pair.opening.to_string(), pair.closing.to_string()))
        .unwrap_or_default()
}

fn bullet(name: &str) -> Option<&'static str> {
    Some(match name {
        "disc" => "•",
        "circle" => "◦",
        "square" => "▪",
        "disclosure-open" => "▾",
        "disclosure-closed" => "▸",
        _ => return None,
    })
}

fn letters(value: i32, alphabet: &[char]) -> Option<String> {
    let count = alphabet.len() as i32;
    let mut rest = value;
    let mut out = Vec::new();
    while rest > 0 {
        rest -= 1;
        out.push(alphabet[(rest % count) as usize]);
        rest /= count;
    }
    (!out.is_empty()).then(|| out.iter().rev().collect())
}

fn roman(value: i32) -> Option<String> {
    const SIGNS: [(i32, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut rest = Some(value).filter(|value| (1..4000).contains(value))?;
    let mut out = String::new();
    for (size, sign) in SIGNS {
        while rest >= size {
            out.push_str(sign);
            rest -= size;
        }
    }
    Some(out)
}

fn format_number(style: &CounterStyle, value: i32) -> String {
    let name = match style {
        CounterStyle::None => return String::new(),
        CounterStyle::String(text) => return text.to_string(),
        CounterStyle::Symbols { symbols, .. } => {
            let index = (value - 1).rem_euclid(symbols.0.len().max(1) as i32) as usize;
            return match symbols.0.get(index) {
                Some(Symbol::String(text)) => text.to_string(),
                Some(Symbol::Ident(name)) => name.0.to_string(),
                None => value.to_string(),
            };
        }
        CounterStyle::Name(name) => &*name.0,
    };
    if let Some(sign) = bullet(name) {
        return sign.to_string();
    }
    let latin: Vec<char> = ('a'..='z').collect();
    let text = match name {
        "lower-alpha" | "lower-latin" => letters(value, &latin),
        "upper-alpha" | "upper-latin" => letters(value, &latin).map(|text| text.to_uppercase()),
        "lower-greek" => letters(value, &('α'..='ω').filter(|c| *c != 'ς').collect::<Vec<_>>()),
        "lower-roman" => roman(value),
        "upper-roman" => roman(value).map(|text| text.to_uppercase()),
        "decimal-leading-zero" if value < 0 => Some(format!("-{:02}", value.unsigned_abs())),
        "decimal-leading-zero" => Some(format!("{value:02}")),
        "cjk-decimal" => Some(digits(value, &"〇一二三四五六七八九".chars().collect::<Vec<_>>())),
        _ => DIGITS
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, zero)| digits(value, &(*zero..).take(10).collect::<Vec<_>>())),
    };
    text.unwrap_or_else(|| value.to_string())
}

fn digits(value: i32, signs: &[char]) -> String {
    let sign = |c: char| c.to_digit(10).map_or(c, |digit| signs[digit as usize]);
    value.to_string().chars().map(sign).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_in_many_ways() {
        let write =
            |name: &str, value| format_number(&CounterStyle::Name(style::values::CustomIdent(name.into())), value);
        for (name, value, expected) in [
            ("decimal", -7, "-7"),
            ("lower-alpha", 28, "ab"),
            ("upper-alpha", 26, "Z"),
            ("lower-alpha", 0, "0"),
            ("lower-roman", 1994, "mcmxciv"),
            ("upper-roman", 4000, "4000"),
            ("lower-greek", 18, "σ"),
            ("decimal-leading-zero", 5, "05"),
            ("cjk-decimal", 120, "一二〇"),
            ("arabic-indic", 42, "٤٢"),
            ("unknown", 3, "3"),
        ] {
            assert_eq!(write(name, value), expected, "{name}");
        }
    }
}
