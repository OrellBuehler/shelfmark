use std::collections::HashMap;

use blitz_dom::{BaseDocument, LocalName, Node, NodeId, QualName, ns};
use kurbo::Rect;
use parley::PositionedLayoutItem;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};

use crate::chapter::{InlineBox, place};
use crate::fixes::{all, name, surround, tag};

const SPACED: &str = "=≠≈≡<>≤≥+−±∓×÷·∈∉⊂⊆∪∩→←↔⇒⇔∧∨∼≪≫∝";
const OPEN: &str = "([{⌈⌊⟨⟦";
const CLOSE: &str = ")]}⌉⌋⟩⟧";
const BARS: &str = "|‖∣∥";
const LARGE: &str = "∑∏∐∫∬∭∮∯⋃⋂⋁⋀⨁⨂⨀⨆";
const WIDE: &str = "¯‾_→←↔⇒⇐⇔⏞⏟⎴⎵⏜⏝~˜^ˆ";
const TALLEST: f64 = 40.0;

fn attribute(node: &Node, name: &str) -> Option<String> {
    node.attr(LocalName::from(name)).map(str::to_string)
}

fn parts(doc: &BaseDocument, node: NodeId) -> Vec<NodeId> {
    let node = doc.get_node(node).into_iter();
    let children = node.flat_map(|node| node.children.iter().copied());
    children
        .filter(|id| doc.get_node(*id).is_some_and(Node::is_element))
        .collect()
}

fn symbol(node: &Node) -> Option<char> {
    let text = node.text_content();
    let mut chars = text.trim().chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn new(doc: &mut BaseDocument, local: &str) -> NodeId {
    doc.mutate()
        .create_element(QualName::new(None, ns!(mathml), local.into()), Vec::new())
}

fn sign(doc: &mut BaseDocument, text: &str) -> NodeId {
    let sign = new(doc, "mo");
    let mut mutator = doc.mutate();
    let text = mutator.create_text_node(text);
    mutator.append_children(sign, &[text]);
    sign
}

fn fence(doc: &mut BaseDocument, id: NodeId) {
    let get = |name: &str, usual: &str| {
        let value = doc.get_node(id).and_then(|node| attribute(node, name));
        value.map_or(usual.to_string(), |value| value.trim().to_string())
    };
    let (open, close, separators) = (get("open", "("), get("close", ")"), get("separators", ","));
    let separators: Vec<char> = separators.chars().filter(|c| !c.is_whitespace()).collect();
    let children = parts(doc, id);
    for (index, child) in children.iter().enumerate().skip(1) {
        if let Some(separator) = separators.get(index - 1).or(separators.last()) {
            let sign = sign(doc, &separator.to_string());
            doc.mutate().insert_nodes_before(*child, &[sign]);
        }
    }
    let (open, close) = (sign(doc, &open), sign(doc, &close));
    let mut mutator = doc.mutate();
    match children.first() {
        Some(first) => mutator.insert_nodes_before(*first, &[open]),
        None => mutator.append_children(id, &[open]),
    }
    mutator.append_children(id, &[close]);
}

fn wrap(doc: &mut BaseDocument, local: &str, nodes: &[NodeId]) -> NodeId {
    let wrapper = new(doc, local);
    if let Some(first) = nodes.first() {
        let mut mutator = doc.mutate();
        mutator.insert_nodes_before(*first, &[wrapper]);
        mutator.append_children(wrapper, nodes);
    }
    wrapper
}

fn root(doc: &mut BaseDocument, id: NodeId, has_index: bool) {
    let mut children = parts(doc, id);
    let index = (has_index && children.len() > 1).then(|| children.split_off(1));
    let sign = sign(doc, "√");
    if children.is_empty() {
        doc.mutate().append_children(id, &[sign]);
        return;
    }
    let content = wrap(doc, "math-root", &children);
    let mut mutator = doc.mutate();
    mutator.set_attribute(sign, name("data-stretch"), "root");
    mutator.insert_nodes_before(content, &[sign]);
    mutator.insert_nodes_before(sign, index.as_deref().unwrap_or_default());
}

fn scripts(doc: &mut BaseDocument, id: NodeId) {
    let children = parts(doc, id);
    let Some((base, scripts)) = children.split_first() else {
        return;
    };
    let is_prescripts = |id: &NodeId| doc.get_node(*id).is_some_and(|node| tag(node) == "mprescripts");
    let split = scripts.iter().position(is_prescripts).unwrap_or(scripts.len());
    let (after, before) = scripts.split_at(split);
    for scripts in after.chunks(2) {
        wrap(doc, "math-scripts", scripts);
    }
    for scripts in before.get(1..).unwrap_or_default().chunks(2) {
        let wrapper = wrap(doc, "math-scripts", scripts);
        doc.mutate().insert_nodes_before(*base, &[wrapper]);
    }
}

fn style_of(node: &Node) -> String {
    let mut style = String::new();
    let mut set = |property: &str, value: &str| {
        let value: String = value.chars().filter(|c| !matches!(c, ';' | '}' | '{')).collect();
        style.push_str(&format!("{property}:{value};"));
    };
    let get = |name: &str| attribute(node, name);
    for (name, property) in [
        ("mathcolor", "color"),
        ("mathbackground", "background-color"),
        ("mathsize", "font-size"),
    ] {
        if let Some(value) = get(name) {
            set(property, &value);
        }
    }
    if let Some(variant) = get("mathvariant") {
        let has = |word: &str| variant.contains(word);
        set("font-style", if has("italic") { "italic" } else { "normal" });
        set("font-weight", if has("bold") { "bold" } else { "normal" });
        if has("monospace") || has("sans-serif") {
            set("font-family", if has("mono") { "monospace" } else { "sans-serif" });
        }
    }
    match tag(node) {
        "mspace" => {
            for name in ["width", "height"] {
                if let Some(value) = get(name) {
                    set(name, &value);
                }
            }
        }
        "mtd" => {
            let row = node.parent_node();
            let table = row.and_then(Node::parent_node);
            let index = node.child_index().unwrap_or(0);
            let align = get("columnalign").or_else(|| {
                let from = |node: Option<&Node>| attribute(node?, "columnalign");
                let list = from(row).or_else(|| from(table))?;
                let words: Vec<&str> = list.split_whitespace().collect();
                words.get(index).or(words.last()).map(|word| word.to_string())
            });
            if let Some(align) = align {
                set("text-align", &align);
            }
        }
        "menclose" => {
            let notation = get("notation").unwrap_or_else(|| "longdiv".into());
            for word in notation.split_whitespace() {
                match word {
                    "box" | "roundedbox" | "circle" => set("border", "1px solid"),
                    "top" | "longdiv" | "actuarial" => set("border-top", "1px solid"),
                    "bottom" | "left" | "right" => set(&format!("border-{word}"), "1px solid"),
                    "horizontalstrike" | "updiagonalstrike" | "downdiagonalstrike" => {
                        set("text-decoration", "line-through");
                    }
                    _ => {}
                }
                match word {
                    "roundedbox" => set("border-radius", ".4em"),
                    "circle" => set("border-radius", "50%"),
                    "longdiv" => set("border-left", "1px solid"),
                    "actuarial" => set("border-right", "1px solid"),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    style
}

pub fn prepare(doc: &mut BaseDocument) {
    let mut spaces = Vec::new();
    let mut around = Vec::new();
    let mut styles = Vec::new();
    let mut nodes = all(doc, "math");
    if nodes.is_empty() {
        return;
    }
    for id in all(doc, "math mfenced") {
        fence(doc, id);
    }
    for id in all(doc, "math msubsup, math mmultiscripts") {
        scripts(doc, id);
    }
    for id in all(doc, "math msqrt") {
        root(doc, id, false);
    }
    for id in all(doc, "math mroot") {
        root(doc, id, true);
    }
    while let Some(node) = nodes.pop().and_then(|id| doc.get_node(id)) {
        let style = style_of(node);
        if !style.is_empty() {
            styles.push((node.id, style));
        }
        match tag(node) {
            "mo" => {
                let text = node.text_content();
                let text = text.trim();
                let has_before = node.backward(1).is_some_and(|before| tag(before) != "mo");
                if !text.is_empty() && text.chars().all(|c| SPACED.contains(c)) && has_before {
                    around.push((node.id, "\u{2009}", "\u{2009}"));
                } else if matches!(text, "," | ";") {
                    around.push((node.id, "", "\u{2009}"));
                }
                continue;
            }
            "ms" => {
                around.push((node.id, "\"", "\""));
                continue;
            }
            "mi" | "mn" | "mtext" | "annotation" | "annotation-xml" => continue,
            _ => {}
        }
        for child in node.children.iter().filter_map(|id| doc.get_node(*id)) {
            match child.text_data() {
                Some(text) if text.content.trim().is_empty() => spaces.push(child.id),
                _ => nodes.push(child.id),
            }
        }
    }
    let mut mutator = doc.mutate();
    for id in spaces {
        mutator.remove_node(id);
    }
    drop(mutator);
    for (id, before, after) in around {
        surround(doc, id, before, after);
    }
    for (id, style) in styles {
        let own = doc.get_node(id).and_then(|node| attribute(node, "style"));
        let style = style + &own.unwrap_or_default();
        doc.mutate().set_attribute(id, name("style"), &style);
    }
    for id in all(doc, "math mo:not([data-stretch])") {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        let wanted = attribute(node, "stretchy").is_none_or(|value| value != "false");
        let kind = match symbol(node).filter(|_| wanted) {
            Some(c) if [OPEN, CLOSE, BARS].iter().any(|list| list.contains(c)) => "tall",
            Some(c) if WIDE.contains(c) => "wide",
            _ if symbol(node).is_some_and(|c| LARGE.contains(c)) => "large",
            _ => continue,
        };
        doc.mutate().set_attribute(id, name("data-stretch"), kind);
    }
}

fn ink(doc: &BaseDocument, node: &Node) -> Option<Rect> {
    if node
        .element_data()
        .is_some_and(|element| element.inline_layout_data.is_some())
        && is_box(node)
    {
        return Some(frame(doc, node));
    }
    let Some(text) = node.children.first().filter(|id| is_text(doc, **id)) else {
        let children = node.children.iter().filter_map(|id| doc.get_node(*id));
        return children.filter_map(|child| ink(doc, child)).reduce(|a, b| a.union(b));
    };
    let line_box = InlineBox::around(doc, *text)?;
    let layout = &line_box.text.layout;
    let scale = layout.scale();
    let mut found: Option<Rect> = None;
    for item in layout.lines().flat_map(|line| line.items().collect::<Vec<_>>()) {
        let PositionedLayoutItem::GlyphRun(run) = item else {
            continue;
        };
        if ![node.id, *text].contains(&run.style().brush.id) {
            continue;
        }
        let (font, size) = (run.run().font(), run.run().font_size());
        let font = skrifa::FontRef::from_index(font.data.as_ref(), font.index).ok()?;
        let metrics = font.glyph_metrics(Size::new(size), LocationRef::default());
        for glyph in run.positioned_glyphs() {
            let Some(bounds) = metrics.bounds(skrifa::GlyphId::new(glyph.id)) else {
                continue;
            };
            let area = line_box.rect(
                (glyph.x + bounds.x_min) / scale,
                (glyph.y - bounds.y_max) / scale,
                (glyph.x + bounds.x_max) / scale,
                (glyph.y - bounds.y_min) / scale,
            );
            found = Some(found.map_or(area, |found| found.union(area)));
        }
    }
    found
}

fn is_text(doc: &BaseDocument, id: NodeId) -> bool {
    doc.get_node(id).is_some_and(Node::is_text_node)
}

fn is_box(node: &Node) -> bool {
    matches!(
        tag(node),
        "mfrac" | "mtable" | "math-root" | "munder" | "mover" | "munderover" | "menclose"
    )
}

fn frame(doc: &BaseDocument, node: &Node) -> Rect {
    let size = node.final_layout().size;
    place(doc, node).transform_rect_bbox(Rect::new(0.0, 0.0, size.width as f64, size.height as f64))
}

fn extent(doc: &BaseDocument, node: &Node, known: &HashMap<NodeId, Rect>) -> Option<Rect> {
    if let Some(known) = known.get(&node.id) {
        return Some(*known);
    }
    if is_box(node) {
        return Some(frame(doc, node));
    }
    let children = node.children.iter().filter_map(|id| doc.get_node(*id));
    children
        .filter_map(|child| extent(doc, child, known))
        .reduce(|a, b| a.union(b))
}

fn is_scripted(node: &Node) -> bool {
    matches!(tag(node), "msup" | "msub" | "msubsup" | "mmultiscripts" | "mstyle")
}

fn base<'a>(doc: &'a BaseDocument, node: &Node) -> Option<&'a Node> {
    let mut children = node.children.iter().filter_map(|id| doc.get_node(*id));
    children.find(|child| tag(child) != "math-scripts")
}

fn operator<'a>(doc: &'a BaseDocument, mut node: &'a Node) -> &'a Node {
    while is_scripted(node)
        && let Some(base) = base(doc, node)
    {
        node = base;
    }
    node
}

fn fences(doc: &BaseDocument) -> Vec<(NodeId, Rect)> {
    let mut rows = Vec::new();
    for mut node in all(doc, "mo[data-stretch=tall]")
        .into_iter()
        .filter_map(|id| doc.get_node(id))
    {
        while let Some(parent) = node.parent_node() {
            node = parent;
            if !is_scripted(parent) {
                break;
            }
        }
        if !rows.contains(&node.id) {
            rows.push(node.id);
        }
    }
    let mut found = Vec::new();
    for row in rows.into_iter().rev() {
        let items = doc.get_node(row).into_iter().flat_map(|row| row.children.iter());
        let items: Vec<&Node> = items.filter_map(|id| doc.get_node(*id)).collect();
        let mut waiting: Vec<(usize, NodeId, char)> = Vec::new();
        let mut spans = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let sign = operator(doc, item);
            if sign.attr(LocalName::from("data-stretch")) != Some("tall") {
                continue;
            }
            let c = symbol(sign).unwrap_or(' ');
            let is_partner = |open: &(usize, NodeId, char)| match BARS.contains(c) {
                true => open.2 == c,
                false => !BARS.contains(open.2),
            };
            let open = waiting.iter().rposition(is_partner).filter(|_| !OPEN.contains(c));
            match open {
                Some(open) => {
                    let (start, node, _) = waiting[open];
                    waiting.truncate(open);
                    spans.extend([(node, start + 1..index), (sign.id, start + 1..index)]);
                }
                None if CLOSE.contains(c) => spans.push((sign.id, 0..index)),
                None => waiting.push((index, sign.id, c)),
            }
        }
        spans.extend(
            waiting
                .into_iter()
                .map(|(start, node, _)| (node, start + 1..items.len())),
        );
        for (id, span) in spans {
            let content = items[span].iter().filter_map(|item| extent(doc, item, &HashMap::new()));
            found.extend(content.reduce(|a, b| a.union(b)).map(|area| (id, area)));
        }
    }
    found
}

fn em(node: &Node) -> f64 {
    let styles = node.primary_styles();
    styles.map_or(16.0, |styles| styles.get_font().font_size.computed_size().px() as f64)
}

pub fn stretch(doc: &mut BaseDocument) -> bool {
    let scale = doc.viewport().scale() as f64;
    let mut styles: Vec<(NodeId, String)> = Vec::new();
    let mut known: HashMap<NodeId, Rect> = HashMap::new();
    let mut tall = fences(doc);
    for id in all(doc, "math-root") {
        let sign = doc.get_node(id).and_then(|node| node.backward(1));
        tall.extend(
            sign.zip(doc.get_node(id))
                .map(|(sign, node)| (sign.id, frame(doc, node))),
        );
    }
    for (id, around) in tall {
        let Some((node, ink)) = doc.get_node(id).and_then(|node| Some((node, ink(doc, node)?))) else {
            continue;
        };
        let is_root = node.attr(LocalName::from("data-stretch")) == Some("root");
        if ink.height() <= 0.0 || !is_root && around.height() <= ink.height() * 1.1 {
            continue;
        }
        let factor = (around.height() / ink.height()).min(TALLEST);
        let top = frame(doc, node).y0;
        let shift = around.y0 - top - factor * (ink.y0 - top);
        styles.push((
            id,
            format!("transform-origin:0 0;transform:translateY({shift}px) scaleY({factor})"),
        ));
        known.insert(id, Rect::new(ink.x0, around.y0, ink.x1, around.y1));
        if let Some(index) = node.backward(1).filter(|_| is_root) {
            let raise = around.height() * 0.45 * scale;
            styles.push((index.id, format!("display:inline-block;vertical-align:{raise}px")));
        }
    }
    for id in all(doc, "mo[data-stretch=wide]") {
        let node = doc.get_node(id);
        let parent = node.and_then(Node::parent_node);
        let (Some(node), Some(parent)) = (node, parent.filter(|parent| is_box(parent))) else {
            continue;
        };
        let base = base(doc, parent).filter(|base| base.id != id);
        let Some((own, base)) = ink(doc, node).zip(base.and_then(|base| ink(doc, base))) else {
            continue;
        };
        let factor = (base.width() / own.width().max(1.0)).max(1.0);
        let gap = em(parent) * 0.15;
        let is_above = tag(parent) == "mover" || tag(parent) == "munderover" && node.forward(1).is_none();
        let shift = match is_above {
            true => base.y0 - gap - own.y1,
            false => base.y1 + gap - own.y0,
        };
        styles.push((id, format!("transform:translateY({shift}px) scaleX({factor})")));
    }
    for id in all(doc, "msup, msub, msubsup, mmultiscripts") {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        let Some(base) = base(doc, node).and_then(|base| extent(doc, base, &known)) else {
            continue;
        };
        for script in parts(doc, id).into_iter().filter_map(|id| doc.get_node(id)) {
            let size = em(script);
            let middle = ink(doc, script).map(|area| area.center().y);
            let style = match (tag(script), tag(node), middle) {
                ("math-scripts", ..) => format!("height:{}px;justify-content:space-between", base.height() + size),
                (_, "msup", Some(middle)) if script.child_index() > Some(0) => {
                    format!(
                        "display:inline-block;vertical-align:{}px",
                        ((middle - base.y0).max(0.0) + 0.5 * size) * scale
                    )
                }
                (_, "msub", Some(middle)) if script.child_index() > Some(0) => {
                    format!(
                        "display:inline-block;vertical-align:{}px",
                        ((middle - base.y1).min(0.0) - 0.3 * size) * scale
                    )
                }
                _ => continue,
            };
            styles.push((script.id, style));
        }
    }
    let mut mutator = doc.mutate();
    for (id, style) in &styles {
        let own = mutator.doc.get_node(*id).and_then(|node| attribute(node, "style"));
        let style = format!("{};{style}", own.unwrap_or_default());
        mutator.set_attribute(*id, name("style"), &style);
    }
    !styles.is_empty()
}
