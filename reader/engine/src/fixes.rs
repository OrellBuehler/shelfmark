use blitz_dom::{Attribute, BaseDocument, Node, NodeId, QualName, local_name, ns};

const SPACED: &str = "=≠≈≡<>≤≥+−±∓×÷·∈∉⊂⊆∪∩→←↔⇒⇔∧∨∼≪≫∝";

fn all(doc: &BaseDocument, selector: &str) -> Vec<NodeId> {
    doc.query_selector_all(selector)
        .map(|found| found.to_vec())
        .unwrap_or_default()
}

fn name(local: &str) -> QualName {
    QualName::new(None, ns!(), local.into())
}

fn span(kind: &str) -> (QualName, Vec<Attribute>) {
    let attribute = Attribute {
        name: name(kind),
        value: "".into(),
    };
    (QualName::new(None, ns!(html), local_name!("span")), vec![attribute])
}

fn tag(node: &Node) -> &str {
    node.element_data().map_or("", |element| &element.name.local)
}

pub fn apply(doc: &mut BaseDocument) {
    captions(doc);
    ruby(doc);
    math(doc);
    lists(doc);
    quotes(doc);
}

fn surround(doc: &mut BaseDocument, node: NodeId, before: &str, after: &str) {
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

fn quotes(doc: &mut BaseDocument) {
    for quote in all(doc, "q") {
        let mut depth = 0;
        let mut language = String::new();
        let mut current = doc.get_node(quote);
        while let Some(node) = current {
            depth += usize::from(tag(node) == "q");
            if language.is_empty() {
                language = node.attr(local_name!("lang")).unwrap_or_default().to_lowercase();
            }
            current = node.parent_node();
        }
        let marks = match language.get(..2).unwrap_or_default() {
            "de" | "cs" | "bg" => [("„", "“"), ("‚", "‘")],
            "fr" => [("«\u{a0}", "\u{a0}»"), ("“", "”")],
            "it" | "es" | "pt" | "ru" | "uk" | "el" => [("«", "»"), ("“", "”")],
            "ja" => [("「", "」"), ("『", "』")],
            _ => [("“", "”"), ("‘", "’")],
        };
        let (before, after) = marks[(depth + 1) % 2];
        surround(doc, quote, before, after);
    }
}

fn lists(doc: &mut BaseDocument) {
    for list in all(doc, "ol[start]") {
        let start = doc.get_node(list).and_then(|node| node.attr(local_name!("start")));
        if start.is_some_and(|start| start.trim().parse() == Ok(0)) {
            doc.mutate().clear_attribute(list, name("start"));
        }
    }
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

fn math(doc: &mut BaseDocument) {
    let mut spaces = Vec::new();
    let mut operators = Vec::new();
    let mut nodes = all(doc, "math");
    while let Some(node) = nodes.pop().and_then(|id| doc.get_node(id)) {
        match tag(node) {
            "mo" => {
                let text = node.text_content();
                if !text.trim().is_empty() && text.trim().chars().all(|c| SPACED.contains(c)) {
                    let unary = node.backward(1).is_none_or(|before| tag(before) == "mo");
                    if !unary {
                        operators.push(node.id);
                    }
                }
                continue;
            }
            "mi" | "mn" | "mtext" | "ms" | "annotation" | "annotation-xml" => continue,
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
    for id in operators {
        surround(doc, id, "\u{2009}", "\u{2009}");
    }
    for id in all(doc, "mfenced") {
        surround(doc, id, "(", ")");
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

pub fn mark_vertical(doc: &mut BaseDocument) {
    let root = doc.root_element().id;
    doc.mutate().set_attribute(root, name("data-vertical"), "");
}
