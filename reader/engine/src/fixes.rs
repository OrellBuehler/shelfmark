use blitz_dom::{Attribute, BaseDocument, CopyStyleGetters, Node, NodeId, QualName, local_name, ns};
use style::properties::ComputedValues;
use style::values::computed::Length;
use style::values::computed::font::LineHeight;
use style::values::generics::box_::BaselineShift;
use style::values::specified::box_::{DisplayInside, DisplayOutside};

use crate::math;

pub fn all(doc: &BaseDocument, selector: &str) -> Vec<NodeId> {
    doc.query_selector_all(selector)
        .map(|found| found.to_vec())
        .unwrap_or_default()
}

pub fn name(local: &str) -> QualName {
    QualName::new(None, ns!(), local.into())
}

pub fn element(local: &str) -> QualName {
    QualName::new(None, ns!(html), local.into())
}

fn span(kind: &str) -> (QualName, Vec<Attribute>) {
    let attribute = Attribute {
        name: name(kind),
        value: "".into(),
    };
    (element("span"), vec![attribute])
}

pub fn tag(node: &Node) -> &str {
    node.element_data().map_or("", |element| &element.name.local)
}

pub fn rename(doc: &mut BaseDocument, node: NodeId, name: &str) {
    if let Some(element) = doc.get_node_mut(node).and_then(|node| node.element_data_mut()) {
        element.name.local = name.into();
    }
}

pub fn custom(styles: &ComputedValues, name: &str) -> Option<String> {
    let value = styles
        .custom_properties()
        .get_for_cssom(&style::Atom::from(name))?
        .to_variable_value();
    Some(value.css_text().trim().to_string())
}

pub fn apply(doc: &mut BaseDocument) {
    captions(doc);
    ruby(doc);
    math::prepare(doc);
}

pub fn surround(doc: &mut BaseDocument, node: NodeId, before: &str, after: &str) {
    let first = doc.get_node(node).and_then(|node| node.children.first().copied());
    let mut mutator = doc.mutate();
    let before = mutator.create_text_node(before);
    let after = mutator.create_text_node(after);
    match first {
        Some(first) => mutator.insert_nodes_before(first, &[before]),
        None => mutator.append_children(node, &[before]),
    }
    mutator.append_children(node, &[after]);
}

fn captions(doc: &mut BaseDocument) {
    for caption in all(doc, "table > caption") {
        if let Some(table) = doc.get_node(caption).and_then(|node| node.parent) {
            doc.mutate().insert_nodes_before(table, &[caption]);
        }
    }
}

fn ruby(doc: &mut BaseDocument) {
    for ruby in all(doc, "ruby") {
        let Some(node) = doc.get_node(ruby) else {
            continue;
        };
        let children: Vec<(NodeId, bool, bool)> = node
            .children
            .iter()
            .filter_map(|id| doc.get_node(*id))
            .map(|child| {
                let blank = child.text_data().is_some_and(|text| text.content.trim().is_empty());
                (
                    child.id,
                    matches!(tag(child), "rt" | "rtc"),
                    blank || tag(child) == "rp",
                )
            })
            .collect();
        let mut mutator = doc.mutate();
        let mut base = Vec::new();
        for (child, is_text, ignored) in children {
            if ignored {
                continue;
            }
            if !is_text {
                base.push(child);
                continue;
            }
            let (name, attributes) = span("data-ruby");
            let pair = mutator.create_element(name.clone(), attributes);
            let inner = mutator.create_element(name, Vec::new());
            mutator.insert_nodes_before(child, &[pair]);
            mutator.append_children(inner, &base);
            mutator.append_children(pair, &[inner, child]);
            base.clear();
        }
    }
}

pub fn style_drawings(doc: &mut BaseDocument, mut css: String) {
    let mut drawings = all(doc, "svg");
    drawings.retain(|id| {
        let parent = doc.get_node(*id).and_then(Node::parent_node);
        parent.is_none_or(|parent| tag(parent) != "svg")
    });
    if drawings.is_empty() {
        return;
    }
    for sheet in all(doc, "style") {
        css.extend(doc.get_node(sheet).map(Node::text_content));
    }
    if !["fill", "stroke", "stop-", "text-anchor"]
        .iter()
        .any(|word| css.contains(word))
    {
        return;
    }
    for drawing in drawings {
        let first = doc.get_node(drawing).and_then(|node| node.children.first().copied());
        let Some(first) = first else {
            continue;
        };
        let mut mutator = doc.mutate();
        let sheet = mutator.create_element(QualName::new(None, ns!(svg), "copied-style".into()), Vec::new());
        let text = mutator.create_text_node(&css);
        mutator.append_children(sheet, &[text]);
        mutator.insert_nodes_before(first, &[sheet]);
        drop(mutator);
        if let Some(element) = doc.get_node_mut(sheet).and_then(|node| node.element_data_mut()) {
            element.name.local = local_name!("style");
        }
    }
}

pub fn describe_missing_pictures(doc: &mut BaseDocument) -> bool {
    let missing: Vec<(NodeId, String)> = all(doc, "img[alt]")
        .into_iter()
        .filter_map(|id| {
            let element = doc.get_node(id)?.element_data()?;
            let alt = element.attr(local_name!("alt"))?.trim();
            (element.image_data().is_none() && !alt.is_empty()).then(|| (id, alt.to_string()))
        })
        .collect();
    let mut mutator = doc.mutate();
    for (id, alt) in &missing {
        let (name, attributes) = span("data-alt");
        let label = mutator.create_element(name, attributes);
        let text = mutator.create_text_node(alt);
        mutator.append_children(label, &[text]);
        mutator.insert_nodes_before(*id, &[label]);
    }
    !missing.is_empty()
}

pub fn shrink_wide_tables(doc: &mut BaseDocument) -> bool {
    let width = doc.root_element().final_layout().size.width;
    let mut wide = all(doc, "table");
    wide.retain(|id| {
        doc.get_node(*id)
            .is_some_and(|table| table.absolute_position(0.0, 0.0).x + table.final_layout().size.width > width + 1.0)
    });
    let mut mutator = doc.mutate();
    for id in &wide {
        mutator.set_attribute(*id, name("data-wide"), "");
    }
    !wide.is_empty()
}

pub fn scale_shifts(doc: &mut BaseDocument) {
    let scale = doc.viewport().scale();
    let mut shifts = Vec::new();
    for id in all(doc, "body *") {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        let Some(styles) = node.primary_styles() else {
            continue;
        };
        let BaselineShift::Length(shift) = styles.get_box().get_baseline_shift() else {
            continue;
        };
        let display = styles.clone_display();
        let own = node.attr(local_name!("style")).unwrap_or_default();
        let is_box = display.inside() != DisplayInside::Flow
            || matches!(tag(node), "img" | "svg" | "iframe")
            || own.contains("inline-block");
        if display.outside() != DisplayOutside::Inline || !is_box {
            continue;
        }
        let line = match styles.get_font().line_height {
            LineHeight::Normal => 1.2 * styles.get_font().font_size.computed_size().px(),
            LineHeight::Number(number) => number.0 * styles.get_font().font_size.computed_size().px(),
            LineHeight::Length(length) => length.0.px(),
        };
        let shift = shift.resolve(Length::new(line)).px();
        if shift != 0.0 {
            shifts.push((id, shift * scale));
        }
    }
    for (id, shift) in shifts {
        doc.set_style_property(id, "vertical-align", &format!("{shift}px"));
    }
}

pub fn mark_vertical(doc: &mut BaseDocument) {
    let root = doc.root_element().id;
    doc.mutate().set_attribute(root, name("data-vertical"), "");
}
