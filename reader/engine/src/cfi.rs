use std::fmt::Write;
use std::ops::Range;

use blitz_dom::{BaseDocument, Node, NodeId};

use crate::package::Package;
use crate::text::ChapterText;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    index: usize,
    id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    package: Vec<Step>,
    content: Vec<Step>,
    offset: Option<usize>,
}

fn escape(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if "^[](),;=".contains(c) {
            out.push('^');
        }
        out.push(c);
    }
    out
}

fn push_step(out: &mut String, index: usize, id: Option<&str>) {
    let _ = write!(out, "/{index}");
    if let Some(id) = id {
        let _ = write!(out, "[{}]", escape(id));
    }
}

fn node_id(node: &Node) -> Option<&str> {
    node.attr(blitz_dom::local_name!("id")).filter(|id| !id.is_empty())
}

fn content_path(doc: &BaseDocument, text: &ChapterText, offset: usize) -> Option<(Vec<String>, String)> {
    let offset = offset.min(text.len());
    let segment = text
        .segment_at(offset)
        .filter(|s| offset <= s.start + s.len);
    let object = text.object_at(offset);
    let (mut node, tail) = match (object, segment) {
        (Some(object), _) => (doc.get_node(object)?, String::new()),
        (None, Some(segment)) => {
            let node = doc.get_node(segment.node)?;
            let parent = node.parent_node()?;
            let mut elements = 0;
            let mut units = 0;
            for child in &parent.children {
                if *child == node.id {
                    break;
                }
                let child = doc.get_node(*child)?;
                if child.is_element() {
                    elements += 1;
                    units = 0;
                } else if let Some(range) = text.element(child.id).or_else(|| text.node_range(child.id)) {
                    units += text.raw[range].encode_utf16().count();
                }
            }
            units += text.raw[segment.start..offset].encode_utf16().count();
            (parent, format!("/{}:{units}", 2 * elements + 1))
        }
        (None, None) => (doc.find_body_node()?, String::new()),
    };
    let mut steps = Vec::new();
    while let Some(parent) = node.parent_node().filter(|p| p.is_element()) {
        let before = parent
            .children
            .iter()
            .take_while(|child| **child != node.id)
            .filter(|child| doc.get_node(**child).is_some_and(Node::is_element))
            .count();
        let mut step = String::new();
        push_step(&mut step, 2 * (before + 1), node_id(node));
        steps.push(step);
        node = parent;
    }
    steps.reverse();
    Some((steps, tail))
}

pub fn write(
    package: &Package,
    section: usize,
    doc: &BaseDocument,
    text: &ChapterText,
    range: &Range<usize>,
) -> Option<String> {
    let entry = &package.sections[section];
    let mut out = String::from("epubcfi(");
    push_step(&mut out, package.spine_step, package.spine_id.as_deref());
    push_step(&mut out, entry.step, entry.id.as_deref());
    out.push('!');
    let (start, start_tail) = content_path(doc, text, range.start)?;
    if range.end <= range.start {
        out.extend(start);
        out.push_str(&start_tail);
    } else {
        let (end, end_tail) = content_path(doc, text, range.end)?;
        let shared = start.iter().zip(&end).take_while(|(a, b)| a == b).count();
        out.extend(start[..shared].iter().map(String::as_str));
        out.push(',');
        out.extend(start[shared..].iter().map(String::as_str));
        out.push_str(&start_tail);
        out.push(',');
        out.extend(end[shared..].iter().map(String::as_str));
        out.push_str(&end_tail);
    }
    out.push(')');
    Some(out)
}

pub fn parse(cfi: &str) -> Option<(Path, Option<Path>)> {
    let inner = cfi.trim().strip_prefix("epubcfi(")?.strip_suffix(')')?;
    let mut parts = vec![Path::default()];
    let mut in_content = false;
    let mut shared_content = false;
    let mut chars = inner.chars().peekable();
    let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
        let mut value = String::new();
        while let Some(c) = chars.next_if(|c| c.is_ascii_digit() || *c == '.') {
            value.push(c);
        }
        value.split('.').next().and_then(|v| v.parse::<usize>().ok())
    };
    while let Some(c) = chars.next() {
        let last = parts.last_mut()?;
        match c {
            '/' => {
                let step = Step { index: number(&mut chars)?, id: None };
                match in_content {
                    true => last.content.push(step),
                    false => last.package.push(step),
                }
            }
            '!' => in_content = true,
            ':' => last.offset = Some(number(&mut chars)?),
            '~' | '@' => {
                number(&mut chars);
            }
            '[' => {
                let mut id = String::new();
                loop {
                    match chars.next()? {
                        '^' => id.push(chars.next()?),
                        ']' => break,
                        c => id.push(c),
                    }
                }
                if last.offset.is_none() {
                    let steps = if in_content { &mut last.content } else { &mut last.package };
                    if let Some(step) = steps.last_mut() {
                        step.id = Some(id).filter(|id| !id.is_empty() && !id.starts_with(';'));
                    }
                }
            }
            ',' => {
                if parts.len() == 1 {
                    shared_content = in_content;
                }
                in_content = shared_content;
                parts.push(parts[0].clone());
            }
            ' ' => {}
            _ => return None,
        }
    }
    let mut parts = parts.into_iter();
    let first = parts.next()?;
    match (parts.next(), parts.next()) {
        (Some(start), Some(end)) => Some((start, Some(end))),
        (None, _) => Some((first, None)),
        _ => None,
    }
}

impl Path {
    pub fn section(&self, package: &Package) -> Option<usize> {
        let step = self.package.last()?;
        let by_id = step.id.as_ref().and_then(|id| {
            package
                .sections
                .iter()
                .position(|section| section.id.as_ref() == Some(id))
        });
        by_id.or_else(|| package.sections.iter().position(|section| section.step == step.index))
    }

    pub fn offset(&self, doc: &BaseDocument, text: &ChapterText) -> Option<usize> {
        let mut node = doc.try_root_element()?;
        let mut position = 0;
        for step in &self.content {
            let named = step
                .id
                .as_deref()
                .and_then(|id| doc.get_element_by_id(id))
                .and_then(|id| doc.get_node(id));
            if let Some(named) = named {
                node = named;
            } else if step.index % 2 == 0 {
                let child = node
                    .children
                    .iter()
                    .filter_map(|id| doc.get_node(*id))
                    .filter(|child| child.is_element())
                    .nth((step.index / 2).checked_sub(1)?);
                let Some(child) = child else {
                    break;
                };
                node = child;
            } else {
                return Some(self.in_text(doc, text, node, step.index / 2));
            }
            if let Some(range) = text.element(node.id) {
                position = range.start + usize::from(self.offset == Some(1) && step == self.content.last()?);
            }
        }
        Some(position.min(text.len()))
    }

    fn in_text(&self, doc: &BaseDocument, text: &ChapterText, parent: &Node, before: usize) -> usize {
        let mut elements = 0;
        let mut units = self.offset.unwrap_or(0);
        let mut position = text.element(parent.id).map_or(0, |range| range.start);
        for id in &parent.children {
            let is_element = doc.get_node(*id).is_some_and(Node::is_element);
            if is_element {
                elements += 1;
                if elements > before {
                    break;
                }
                position = text.element(*id).map_or(position, |range| range.end);
            } else if elements == before
                && let Some(range) = text.node_range(*id)
            {
                position = range.start;
                for c in text.raw[range].chars() {
                    if units < c.len_utf16() {
                        return position;
                    }
                    units -= c.len_utf16();
                    position += c.len_utf8();
                }
            }
        }
        position
    }
}

impl ChapterText {
    fn object_at(&self, offset: usize) -> Option<NodeId> {
        self.objects
            .binary_search_by_key(&offset, |(at, _)| *at)
            .ok()
            .map(|index| self.objects[index].1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_points_and_ranges() {
        let (path, end) = parse("epubcfi(/6/4[chap^]1]!/4[body]/10/3:10[xx;s=a])").unwrap();
        assert!(end.is_none());
        assert_eq!(path.package[1], Step { index: 4, id: Some("chap]1".into()) });
        assert_eq!(path.content.len(), 3);
        assert_eq!(path.offset, Some(10));
        let (start, end) = parse("epubcfi(/6/4!/4/10,/2/1:1,/3:4)").unwrap();
        let end = end.unwrap();
        assert_eq!((start.content.len(), start.offset), (4, Some(1)));
        assert_eq!((end.content.len(), end.offset), (3, Some(4)));
        assert!(parse("epubcfi(/6/4!/4").is_none());
        assert!(parse("nonsense").is_none());
        assert!(parse("epubcfi(/99999999999999999999999)").is_none());
    }
}
