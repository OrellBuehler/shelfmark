use std::collections::HashMap;
use std::ops::Range;

use blitz_dom::{BaseDocument, NodeId};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

const SOFT_HYPHEN: &str = "\u{ad}";
const OBJECT: char = '\u{fffc}';

#[derive(Debug)]
pub struct Segment {
    pub node: NodeId,
    pub start: usize,
    pub len: usize,
    hyphens: Vec<usize>,
}

impl Segment {
    pub fn to_layout(&self, offset: usize) -> usize {
        let local = offset.saturating_sub(self.start).min(self.len);
        local + SOFT_HYPHEN.len() * self.hyphens.partition_point(|at| *at < local)
    }

    fn source_of(&self, source: usize) -> usize {
        let mut offset = source;
        for (index, at) in self.hyphens.iter().enumerate() {
            let position = at + index * SOFT_HYPHEN.len();
            if position >= source {
                break;
            }
            offset = (source - index * SOFT_HYPHEN.len())
                .saturating_sub(SOFT_HYPHEN.len())
                .max(*at);
        }
        self.start + offset.min(self.len)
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
    elements: HashMap<NodeId, Range<usize>>,
    tree: HashMap<NodeId, TreeNode>,
    breaks: Vec<usize>,
    pub objects: Vec<(usize, NodeId)>,
}

enum Step {
    Enter(NodeId),
    Leave(NodeId),
}

fn is_object(name: &str) -> bool {
    matches!(name, "img" | "svg" | "image" | "canvas" | "iframe" | "embed")
}

fn is_inline(name: &str) -> bool {
    matches!(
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
    )
}

impl ChapterText {
    pub fn read(doc: &BaseDocument) -> Self {
        let mut text = Self::default();
        let Some(root) = doc.try_root_element() else {
            return text;
        };
        text.root = Some(root.id);
        let mut steps = vec![Step::Enter(root.id)];
        while let Some(step) = steps.pop() {
            let id = match step {
                Step::Enter(id) => id,
                Step::Leave(id) => {
                    let end = text.raw.len();
                    if let Some(range) = text.elements.get_mut(&id) {
                        range.end = end;
                    }
                    if let Some(element) = doc.get_node(id).and_then(|n| n.element_data())
                        && !is_inline(&element.name.local)
                    {
                        text.breaks.push(end);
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
                if !data.content.is_empty() {
                    text.raw.push_str(&data.content);
                    text.by_node.insert(id, text.segments.len());
                    text.segments.push(Segment {
                        node: id,
                        start,
                        len: data.content.len(),
                        hyphens: Vec::new(),
                    });
                }
                continue;
            }
            let Some(element) = node.element_data() else {
                continue;
            };
            let name: &str = &element.name.local;
            text.elements.insert(id, start..start);
            if matches!(name, "head" | "script" | "style" | "template") {
                continue;
            }
            text.body = text.body.or((name == "body").then_some(id));
            if !is_inline(name) {
                text.breaks.push(start);
            }
            steps.push(Step::Leave(id));
            if is_object(name) {
                text.raw.push(OBJECT);
                text.objects.push((start, id));
                continue;
            }
            steps.extend(node.children.iter().rev().map(|id| Step::Enter(*id)));
        }
        text.breaks.dedup();
        text
    }

    pub fn at_progress(&self, progress: f64) -> usize {
        let at = (progress.clamp(0.0, 1.0) * self.raw.len() as f64) as usize;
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
        let segment = &self.segments[*self.by_node.get(&node)?];
        Some(segment.start..segment.start + segment.len)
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
            if word.len() < 7 || word.contains(SOFT_HYPHEN) || (!capitals && word.starts_with(char::is_uppercase)) {
                continue;
            }
            let mut position = start;
            for syllable in hypher::hyphenate(word, lang) {
                position += syllable.len();
                if position >= start + 3 && position + 3 <= at {
                    hyphens.push(position);
                }
            }
        }
        if hyphens.is_empty() {
            return None;
        }
        let mut out = String::with_capacity(text.len() + hyphens.len() * SOFT_HYPHEN.len());
        let mut copied = 0;
        for at in &hyphens {
            out.push_str(&text[copied..*at]);
            out.push_str(SOFT_HYPHEN);
            copied = *at;
        }
        out.push_str(&text[copied..]);
        segment.hyphens = hyphens;
        Some(out)
    }

    pub fn plain(&self, range: Range<usize>) -> String {
        let range = self.clamp(range);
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
        let part = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '\u{ad}');
        let segment = self.segment_at(offset)?;
        let limit = segment.start..segment.start + segment.len;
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
        (start < end).then_some(start..end)
    }

    pub fn find(&self, query: &str) -> Vec<Range<usize>> {
        let needle = fold(query);
        if needle.is_empty() {
            return Vec::new();
        }
        let (haystack, offsets) = self.folded();
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(at) = haystack[from..].find(&needle).map(|n| from + n) {
            let end = at + needle.len();
            let last = offsets[end - 1];
            let last_len = self.raw[last..].chars().next().map_or(0, char::len_utf8);
            found.push(offsets[at]..last + last_len);
            from = end;
        }
        found
    }

    fn folded(&self) -> (String, Vec<usize>) {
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
    }
}
