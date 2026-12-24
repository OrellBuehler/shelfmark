use blitz_dom::{Attribute, BaseDocument, CopyStyleGetters, Node, NodeId, ns};
use style::properties::ComputedValues;
use style::values::computed::{BorderSideWidth, BorderStyle, LengthPercentage};
use style::values::generics::length::GenericMargin;
use style::values::specified::box_::{DisplayInside, DisplayOutside};

use crate::fixes::{all, element, name, tag};
use crate::text::ChapterText;

const LONGEST: usize = 24;
const SMALL: f32 = 6.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Edges {
    pub before: f32,
    pub after: f32,
    pub above: f32,
    pub below: f32,
    pub bordered: bool,
    pub line: Option<&'static str>,
}

impl Edges {
    pub fn of(styles: &ComputedValues) -> Option<Self> {
        let display = styles.clone_display();
        if display.outside() != DisplayOutside::Inline || display.inside() != DisplayInside::Flow {
            return None;
        }
        let length = |value: &LengthPercentage| value.to_length().map_or(0.0, |length| length.px());
        let margin = |value: &GenericMargin<LengthPercentage>| match value {
            GenericMargin::LengthPercentage(value) => length(value),
            _ => 0.0,
        };
        let border = |width: &BorderSideWidth, style: BorderStyle| match style.none_or_hidden() {
            true => 0.0,
            false => width.0.to_f32_px(),
        };
        let left = border(styles.get_border_left_width(), *styles.get_border_left_style());
        let right = border(styles.get_border_right_width(), *styles.get_border_right_style());
        let top = border(styles.get_border_top_width(), *styles.get_border_top_style());
        let bottom = border(styles.get_border_bottom_width(), *styles.get_border_bottom_style());
        let edges = Self {
            before: margin(styles.get_margin_left()) + length(&styles.get_padding_left().0) + left,
            after: margin(styles.get_margin_right()) + length(&styles.get_padding_right().0) + right,
            above: length(&styles.get_padding_top().0) + top,
            below: length(&styles.get_padding_bottom().0) + bottom,
            bordered: left + right + top + bottom > 0.0,
            line: match styles.get_border_bottom_style() {
                _ if bottom == 0.0 => None,
                BorderStyle::Dotted => Some("dotted"),
                BorderStyle::Dashed => Some("dashed"),
                _ => Some("solid"),
            },
        };
        let has_box = edges.before != 0.0 || edges.after != 0.0 || edges.bordered;
        has_box.then_some(edges)
    }

    pub fn style(&self) -> String {
        format!(
            "display:inline-block;text-indent:0;margin-top:{}px;margin-bottom:{}px",
            -self.above, -self.below
        )
    }
}

fn is_text(node: &Node) -> bool {
    node.element_data().is_some_and(|element| element.name.ns == ns!(html))
        && !matches!(
            tag(node),
            "img"
                | "br"
                | "wbr"
                | "input"
                | "button"
                | "select"
                | "textarea"
                | "video"
                | "audio"
                | "canvas"
                | "iframe"
                | "object"
                | "embed"
                | "generated-content"
        )
}

pub fn apply(doc: &mut BaseDocument, text: &ChapterText) {
    let mut found: Vec<(NodeId, Edges, bool)> = Vec::new();
    for id in all(doc, "body *") {
        let Some(node) = doc.get_node(id).filter(|node| is_text(node)) else {
            continue;
        };
        let Some(edges) = node.primary_styles().and_then(|styles| Edges::of(&styles)) else {
            continue;
        };
        let range = text.element(id).unwrap_or_default();
        let content = &text.raw[range.clone()];
        let is_letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let in_word = (is_letter(text.raw[..range.start].chars().next_back()) && is_letter(content.chars().next()))
            || (is_letter(content.chars().next_back()) && is_letter(text.raw[range.end..].chars().next()));
        if in_word && !edges.bordered && edges.before.abs().max(edges.after.abs()) < SMALL {
            continue;
        }
        let is_short = content.trim().chars().count() <= LONGEST && !content.contains('\u{fffc}');
        found.push((id, edges, is_short));
    }
    for (id, edges, is_short) in found {
        if is_short {
            for declaration in edges.style().split(';') {
                if let Some((property, value)) = declaration.split_once(':') {
                    doc.set_style_property(id, property, value);
                }
            }
            continue;
        }
        let mut mutator = doc.mutate();
        let mut space = |width: f32| {
            let style = Attribute {
                name: name("style"),
                value: format!(
                    "display:inline-block;width:{}px;margin-right:{}px",
                    width.max(0.0),
                    width.min(0.0)
                ),
            };
            mutator.create_element(element("inline-space"), vec![style])
        };
        let (before, after) = (space(edges.before), space(edges.after));
        let first = mutator.child_ids(id).first().copied();
        if edges.before != 0.0 {
            match first {
                Some(first) => mutator.insert_nodes_before(first, &[before]),
                None => mutator.append_children(id, &[before]),
            }
        }
        if edges.after != 0.0 {
            mutator.append_children(id, &[after]);
        }
        drop(mutator);
        if let Some(line) = edges.line {
            doc.mutate().set_attribute(id, name("data-underlined"), line);
        }
    }
}
