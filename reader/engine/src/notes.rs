use std::ops::Range;

use blitz_dom::{BaseDocument, CopyStyleGetters, Node, NodeId, local_name};
use style::values::generics::box_::{BaselineShift, BaselineShiftKeyword};

use crate::chapter;
use crate::fixes::{all, name, tag};
use crate::speech::{NOTE_LINKS, attributes};
use crate::text::{ChapterText, is_inline};

const NOTES: &[&str] = &["footnote", "endnote", "rearnote", "note", "doc-footnote", "doc-endnote"];
const NEAR: usize = 40;
const LABEL: usize = 8;
const LONGEST: usize = 20_000;
const LONGEST_UNMARKED: usize = 8_000;
const MARKS: &str = "*†‡§¶‖#※⁂";
const OPENING: &[char] = &['[', '(', '{', '⁽', '〔', '【', '（', '［'];
const CLOSING: &[char] = &[']', ')', '}', '⁾', '〕', '】', '）', '］', '.', ':', ','];
const ENDS: &str = ".,;!?…\"'”’»›)]—";
const ARROWS: &str = "↩↑^←⏎⤴\u{fe0e}\u{fe0f}";

#[derive(Debug, Clone, PartialEq)]
pub struct Sign {
    label: String,
    look: String,
    marked: bool,
    certain: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub range: Range<usize>,
    pub certain: bool,
    pub links: Vec<String>,
}

fn is_mark(c: char) -> bool {
    MARKS.contains(c)
}

fn digit(c: char) -> Option<char> {
    let raised = "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|digit| digit == c);
    raised.and_then(|digit| char::from_digit(digit as u32, 10))
}

fn label(text: &str) -> Option<String> {
    let text: String = text.chars().map(|c| digit(c).unwrap_or(c)).collect();
    let text = text.trim().trim_matches(|c: char| {
        c.is_whitespace() || OPENING.contains(&c) || CLOSING.contains(&c) || ARROWS.contains(c)
    });
    let lower = text.to_lowercase();
    let words = [
        "footnote",
        "endnote",
        "note",
        "fn",
        "fußnote",
        "anm.",
        "anmerkung",
        "nota",
    ];
    let text = words.iter().find_map(|word| lower.strip_prefix(word)).unwrap_or(&lower);
    let text = text.trim();
    let count = text.chars().count();
    let digits = text.trim_end_matches(char::is_alphabetic);
    let is_number = !digits.is_empty()
        && digits.chars().all(char::is_numeric)
        && digits.chars().count() <= 4
        && count - digits.chars().count() <= 1;
    let is_letter = count == 1 && text.chars().all(char::is_alphabetic);
    let is_roman = count <= 6 && !text.is_empty() && text.chars().all(|c| "ivxlc".contains(c));
    let is_symbol = (1..=4).contains(&count) && text.chars().all(is_mark);
    (is_number || is_letter || is_roman || is_symbol).then(|| text.to_string())
}

fn is_label(text: &str) -> bool {
    label(text).is_some() || text.chars().all(|c| c.is_whitespace() || ARROWS.contains(c))
}

fn first_label(text: &str) -> Option<String> {
    let text = text.trim_start();
    let inner = text.trim_start_matches(OPENING);
    let end = inner.find(|c: char| c.is_whitespace() || CLOSING.contains(&c));
    let word = &inner[..end.unwrap_or(inner.len())];
    let symbols = word.len() - word.trim_start_matches(is_mark).len();
    let word = if symbols > 0 { &word[..symbols] } else { word };
    let is_word = word.chars().all(char::is_alphabetic);
    let closed = inner.len() < text.len() || inner[word.len()..].starts_with(CLOSING);
    label(word).filter(|_| closed || !is_word)
}

fn is_marked(doc: &BaseDocument, node: NodeId, names: &[&str]) -> bool {
    let kinds = attributes(doc, node, &["type", "role"]);
    kinds
        .iter()
        .flat_map(|kinds| kinds.split_ascii_whitespace())
        .any(|kind| names.contains(&kind))
}

fn is_raised(node: &Node) -> bool {
    tag(node) == "sup"
        || node
            .primary_styles()
            .is_some_and(|styles| match styles.get_box().get_baseline_shift() {
                BaselineShift::Keyword(keyword) => {
                    matches!(keyword, BaselineShiftKeyword::Super | BaselineShiftKeyword::Top)
                }
                BaselineShift::Length(shift) => shift.to_length().is_some_and(|shift| shift.px() > 0.0),
            })
}

fn block(doc: &BaseDocument, mut node: NodeId) -> Option<&Node> {
    loop {
        let current = doc.get_node(node)?;
        if !is_inline(tag(current)) {
            return Some(current);
        }
        node = current.parent?;
    }
}

fn look(node: &Node) -> String {
    let class = node.attr(local_name!("class")).unwrap_or_default();
    format!("{} {}", tag(node), class.trim())
}

fn is_heading(node: &Node) -> bool {
    matches!(tag(node), "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr")
}

fn is_page(node: &Node) -> bool {
    matches!(tag(node), "body" | "html")
}

fn links(doc: &BaseDocument, text: &ChapterText, range: &Range<usize>) -> Vec<(NodeId, Range<usize>)> {
    all(doc, "a[href]")
        .into_iter()
        .filter_map(|link| Some((link, text.element(link)?)))
        .filter(|(_, at)| at.start >= range.start && at.end <= range.end)
        .collect()
}

impl Sign {
    pub fn at(doc: &BaseDocument, text: &ChapterText, offset: usize, href: &str) -> Option<Self> {
        let is_link = |node: &Node| node.element_data().and_then(|link| link.svg_href()) == Some(href);
        let link = all(doc, "a[href]")
            .into_iter()
            .filter(|link| text.element(*link).is_some_and(|range| range.start == offset))
            .find(|link| doc.get_node(*link).is_some_and(is_link))?;
        let marked = is_marked(doc, link, NOTE_LINKS);
        let around = block(doc, link)?;
        let sign = |label| Self {
            label,
            look: look(around),
            marked,
            certain: marked,
        };
        if marked {
            return Some(sign(String::new()));
        }
        let node = doc.get_node(link)?;
        let range = text.element(link)?;
        let start = text.element(around.id)?.start;
        let before = text.raw.get(start..range.start)?;
        if before
            .trim_matches(|c: char| c.is_whitespace() || OPENING.contains(&c))
            .is_empty()
        {
            return None;
        }
        let written = text.plain(range.clone());
        if written.is_empty() {
            let has_picture = text.objects.iter().any(|(at, _)| range.contains(at));
            return has_picture.then(|| sign(String::new()));
        }
        let label = label(&written)?;
        let around = std::iter::successors(Some(node), |node| node.parent_node());
        let around = around.take_while(|node| is_inline(tag(node)));
        let inside = node.children.iter().filter_map(|id| doc.get_node(*id));
        let raised = around.chain(inside).any(is_raised) || written.chars().any(|c| digit(c).is_some());
        let certain = raised || written.starts_with(OPENING) || before.ends_with(OPENING) || label.chars().all(is_mark);
        let follows = before
            .trim_end()
            .ends_with(|c: char| c.is_alphabetic() || ENDS.contains(c));
        (certain || follows).then(|| Self { certain, ..sign(label) })
    }
}

pub fn is_near(doc: &BaseDocument, text: &ChapterText, id: &str, offset: usize) -> bool {
    let range = chapter::target(doc, id).and_then(|node| text.element(node));
    range.is_some_and(|range| range.start.abs_diff(offset) <= NEAR || range.contains(&offset))
}

struct Finder<'a> {
    doc: &'a BaseDocument,
    text: &'a ChapterText,
    links: Vec<Range<usize>>,
    targets: Vec<usize>,
    look: &'a str,
    elsewhere: bool,
}

impl<'a> Finder<'a> {
    fn range(&self, node: &Node) -> Range<usize> {
        self.text.element(node.id).unwrap_or_default()
    }

    fn plain(&self, node: &Node) -> String {
        self.text.plain(self.range(node))
    }

    fn has_words(&self, node: &Node) -> bool {
        !is_label(&self.plain(node))
    }

    fn blocks(&self, node: &'a Node) -> impl Iterator<Item = &'a Node> + use<'a> {
        let doc = self.doc;
        let children = node.children.iter().filter_map(move |id| doc.get_node(*id));
        children.filter(|child| child.is_element() && !is_inline(tag(child)))
    }

    fn after(&self, node: &Node) -> Vec<&'a Node> {
        let parent = node.parent.and_then(|id| self.doc.get_node(id));
        let siblings = parent.into_iter().flat_map(|parent| self.blocks(parent));
        siblings.skip_while(|other| other.id != node.id).skip(1).collect()
    }

    fn links_in(&self, range: &Range<usize>) -> impl Iterator<Item = &Range<usize>> {
        let inside = |link: &&Range<usize>| link.start >= range.start && link.end <= range.end;
        self.links.iter().filter(inside)
    }

    fn starts(&self, node: &Node) -> bool {
        if is_marked(self.doc, node.id, NOTES) {
            return true;
        }
        let range = self.range(node);
        let is_target = self
            .targets
            .iter()
            .any(|target| (range.start..=range.start + LABEL).contains(target));
        let link = self.links_in(&range).next();
        let link = link.filter(|link| link.start <= range.start + LABEL);
        match link {
            Some(link) if label(&self.text.plain(link.clone())).is_some() => true,
            Some(_) => first_label(&self.plain(node)).is_some(),
            None => is_target && first_label(&self.plain(node)).is_some(),
        }
    }

    fn refers(&self, node: &Node) -> bool {
        let range = self.range(node);
        self.links_in(&range)
            .any(|link| link.start > range.start + LABEL && label(&self.text.plain(link.clone())).is_some())
    }

    fn whole(&self, target: NodeId) -> Option<&'a Node> {
        let above = std::iter::successors(self.doc.get_node(target), |node| node.parent_node());
        above
            .take_while(|node| !is_page(node))
            .find(|node| is_marked(self.doc, node.id, NOTES) || tag(node) == "note")
    }

    fn start(&self, target: NodeId) -> Option<&'a Node> {
        let mut node = block(self.doc, target)?;
        let at = self.text.element(target)?.start;
        let next = self.blocks(node).find(|child| self.range(child).end > at);
        if node.id != target
            && let Some(next) = next
            && self.text.plain(at..self.range(next).start.max(at)).is_empty()
        {
            node = next;
        }
        while !self.has_words(node) {
            if is_page(node) {
                return None;
            }
            if !matches!(tag(node), "td" | "th") && self.after(node).iter().any(|next| self.has_words(next)) {
                break;
            }
            node = node.parent_node()?;
        }
        (!is_page(node)).then_some(node)
    }

    fn end(&self, start: &'a Node) -> &'a Node {
        let after = self.after(start);
        let mut last = start;
        let mut rest = after.as_slice();
        if !self.has_words(start) {
            let words = rest.iter().position(|next| self.has_words(next)).unwrap_or(0);
            last = rest[words];
            rest = &rest[words + 1..];
        }
        if !matches!(tag(start), "p" | "div" | "dt") || !self.starts(start) {
            return last;
        }
        let is_text = |node: &Node| look(node) == self.look && look(start) != self.look;
        let count = rest
            .iter()
            .take_while(|next| !is_heading(next) && !self.starts(next) && !is_text(next));
        let (more, rest) = rest.split_at(count.count());
        let ends = self.elsewhere || rest.first().is_some_and(|next| self.starts(next));
        match more.last() {
            Some(end) if ends && !more.iter().any(|next| self.refers(next)) => end,
            _ => last,
        }
    }

    fn note(&self, target: NodeId) -> Option<Range<usize>> {
        if let Some(whole) = self.whole(target) {
            return Some(self.range(whole));
        }
        let mut start = self.start(target)?;
        let mut range = self.range(start).start..self.range(self.end(start)).end;
        while let Some(parent) = start.parent_node().filter(|parent| !is_page(parent)) {
            let inside: Vec<_> = self.blocks(parent).filter(|child| self.has_words(child)).collect();
            let is_first = inside.first().is_some_and(|first| self.range(first).end > range.start);
            let others = inside.iter().any(|child| {
                self.range(child).start >= range.end && (self.starts(child) || is_heading(child) || self.refers(child))
            });
            let is_box = matches!(tag(parent), "div" | "li" | "aside" | "blockquote" | "dd");
            if !is_first || others || !is_box || inside.len() > 1 && !self.starts(start) {
                break;
            }
            range = self.range(parent);
            start = parent;
        }
        Some(range)
    }
}

pub fn find(doc: &BaseDocument, text: &ChapterText, id: &str, sign: &Sign, elsewhere: bool) -> Option<Found> {
    let target = chapter::target(doc, id)?;
    let finder = Finder {
        doc,
        text,
        links: links(doc, text, &(0..text.len()))
            .into_iter()
            .map(|(_, range)| range)
            .collect(),
        targets: all(doc, "body [id],a[name]")
            .into_iter()
            .filter_map(|target| text.element(target))
            .map(|range| range.start)
            .collect(),
        look: &sign.look,
        elsewhere,
    };
    let range = finder.note(target)?;
    let written = text.plain(range.clone());
    let longest = if sign.marked { LONGEST } else { LONGEST_UNMARKED };
    if written.is_empty() || range.len() > longest {
        return None;
    }
    if !sign.marked {
        let at = text.element(target)?.start;
        let first = block(doc, target)?;
        if at > range.start + LABEL || is_heading(first) {
            return None;
        }
    }
    let same = !sign.label.is_empty() && first_label(&written).as_ref() == Some(&sign.label);
    let links = links(doc, text, &range).into_iter();
    let links = links.filter_map(|(link, _)| doc.get_node(link)?.element_data()?.svg_href().map(str::to_string));
    Some(Found {
        certain: sign.marked || sign.certain && same || finder.whole(target).is_some(),
        links: links.collect(),
        range,
    })
}

pub fn isolate(doc: &mut BaseDocument, text: &ChapterText, range: &Range<usize>) {
    let mut marks: Vec<(NodeId, &str, String)> = Vec::new();
    let mut nodes: Vec<NodeId> = text.body.or(text.root).into_iter().collect();
    while let Some(node) = nodes.pop().and_then(|id| doc.get_node(id)) {
        let mut items = 0;
        let mut kept = false;
        for child in node.children.iter().filter_map(|id| doc.get_node(*id)) {
            if !child.is_element() {
                continue;
            }
            let part = text.element(child.id).unwrap_or(0..0);
            let is_hidden = child
                .primary_styles()
                .is_some_and(|styles| styles.clone_display().is_none());
            let shown = if is_hidden { "shown" } else { "" };
            if !part.is_empty() && part.start >= range.start && part.end <= range.end {
                marks.push((child.id, "data-note", shown.into()));
                kept = true;
            } else if part.start < range.end && part.end > range.start {
                marks.push((child.id, "data-around", shown.into()));
                nodes.push(child.id);
                kept = true;
            } else {
                marks.push((child.id, "data-outside", String::new()));
                items += usize::from(!kept && tag(child) == "li" && !is_hidden);
            }
        }
        if tag(node) == "ol" && items > 0 {
            let start = node
                .attr(local_name!("start"))
                .and_then(|start| start.trim().parse().ok());
            marks.push((node.id, "start", (start.unwrap_or(1) + items).to_string()));
        }
    }
    let mut mutator = doc.mutate();
    for (node, mark, value) in marks {
        mutator.set_attribute(node, name(mark), &value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        for (text, expected) in [
            ("1", "1"),
            ("[12]", "12"),
            ("(3a)", "3a"),
            ("*", "*"),
            ("††", "††"),
            ("¹²", "12"),
            ("[Note 4]", "4"),
            ("iv.", "iv"),
            ("b", "b"),
        ] {
            assert_eq!(label(text).as_deref(), Some(expected), "{text}");
        }
        for text in ["", "here", "Chapter 1", "12345", "1.2.3", "see 4"] {
            assert_eq!(label(text), None, "{text}");
        }
    }

    #[test]
    fn first_labels() {
        for (text, expected) in [
            ("1. A note", Some("1")),
            ("[2] A note", Some("2")),
            ("*A note", Some("*")),
            ("[A] A note", Some("a")),
            ("12 Ibid.", Some("12")),
            ("A man", None),
            ("Text", None),
        ] {
            assert_eq!(first_label(text).as_deref(), expected, "{text}");
        }
    }
}
