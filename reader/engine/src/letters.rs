use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, Range};

use blitz_dom::{BaseDocument, CopyStyleGetters, Node, NodeId};
use skrifa::raw::TableProvider;
use style::computed_values::{direction, font_variant_caps, unicode_bidi, white_space_collapse};
use style::properties::ComputedValues;
use style::servo_arc::Arc;
use style::values::generics::length::LengthOrNumber;
use style::values::specified::box_::DisplayOutside;
use style::values::specified::text::TextTransformCase;
use unicode_normalization::char::is_combining_mark;

use crate::chapter::InlineBox;
use crate::fixes::{all, name, surround};
use crate::text::ChapterText;

pub fn is_inline(node: &Node) -> bool {
    node.primary_styles()
        .is_some_and(|styles| styles.clone_display().outside() == DisplayOutside::Inline)
}

fn styled(doc: &BaseDocument, node: NodeId) -> Option<impl Deref<Target = Arc<ComputedValues>>> {
    doc.get_node(node)?.primary_styles()
}

fn first_letter(text: &str) -> Option<Range<usize>> {
    let is_mark = |c: char| {
        c.is_ascii_punctuation() && c != '-'
            || matches!(c, '«' | '»' | '‹' | '›' | '¡' | '¿' | '…' | '\u{2018}'..='\u{201f}' | '\u{3001}'..='\u{301f}')
    };
    let start = text.len() - text.trim_start().len();
    let mut found = None;
    for (index, c) in text[start..].char_indices() {
        let end = start + index + c.len_utf8();
        match found {
            None if c.is_alphanumeric() => found = Some(end),
            None if is_mark(c) || (index > 0 && matches!(c, '\u{a0}' | '\u{202f}')) => {}
            None => return None,
            Some(_) if is_combining_mark(c) || is_mark(c) => found = Some(end),
            Some(_) => break,
        }
    }
    found.map(|end| start..end)
}

pub fn wrap_first_letters(doc: &mut BaseDocument, text: &mut ChapterText, selectors: &[String]) {
    let mut letters: BTreeMap<usize, (usize, String)> = BTreeMap::new();
    for (index, selector) in selectors.iter().enumerate() {
        for node in all(doc, selector) {
            if doc.get_node(node).is_none_or(is_inline) {
                continue;
            }
            let Some(range) = text.element(node) else {
                continue;
            };
            if let Some(letter) = first_letter(&text.raw[range.clone()]) {
                let start = range.start + letter.start;
                let (_, rules) = letters
                    .entry(start)
                    .or_insert((range.start + letter.end, String::new()));
                rules.push_str(&format!("{} ", index + 1));
            }
        }
    }
    let (ranges, rules): (Vec<_>, Vec<_>) = letters
        .into_iter()
        .map(|(start, (end, rules))| (start..end, rules))
        .unzip();
    for (wrapper, index) in text.wrap(doc, &ranges, "first-letter") {
        doc.mutate()
            .set_attribute(wrapper, name("data-for"), rules[index].trim_end());
    }
}

struct Line {
    node: NodeId,
    end: usize,
    rules: String,
}

pub struct FirstLines {
    words: Vec<(NodeId, usize, usize)>,
    lines: Vec<Line>,
}

impl FirstLines {
    pub fn find(doc: &mut BaseDocument, text: &mut ChapterText, selectors: &[String]) -> Self {
        let mut found: BTreeMap<usize, (usize, Line)> = BTreeMap::new();
        for (index, selector) in selectors.iter().enumerate() {
            for node in all(doc, selector) {
                if doc.get_node(node).is_none_or(is_inline) {
                    continue;
                }
                let Some(range) = text.element(node) else {
                    continue;
                };
                let ends = line_end(doc, text, &range, 1).zip(line_end(doc, text, &range, 2));
                let Some((end, next)) = ends else {
                    continue;
                };
                let (_, line) = found.entry(range.start).or_insert_with(|| {
                    let rules = String::new();
                    (next, Line { node, end, rules })
                });
                line.rules.push_str(&format!("{} ", index + 1));
            }
        }
        let mut ranges = Vec::new();
        let mut owners = Vec::new();
        let mut lines = Vec::new();
        let mut last = 0;
        for (start, (next, line)) in found {
            if start < last {
                continue;
            }
            last = next;
            let mut at = start;
            for word in text.raw[start..next].split_inclusive(char::is_whitespace) {
                ranges.push(at..at + word.len());
                owners.push(lines.len());
                at += word.len();
            }
            lines.push(line);
        }
        let words = text.wrap(doc, &ranges, "first-line");
        let words = words
            .into_iter()
            .map(|(node, index)| (node, owners[index], ranges[index].start))
            .collect();
        let found = Self { words, lines };
        found.mark(doc);
        found
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    fn mark(&self, doc: &mut BaseDocument) {
        for (word, line, start) in &self.words {
            let line = &self.lines[*line];
            let rules = if *start < line.end { line.rules.trim_end() } else { "" };
            doc.mutate().set_attribute(*word, name("data-for"), rules);
        }
    }

    pub fn shorten(&mut self, doc: &mut BaseDocument, text: &ChapterText) -> bool {
        let mut changed = false;
        for line in &mut self.lines {
            let end = text.element(line.node).and_then(|range| line_end(doc, text, &range, 1));
            if let Some(end) = end.filter(|end| *end < line.end) {
                line.end = end;
                changed = true;
            }
        }
        if changed {
            self.mark(doc);
        }
        changed
    }
}

fn line_end(doc: &BaseDocument, text: &ChapterText, range: &Range<usize>, count: usize) -> Option<usize> {
    let segments = text.segments_in(range);
    let first = segments
        .iter()
        .find(|segment| !segment.drawn && !text.raw[segment.start..segment.start + segment.len].trim().is_empty())?;
    let line_box = InlineBox::around(doc, first.node)?;
    let layout = &line_box.text.layout;
    let last = layout.lines().take(count).next_back()?;
    if layout.lines().count() <= count {
        let end = segments
            .iter()
            .rfind(|segment| InlineBox::around(doc, segment.node).is_some_and(|other| other.node == line_box.node))?;
        return Some((end.start + end.len).min(range.end));
    }
    let (node, source) = line_box
        .text
        .offset_map
        .source_position(last.text_range().end, parley_web::Affinity::Downstream)?;
    text.offset(NodeId::from_u64(node), source)
        .map(|end| end.min(range.end))
}

pub fn override_directions(doc: &mut BaseDocument) {
    let mut found = Vec::new();
    for id in all(doc, "*") {
        let Some(styles) = styled(doc, id) else {
            continue;
        };
        let isolated = match styles.clone_unicode_bidi() {
            unicode_bidi::T::BidiOverride => false,
            unicode_bidi::T::IsolateOverride => true,
            _ => continue,
        };
        let turn = match styles.clone_direction() {
            direction::T::Rtl => '\u{202e}',
            direction::T::Ltr => '\u{202d}',
        };
        found.push((id, isolated, turn));
    }
    for (id, isolated, turn) in found {
        let (open, close) = if isolated { ("\u{2068}", "\u{2069}") } else { ("", "") };
        surround(doc, id, &format!("{open}{turn}"), &format!("\u{202c}{close}"));
    }
}

pub fn expand_tabs(doc: &mut BaseDocument, text: &mut ChapterText) {
    let mut changes = Vec::new();
    for index in 0..text.segments.len() {
        let (node, range) = {
            let segment = &text.segments[index];
            (segment.node, segment.start..segment.start + segment.len)
        };
        if text.segments[index].drawn || !text.raw[range].contains('\t') {
            continue;
        }
        let parent = doc.get_node(node).and_then(|node| node.parent);
        let Some(styles) = parent.and_then(|parent| styled(doc, parent)) else {
            continue;
        };
        use white_space_collapse::T;
        if !matches!(styles.clone_white_space_collapse(), T::Preserve | T::BreakSpaces) {
            continue;
        }
        let size = match styles.get_tab_size() {
            LengthOrNumber::Number(count) => count.0,
            LengthOrNumber::Length(length) => {
                length.px() / (styles.get_font().font_size.computed_size().px() * 0.6).max(1.0)
            }
        };
        changes.push((node, text.expand_tabs(index, (size.round() as usize).clamp(1, 100))));
    }
    let mut mutator = doc.mutate();
    for (node, content) in changes {
        mutator.set_node_text(node, &content);
    }
}

fn has_small_capitals(font: &peniko::FontData) -> bool {
    let has = || {
        let font = skrifa::FontRef::from_index(font.data.as_ref(), font.index).ok()?;
        let features = font.gsub().ok()?.feature_list().ok()?;
        let tag = skrifa::Tag::new(b"smcp");
        Some(
            features
                .feature_records()
                .iter()
                .any(|record| record.feature_tag() == tag),
        )
    };
    has().unwrap_or(false)
}

pub fn shrink_small_capitals(doc: &mut BaseDocument, text: &mut ChapterText) -> bool {
    let mut fonts: HashMap<(u64, u32), bool> = HashMap::new();
    let mut ranges = Vec::new();
    for segment in &text.segments {
        let parent = doc.get_node(segment.node).and_then(|node| node.parent);
        let Some(styles) = parent.and_then(|parent| styled(doc, parent)) else {
            continue;
        };
        if styles.get_font().font_variant_caps == font_variant_caps::T::Normal
            || styles.clone_text_transform().case() == TextTransformCase::Uppercase
        {
            continue;
        }
        let Some(line_box) = InlineBox::around(doc, segment.node) else {
            continue;
        };
        let position = |offset| {
            let map = &line_box.text.offset_map;
            map.layout_offset(segment.node.as_u64(), segment.to_layout(offset))
        };
        let content = segment.start..segment.start + segment.len;
        let (Some(start), Some(end)) = (position(content.start), position(content.end)) else {
            continue;
        };
        let real = line_box
            .text
            .layout
            .lines()
            .flat_map(|line| line.runs())
            .find(|run| run.text_range().start < end && run.text_range().end > start)
            .is_some_and(|run| {
                let font = run.font();
                *fonts
                    .entry((font.data.id(), font.index))
                    .or_insert_with(|| has_small_capitals(font))
            });
        if real {
            continue;
        }
        for (index, c) in text.raw[content.clone()].char_indices() {
            let at = content.start + index;
            if c.is_lowercase() || (is_combining_mark(c) && ranges.last().is_some_and(|r: &Range<usize>| r.end == at)) {
                match ranges.last_mut() {
                    Some(range) if range.end == at && at > content.start => range.end += c.len_utf8(),
                    _ => ranges.push(at..at + c.len_utf8()),
                }
            }
        }
    }
    text.wrap(doc, &ranges, "small-capitals");
    !ranges.is_empty()
}

pub fn restore_small_capitals(doc: &mut BaseDocument) -> bool {
    let mut wrong = all(doc, "small-capitals");
    wrong.retain(|id| {
        let parent = doc.get_node(*id).and_then(|node| node.parent);
        parent
            .and_then(|parent| styled(doc, parent))
            .is_some_and(|styles| styles.get_font().font_variant_caps == font_variant_caps::T::Normal)
    });
    for id in &wrong {
        doc.mutate().set_attribute(*id, name("data-off"), "");
    }
    !wrong.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_letter() {
        for (text, expected) in [
            ("Word", "W"),
            ("  “Word”", "“W"),
            ("« Élan", ""),
            ("«\u{a0}Élan", "«\u{a0}É"),
            ("E\u{301}lan", "E\u{301}"),
            ("I. Part", "I."),
            ("– dash", ""),
            ("\u{fffc}Word", ""),
            ("...", ""),
        ] {
            let found = first_letter(text).map_or("", |range| &text[range]);
            assert_eq!(found, expected, "{text}");
        }
    }
}
