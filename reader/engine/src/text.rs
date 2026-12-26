use std::collections::HashMap;
use std::ops::Range;

use blitz_dom::{BaseDocument, ElementData, NodeId, QualName, ns};
use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

const SOFT_HYPHEN: &str = "\u{ad}";
pub const OBJECT: char = '\u{fffc}';

#[derive(Debug)]
pub struct Segment {
    pub node: NodeId,
    pub start: usize,
    pub len: usize,
    pub drawn: bool,
    source: NodeId,
    inserted: Vec<(usize, usize)>,
}

impl Segment {
    pub fn to_layout(&self, offset: usize) -> usize {
        let local = offset.saturating_sub(self.start).min(self.len);
        let before = self.inserted.iter().take_while(|(at, _)| *at < local);
        local + before.map(|(_, length)| length).sum::<usize>()
    }

    fn source_of(&self, source: usize) -> usize {
        let mut offset = source;
        let mut shift = 0;
        for (at, length) in &self.inserted {
            if at + shift >= source {
                break;
            }
            offset = (source - shift).saturating_sub(*length).max(*at);
            shift += length;
        }
        self.start + offset.min(self.len)
    }

    fn insert(&mut self, text: &str, inserted: Vec<(usize, usize)>, filler: &str) -> Option<String> {
        if inserted.is_empty() {
            return None;
        }
        let mut out = String::with_capacity(text.len() + inserted.len() * filler.len());
        let mut copied = 0;
        for (at, length) in &inserted {
            out.push_str(&text[copied..*at]);
            out.push_str(&filler.repeat(length / filler.len()));
            copied = *at;
        }
        out.push_str(&text[copied..]);
        self.inserted = inserted;
        Some(out)
    }

    fn part(&self, from: usize, to: usize, node: NodeId) -> Self {
        let inside = |at: usize| at >= from && (at < to || to == self.len);
        Self {
            node,
            start: self.start + from,
            len: to - from,
            drawn: self.drawn,
            source: self.source,
            inserted: self
                .inserted
                .iter()
                .filter(|(at, _)| inside(*at))
                .map(|(at, length)| (at - from, *length))
                .collect(),
        }
    }
}

#[derive(Debug, Default)]
pub struct TreeNode {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub is_element: bool,
    pub id: Option<String>,
}

#[derive(Debug, Default)]
pub struct ChapterText {
    pub raw: String,
    pub root: Option<NodeId>,
    pub body: Option<NodeId>,
    pub segments: Vec<Segment>,
    by_node: HashMap<NodeId, usize>,
    sources: HashMap<NodeId, Range<usize>>,
    elements: HashMap<NodeId, Range<usize>>,
    tree: HashMap<NodeId, TreeNode>,
    breaks: Vec<usize>,
    readings: Vec<Range<usize>>,
    pub objects: Vec<(usize, NodeId)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Page,
    Drawing,
    DrawnText,
}

enum Step {
    Enter(NodeId, Place),
    Leave(NodeId),
}

fn is_object(name: &str) -> bool {
    matches!(name, "img" | "iframe" | "embed")
}

fn is_reading(name: &str) -> bool {
    matches!(name, "rt" | "rp" | "rtc")
}

pub fn is_inline(name: &str) -> bool {
    is_reading(name)
        || matches!(
            name,
            "a" | "abbr"
                | "b"
                | "bdi"
                | "bdo"
                | "big"
                | "cite"
                | "code"
                | "data"
                | "del"
                | "dfn"
                | "em"
                | "font"
                | "i"
                | "img"
                | "ins"
                | "kbd"
                | "mark"
                | "q"
                | "ruby"
                | "s"
                | "samp"
                | "small"
                | "span"
                | "strike"
                | "strong"
                | "sub"
                | "sup"
                | "time"
                | "tt"
                | "u"
                | "var"
                | "wbr"
                | "svg"
                | "rb"
                | "math"
                | "mi"
                | "mn"
                | "mo"
                | "mrow"
                | "msup"
                | "msub"
                | "tspan"
                | "textPath"
        )
}

fn is_block(element: &ElementData) -> bool {
    let name: &str = &element.name.local;
    match element.name.ns == ns!(svg) {
        true => matches!(name, "text" | "foreignObject"),
        false => !is_inline(name),
    }
}

impl ChapterText {
    pub fn read(doc: &BaseDocument) -> Self {
        let mut text = Self::default();
        let Some(root) = doc.try_root_element() else {
            return text;
        };
        text.root = Some(root.id);
        let mut steps = vec![Step::Enter(root.id, Place::Page)];
        while let Some(step) = steps.pop() {
            let (id, place) = match step {
                Step::Enter(id, place) => (id, place),
                Step::Leave(id) => {
                    let end = text.raw.len();
                    if let Some(range) = text.elements.get_mut(&id) {
                        range.end = end;
                    }
                    let Some(element) = doc.get_node(id).and_then(|n| n.element_data()) else {
                        continue;
                    };
                    if is_block(element) {
                        text.breaks.push(end);
                    }
                    if is_reading(&element.name.local) {
                        text.add_reading(id);
                    }
                    continue;
                }
            };
            let Some(node) = doc.get_node(id) else {
                continue;
            };
            text.tree.insert(
                id,
                TreeNode {
                    parent: node.parent.filter(|_| id != root.id),
                    children: node.children.to_vec(),
                    is_element: node.is_element(),
                    id: node
                        .attr(blitz_dom::local_name!("id"))
                        .filter(|id| !id.is_empty())
                        .map(str::to_string),
                },
            );
            let start = text.raw.len();
            if let Some(data) = node.text_data() {
                if !data.content.is_empty() && place != Place::Drawing {
                    text.raw.push_str(&data.content);
                    text.by_node.insert(id, text.segments.len());
                    text.sources.insert(id, start..text.raw.len());
                    text.segments.push(Segment {
                        node: id,
                        start,
                        len: data.content.len(),
                        drawn: place == Place::DrawnText,
                        source: id,
                        inserted: Vec::new(),
                    });
                }
                continue;
            }
            let Some(element) = node.element_data() else {
                continue;
            };
            let name: &str = &element.name.local;
            text.elements.insert(id, start..start);
            let drawn = element.name.ns == ns!(svg);
            if matches!(name, "head" | "script" | "style" | "template")
                || drawn
                    && matches!(
                        name,
                        "title" | "desc" | "metadata" | "defs" | "symbol" | "pattern" | "mask"
                    )
            {
                continue;
            }
            text.body = text.body.or((name == "body").then_some(id));
            if is_block(element) {
                text.breaks.push(start);
            }
            steps.push(Step::Leave(id));
            let is_outer = drawn && name == "svg" && place == Place::Page;
            if is_object(name) || is_outer {
                text.raw.push(OBJECT);
                text.objects.push((start, id));
            }
            if is_object(name) {
                continue;
            }
            let inside = match name {
                "text" if drawn => Place::DrawnText,
                "foreignObject" => Place::Page,
                _ if drawn && place == Place::Page => Place::Drawing,
                _ => place,
            };
            steps.extend(node.children.iter().rev().map(|id| Step::Enter(*id, inside)));
        }
        text.breaks.dedup();
        text
    }

    fn add_reading(&mut self, node: NodeId) {
        let mut range = self.elements[&node].clone();
        while let Some(last) = self.readings.pop_if(|last| last.end >= range.start) {
            range.start = range.start.min(last.start);
        }
        self.readings.push(range);
    }

    pub fn reading_at(&self, offset: usize) -> Option<&Range<usize>> {
        let after = self.readings.partition_point(|range| range.end <= offset);
        self.readings.get(after).filter(|range| range.contains(&offset))
    }

    pub fn blocks(&self) -> Vec<Range<usize>> {
        let mut edges = self.breaks.clone();
        edges.push(0);
        edges.push(self.raw.len());
        edges.sort_unstable();
        edges.dedup();
        edges.windows(2).map(|edge| edge[0]..edge[1]).collect()
    }

    pub fn breaks_in(&self, range: &Range<usize>) -> &[usize] {
        let start = self.breaks.partition_point(|b| *b <= range.start);
        let end = self.breaks.partition_point(|b| *b < range.end);
        &self.breaks[start.min(end)..end]
    }

    pub fn at_progress(&self, progress: f64) -> usize {
        let at = (progress.clamp(0.0, 1.0) * self.raw.len() as f64).round() as usize;
        self.clamp(at..at).start
    }

    pub fn len(&self) -> usize {
        self.raw.len()
    }

    pub fn segments_in(&self, range: &Range<usize>) -> &[Segment] {
        let start = self.segments.partition_point(|s| s.start + s.len <= range.start);
        let end = self.segments.partition_point(|s| s.start < range.end);
        &self.segments[start.min(end)..end]
    }

    pub fn segment_at(&self, offset: usize) -> Option<&Segment> {
        let index = self.segments.partition_point(|s| s.start <= offset);
        self.segments.get(index.checked_sub(1)?)
    }

    pub fn element(&self, node: NodeId) -> Option<Range<usize>> {
        self.elements.get(&node).cloned()
    }

    pub fn tree(&self, node: NodeId) -> Option<&TreeNode> {
        self.tree.get(&node)
    }

    pub fn node_range(&self, node: NodeId) -> Option<Range<usize>> {
        self.sources.get(&node).cloned()
    }

    pub fn source_at(&self, offset: usize) -> Option<(NodeId, Range<usize>)> {
        let source = self.segment_at(offset)?.source;
        Some((source, self.node_range(source)?))
    }

    pub fn wrap(&mut self, doc: &mut BaseDocument, ranges: &[Range<usize>], name: &str) -> Vec<(NodeId, usize)> {
        let name = QualName::new(None, ns!(html), name.into());
        let mut wrappers = Vec::new();
        let mut segments = Vec::with_capacity(self.segments.len() + 2 * ranges.len());
        for segment in std::mem::take(&mut self.segments) {
            let first = ranges.partition_point(|range| range.end <= segment.start);
            let end = segment.start + segment.len;
            let mut parts: Vec<(usize, usize, Option<usize>)> = Vec::new();
            let mut at = segment.start;
            for (index, range) in ranges
                .iter()
                .enumerate()
                .skip(first)
                .take_while(|(_, range)| range.start < end)
            {
                let (from, to) = (range.start.max(segment.start), range.end.min(end));
                if from > at {
                    parts.push((at - segment.start, from - segment.start, None));
                }
                parts.push((from - segment.start, to - segment.start, Some(index)));
                at = to;
            }
            let content = doc
                .get_node(segment.node)
                .and_then(|node| node.text_data())
                .map(|text| text.content.clone());
            let (false, Some(content)) = (parts.is_empty() || segment.drawn, content) else {
                segments.push(segment);
                continue;
            };
            if at < end {
                parts.push((at - segment.start, segment.len, None));
            }
            let mut mutator = doc.mutate();
            let mut last = segment.node;
            let mut layout_start = 0;
            for (index, (from, to, wrapped)) in parts.into_iter().enumerate() {
                let node = if index == 0 {
                    segment.node
                } else {
                    mutator.create_text_node("")
                };
                let part = segment.part(from, to, node);
                let length = part.len + part.inserted.iter().map(|(_, length)| length).sum::<usize>();
                mutator.set_node_text(node, &content[layout_start..layout_start + length]);
                layout_start += length;
                let outer = if wrapped.is_some() {
                    mutator.create_element(name.clone(), Vec::new())
                } else {
                    node
                };
                if index > 0 {
                    mutator.insert_nodes_after(last, &[outer]);
                } else if wrapped.is_some() {
                    mutator.insert_nodes_before(node, &[outer]);
                }
                if let Some(range) = wrapped {
                    mutator.append_children(outer, &[node]);
                    wrappers.push((outer, range));
                }
                last = outer;
                segments.push(part);
            }
        }
        self.segments = segments;
        self.by_node = self
            .segments
            .iter()
            .enumerate()
            .map(|(index, segment)| (segment.node, index))
            .collect();
        wrappers
    }

    pub fn expand_tabs(&mut self, index: usize, size: usize) -> String {
        let segment = &mut self.segments[index];
        let end = segment.start + segment.len;
        let line = self.raw[..segment.start].rfind('\n').map_or(0, |at| at + 1);
        let mut column = self.raw[line..segment.start].chars().count();
        let text = &self.raw[segment.start..end];
        let mut inserted = Vec::new();
        for (at, c) in text.char_indices() {
            match c {
                '\n' => column = 0,
                '\t' => {
                    let width = size - column % size;
                    if width > 1 {
                        inserted.push((at, width - 1));
                    }
                    column += width;
                }
                _ => column += 1,
            }
        }
        let content = segment.insert(text, inserted, " ");
        content.unwrap_or_else(|| text.to_string()).replace('\t', " ")
    }

    pub fn offset(&self, node: NodeId, source: usize) -> Option<usize> {
        if let Some(index) = self.by_node.get(&node) {
            return Some(self.segments[*index].source_of(source));
        }
        let range = self.elements.get(&node)?;
        Some(if source == 0 { range.start } else { range.end })
    }

    pub fn hyphenate(&mut self, index: usize, lang: hypher::Lang, capitals: bool) -> Option<String> {
        let segment = &mut self.segments[index];
        let text = &self.raw[segment.start..segment.start + segment.len];
        if segment.drawn || !segment.inserted.is_empty() {
            return None;
        }
        let mut hyphens = Vec::new();
        let mut word_start = None;
        for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
            if c.is_alphabetic() || c == '\u{ad}' {
                word_start.get_or_insert(at);
                continue;
            }
            let Some(start) = word_start.take() else {
                continue;
            };
            let word = &text[start..at];
            if word.len() < 6 || word.contains(SOFT_HYPHEN) || (!capitals && word.starts_with(char::is_uppercase)) {
                continue;
            }
            let mut position = start;
            for syllable in hypher::hyphenate(word, lang) {
                position += syllable.len();
                if position >= start + 2 && position + 3 <= at {
                    hyphens.push((position, SOFT_HYPHEN.len()));
                }
            }
        }
        segment.insert(text, hyphens, SOFT_HYPHEN)
    }

    pub fn plain(&self, range: Range<usize>) -> String {
        let range = self.clamp(range);
        let whole = self
            .reading_at(range.start)
            .is_some_and(|reading| range.end <= reading.end);
        let mut out = String::new();
        let mut breaks = self.breaks[self.breaks.partition_point(|b| *b <= range.start)..]
            .iter()
            .peekable();
        let mut space = false;
        let mut paragraph = false;
        for (at, c) in self.raw[range.clone()].char_indices() {
            while breaks.next_if(|b| **b <= range.start + at).is_some() {
                paragraph = true;
            }
            if !whole && self.reading_at(range.start + at).is_some() {
                continue;
            }
            match c {
                ' ' | '\t' | '\n' | '\r' | '\u{c}' => space = true,
                '\u{ad}' | OBJECT => {}
                _ => {
                    if !out.is_empty() {
                        if paragraph {
                            out.push('\n');
                        } else if space {
                            out.push(' ');
                        }
                    }
                    space = false;
                    paragraph = false;
                    out.push(c);
                }
            }
        }
        out
    }

    fn clamp(&self, range: Range<usize>) -> Range<usize> {
        let boundary = |mut at: usize| {
            at = at.min(self.raw.len());
            while !self.raw.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let start = boundary(range.start);
        start..boundary(range.end).max(start)
    }

    pub fn around(&self, range: &Range<usize>, before: usize, after: usize) -> (String, String) {
        let seam = |at: usize| {
            let at = self.clamp(at..at).start;
            let (head, tail) = self.raw.split_at(at);
            let space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}');
            if self.breaks.binary_search(&at).is_ok() {
                "\n"
            } else if head.ends_with(space) || tail.starts_with(space) {
                " "
            } else {
                ""
            }
        };
        let mut head = self.quote(range.start, before, 0).0;
        if !head.is_empty() {
            head.push_str(seam(range.start));
        }
        let mut tail = self.quote(range.end, 0, after).1;
        if !tail.is_empty() {
            tail.insert_str(0, seam(range.end));
        }
        (head, tail)
    }

    pub fn quote(&self, offset: usize, before: usize, after: usize) -> (String, String) {
        let raw = &self.raw;
        let offset = self.clamp(offset..offset).start;
        let start = raw[..offset]
            .char_indices()
            .rev()
            .take(before * 2)
            .last()
            .map_or(offset, |(at, _)| at);
        let end = raw[offset..]
            .char_indices()
            .take(after * 2)
            .last()
            .map_or(offset, |(at, c)| offset + at + c.len_utf8());
        let head: String = self.plain(start..offset);
        let head_length = head.chars().count();
        (
            head.chars().skip(head_length.saturating_sub(before)).collect(),
            self.plain(offset..end).chars().take(after).collect(),
        )
    }

    pub fn word(&self, offset: usize) -> Option<Range<usize>> {
        let offset = self.clamp(offset..offset).start;
        let part = |c: char| c.is_alphanumeric() || is_combining_mark(c) || matches!(c, '\'' | '’' | '\u{ad}');
        let (_, limit) = self.source_at(offset)?;
        let start = self.raw[limit.start..offset]
            .char_indices()
            .rev()
            .take_while(|(_, c)| part(*c))
            .last()
            .map_or(offset, |(at, _)| limit.start + at);
        let end = self.raw[offset..limit.end]
            .char_indices()
            .take_while(|(_, c)| part(*c))
            .last()
            .map_or(offset, |(at, c)| offset + at + c.len_utf8());
        let trimmed = |c: char| matches!(c, '\'' | '’');
        let word = &self.raw[start..end];
        let start = start + word.len() - word.trim_start_matches(trimmed).len();
        let end = end - (word.len() - word.trim_end_matches(trimmed).len());
        if start >= end {
            return None;
        }
        let segmenter = WordSegmenter::new_dictionary(WordBreakInvariantOptions::default());
        let breaks: Vec<usize> = segmenter
            .segment_str(&self.raw[start..end])
            .map(|at| start + at)
            .collect();
        let after = breaks.partition_point(|at| *at <= offset).clamp(1, breaks.len() - 1);
        Some(breaks[after - 1]..breaks[after])
    }

    pub fn find(&self, query: &str) -> Vec<Range<usize>> {
        let needle = fold(query);
        if needle.is_empty() {
            return Vec::new();
        }
        let found = self.find_folded(&needle, false);
        match found.is_empty() && !self.readings.is_empty() {
            true => self.find_folded(&needle, true),
            false => found,
        }
    }

    fn find_folded(&self, needle: &str, with_readings: bool) -> Vec<Range<usize>> {
        let (haystack, offsets) = self.folded(with_readings);
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(at) = haystack[from..].find(needle).map(|n| from + n) {
            let end = at + needle.len();
            let last = offsets[end - 1];
            let last_len = self.raw[last..].chars().next().map_or(0, char::len_utf8);
            found.push(offsets[at]..last + last_len);
            from = end;
        }
        found
    }

    fn folded(&self, with_readings: bool) -> (String, Vec<usize>) {
        let mut out = String::with_capacity(self.raw.len());
        let mut offsets = Vec::with_capacity(self.raw.len());
        let mut breaks = self.breaks.iter().peekable();
        let mut space = true;
        for (at, c) in self.raw.char_indices() {
            while breaks.next_if(|b| **b <= at).is_some() {
                if !space {
                    out.push(' ');
                    offsets.push(at);
                    space = true;
                }
            }
            if !with_readings && self.reading_at(at).is_some() {
                continue;
            }
            if c.is_whitespace() {
                if !space {
                    out.push(' ');
                    offsets.push(at);
                    space = true;
                }
                continue;
            }
            let before = out.len();
            fold_char(c, &mut out);
            offsets.resize(offsets.len() + out.len() - before, at);
            space = space && out.len() == before;
        }
        (out, offsets)
    }
}

pub fn fold(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        word.chars().for_each(|c| fold_char(c, &mut out));
    }
    out
}

fn fold_char(c: char, out: &mut String) {
    match c {
        '\u{ad}' | '\u{200b}' | '\u{2060}' | OBJECT => {}
        '‘' | '’' | '‚' | '‹' | '›' | '`' => out.push('\''),
        '“' | '”' | '„' | '«' | '»' => out.push('"'),
        '‐' | '‑' | '–' | '—' | '−' => out.push('-'),
        c if c.is_ascii() => out.push(c.to_ascii_lowercase()),
        c => out.extend(
            c.to_lowercase()
                .flat_map(|c| std::iter::once(c).nfkd().collect::<Vec<_>>())
                .filter(|c| !is_combining_mark(*c)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(body: &str) -> ChapterText {
        let html = blitz_html::HtmlDocument::from_xml(
            &format!(
                "<html xmlns='http://www.w3.org/1999/xhtml'><head><title>t</title></head><body>{body}</body></html>"
            ),
            Default::default(),
        );
        ChapterText::read(&html)
    }

    #[test]
    fn searches_across_elements_and_forms() {
        let text = chapter("<p>The “C<i>af</i>é”\n  on the\u{ad}re<img src='x'/></p><p>corner—now</p>");
        let hit = |query: &str| {
            text.find(query)
                .iter()
                .map(|r| text.raw[r.clone()].to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(hit("CAFE"), ["Café"]);
        assert_eq!(hit("\"cafe\" on"), ["“Café”\n  on"]);
        assert_eq!(hit("there corner-now").len(), 1);
        assert!(hit("therecorner").is_empty());
        assert!(hit("").is_empty());
        assert_eq!(text.plain(0..text.len()), "The “Café” on there\ncorner—now");
    }

    #[test]
    fn leaves_out_readings_of_ruby() {
        let text = chapter(
            "<p>この<ruby>灯<rp>(</rp><rt>とう</rt><rp>)</rp>台<rtc><rt>だい</rt></rtc></ruby>の明かり</p><p>次</p>",
        );
        let hit = |query: &str| text.find(query).pop().map(|r| text.plain(r));
        assert_eq!(text.plain(0..text.len()), "この灯台の明かり\n次");
        assert_eq!(hit("灯台の").as_deref(), Some("灯台の"));
        assert_eq!(hit("だい").as_deref(), Some("だい"));
        assert_eq!(text.blocks().len(), chapter("<p>この</p><p>次</p>").blocks().len());
    }

    #[test]
    fn maps_offsets_around_inserted_hyphens() {
        let mut text = chapter("<p>one extraordinary hyphenation</p>");
        let with = text.hyphenate(0, hypher::Lang::English, false).unwrap();
        assert!(with.contains('\u{ad}'));
        let segment = &text.segments[0];
        for at in 0..=segment.len {
            assert_eq!(segment.source_of(segment.to_layout(at)), at);
        }
        for (at, c) in with.char_indices() {
            let raw = segment.source_of(at);
            if c != '\u{ad}' {
                assert!(text.raw[raw..].starts_with(c), "{at} {c} {raw}");
            }
        }
    }

    #[test]
    fn keeps_the_space_around_a_match() {
        let text = chapter(
            "<p>Off they went.</p><p>They came upon a <i>Gryphon</i>, or\n<b>gryphon</b></p>\n<p>(“gryphon”) again</p>",
        );
        let around: Vec<_> = text.find("gryphon").iter().map(|r| text.around(r, 20, 6)).collect();
        let around: Vec<_> = around.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let expected = [
            ("\nThey came upon a ", ", or g"),
            ("upon a Gryphon, or ", "\n(“gryp"),
            ("n, or gryphon\n(“", "”) aga"),
        ];
        for ((before, after), (head, tail)) in around.iter().zip(expected) {
            assert!(before.ends_with(head), "{before:?} {head:?}");
            assert_eq!(*after, tail);
        }
        assert_eq!(text.around(&(0..3), 20, 5), (String::new(), " they ".into()));
    }

    #[test]
    fn finds_words_and_quotes() {
        let text = chapter("<p>Don’t stop, ‘here’ now</p>");
        let word = |needle: &str| {
            let at = text.raw.find(needle).unwrap();
            text.word(at).map(|r| text.raw[r].to_string())
        };
        assert_eq!(word("n’t").as_deref(), Some("Don’t"));
        assert_eq!(word("ere").as_deref(), Some("here"));
        assert_eq!(word(", "), Some("stop".into()));
        let at = text.raw.find("stop").unwrap();
        assert_eq!(text.quote(at, 4, 7), ("on’t".into(), "stop, ‘".into()));
        let text = chapter("<p>灯台の明かりが静かな海を照らしていた。ผู้หญิงกิน</p>");
        let word = |needle: &str| {
            let at = text.raw.find(needle).unwrap();
            text.word(at).map(|r| text.raw[r].to_string())
        };
        assert_eq!(word("台").as_deref(), Some("灯台"));
        assert_eq!(word("海").as_deref(), Some("海"));
        assert_eq!(word("ญิง").as_deref(), Some("หญิง"));
    }
}
