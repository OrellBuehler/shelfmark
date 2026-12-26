use std::collections::{HashMap, HashSet};

use blitz_dom::node::{TextBrush, TextLayout};
use blitz_dom::{BaseDocument, CopyStyleGetters, Node, NodeId};
use icu_segmenter::options::LineBreakOptions;
use icu_segmenter::{LineSegmenter, LineSegmenterBorrowed};
use parley::layout::YieldData;
use parley::{Alignment, AlignmentOptions, BreakReason, Layout, PositionedLayoutItem};
use style::computed_values::{direction, text_align_last};
use style::values::computed::Margin;
use style::values::specified::box_::DisplayOutside;
use style::values::specified::text::{LineBreak, TextAlignKeyword, WordBreak};

use crate::chapter::InlineBox;
use crate::fixes::{self, name};
use crate::text::ChapterText;

pub const TIGHTER: f32 = 0.05;
const SPACE: f32 = 0.25;
const WIDEST_SPACE: f32 = 0.75;
const HYPHEN: f32 = 0.33;
const SHORTEST: f32 = 0.5;
const SHORT_LAST_LINE: f32 = 0.15;
const RAGGED: f32 = 0.12;
const MAX_LINES: usize = 2000;

pub fn tighten(doc: &mut BaseDocument) {
    let root = doc.root_element();
    let spacing = |node: NodeId| Some(doc.get_node(node)?.primary_styles()?.slow_clone_word_spacing());
    let normal = spacing(root.id);
    let mut marks = Vec::new();
    let mut nodes = vec![(root.id, false)];
    while let Some((id, tight)) = nodes.pop() {
        let Some(node) = doc.get_node(id) else {
            continue;
        };
        let Some(styles) = node.primary_styles().filter(|_| node.is_element()) else {
            continue;
        };
        let is_block = styles.clone_display().outside() != DisplayOutside::Inline;
        let is_even =
            || styles.clone_text_align() == TextAlignKeyword::Justify && styles.clone_direction() == direction::T::Ltr;
        let is_own = spacing(id) != normal;
        let wanted = !is_own && if is_block { is_even() } else { tight };
        if wanted != tight {
            let mark = match (wanted, is_own) {
                (true, _) => "tight",
                (false, true) => "own",
                (false, false) => "normal",
            };
            marks.push((id, mark));
        }
        nodes.extend(node.children.iter().map(|child| (*child, wanted)));
    }
    let mut mutator = doc.mutate();
    for (id, mark) in marks {
        mutator.set_attribute(id, name("data-words"), mark);
    }
}

pub fn space_paragraphs(doc: &mut BaseDocument) {
    let mut margins: HashMap<[i32; 2], Vec<NodeId>> = HashMap::new();
    for id in fixes::all(doc, "p:not(blockquote p,li p,dd p,td p,th p)") {
        let Some(styles) = doc.get_node(id).and_then(|node| node.primary_styles()) else {
            continue;
        };
        let margin = styles.get_margin();
        let size = |margin: &Margin| match margin {
            Margin::LengthPercentage(length) => length.to_length().map(|length| (length.px() * 10.0).round() as i32),
            _ => None,
        };
        if let (Some(top), Some(bottom)) = (size(&margin.margin_top), size(&margin.margin_bottom)) {
            margins.entry([top, bottom]).or_default().push(id);
        }
    }
    let most = margins
        .into_values()
        .max_by_key(|found| (found.len(), std::cmp::Reverse(found[0])));
    let mut mutator = doc.mutate();
    for id in most.unwrap_or_default() {
        mutator.set_attribute(id, name("data-paragraph"), "");
    }
}

pub fn even_out(doc: &mut BaseDocument, text: &ChapterText) {
    let segmenter = LineSegmenter::new_for_non_complex_scripts(LineBreakOptions::default());
    let mut known = HashMap::new();
    let mut roots = Vec::new();
    for segment in text.segments.iter().filter(|segment| !segment.drawn) {
        let Some(line_box) = InlineBox::around(doc, segment.node) else {
            continue;
        };
        let index = *known.entry(line_box.node).or_insert_with(|| {
            roots.push((line_box.node, false));
            roots.len() - 1
        });
        let parent = doc.get_node(segment.node).and_then(Node::parent_node);
        let first_line = parent.filter(|parent| fixes::tag(parent) == "first-line");
        roots[index].1 |=
            first_line.is_some_and(|line| line.attr("data-for".into()).is_some_and(|rules| !rules.is_empty()));
    }
    for (id, keep) in roots {
        let Some((size, tight, has_rules)) = doc.get_node(id).and_then(spacing) else {
            continue;
        };
        let element = doc.get_node_mut(id).and_then(|node| node.element_data_mut());
        let Some(mut text) = element.and_then(|element| element.inline_layout_data.take()) else {
            continue;
        };
        let size = size * text.layout.scale();
        let paragraph = Paragraph::read(&text, size, tight * size, keep || has_rules, &segmenter);
        let moved = paragraph.map(|paragraph| paragraph.apply(&mut text));
        if let Some(element) = doc.get_node_mut(id).and_then(|node| node.element_data_mut()) {
            element.inline_layout_data = Some(text);
        }
        for (id, x, y) in moved.into_iter().flatten() {
            if let Some(node) = doc.get_node_mut(id) {
                let location = &mut node.final_layout_mut().location;
                location.x += x;
                location.y += y;
            }
        }
    }
}

fn spacing(root: &Node) -> Option<(f32, f32, bool)> {
    let styles = root.primary_styles()?;
    if styles.clone_text_align_last() != text_align_last::T::Auto {
        return None;
    }
    let is_tight = std::iter::successors(Some(root), |node| node.parent_node())
        .find_map(|node| node.attr("data-words".into()))
        .is_some_and(|words| words == "tight");
    let size = styles.get_font().font_size.computed_size().px();
    let text = styles.get_inherited_text();
    let has_rules = text.word_break != WordBreak::Normal || text.line_break != LineBreak::Auto;
    Some((size, if is_tight { TIGHTER } else { 0.0 }, has_rules))
}

struct Line {
    end: usize,
    left: f32,
    top: f32,
    width: f32,
    indent: f32,
    is_last: bool,
}

struct Gap {
    at: usize,
    from: f32,
    to: f32,
    words_before: usize,
    words_after: usize,
    hyphen: Hyphen,
    hang: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Hyphen {
    None,
    Written,
    Soft,
}

struct Step {
    cost: f64,
    before: usize,
}

struct Paragraph {
    lines: Vec<Line>,
    gaps: Vec<Gap>,
    size: f32,
    tight: f32,
    justified: bool,
    has_floats: bool,
    keep: bool,
}

struct Planned {
    end: usize,
    limit: f32,
    width: f32,
}

impl Paragraph {
    fn read(
        text: &TextLayout,
        size: f32,
        tight: f32,
        keep: bool,
        segmenter: &LineSegmenterBorrowed<'static>,
    ) -> Option<Self> {
        let layout = &text.layout;
        let justified = match layout.alignment()? {
            Alignment::Justify => true,
            Alignment::Start => false,
            Alignment::Left if !layout.is_rtl() => false,
            _ => return None,
        };
        let count = layout.len();
        if !(1..=MAX_LINES).contains(&count) || layout.floated_boxes().any(|found| found.index > 0) {
            return None;
        }
        let mut lines = Vec::with_capacity(count);
        let mut heights = HashSet::new();
        for line in layout.lines() {
            let reason = line.break_reason();
            if reason == BreakReason::Emergency {
                return None;
            }
            let metrics = line.metrics();
            heights.insert(metrics.line_height.to_bits());
            lines.push(Line {
                end: line.text_range().end,
                left: metrics.inline_min_coord,
                top: metrics.block_min_coord,
                width: metrics.inline_max_coord - metrics.inline_min_coord,
                indent: metrics.indent,
                is_last: reason != BreakReason::Regular,
            });
        }
        if tight == 0.0 && lines.iter().all(|line| line.is_last) {
            return None;
        }
        let first = &lines[0];
        let has_floats = lines
            .iter()
            .any(|line| line.left != first.left || (line.width - first.width).abs() > 0.5);
        if has_floats && heights.len() > 1 {
            return None;
        }
        let gaps = gaps(text, segmenter, size, justified && !layout.is_rtl());
        let words = gaps.last().map_or(0, |gap| gap.words_before);
        Some(Self {
            keep: keep || words < lines.len() * 2,
            gaps,
            lines,
            size,
            tight,
            justified,
            has_floats,
        })
    }

    fn apply(&self, text: &mut TextLayout) -> Vec<(NodeId, f32, f32)> {
        let Some(plan) = self.plan() else {
            return Vec::new();
        };
        let layout = &mut text.layout;
        let before = layout.clone();
        let options = AlignmentOptions {
            align_when_overflowing: false,
            last_line_alignment: (self.tight > 0.0).then_some(Alignment::Justify),
        };
        layout.set_alignment(before.alignment().unwrap_or_default(), options);
        let widest = before.layout_max_advance() + self.size;
        let mut breaker = layout.break_lines();
        breaker.state_mut().set_layout_max_advance(widest);
        for (line, planned) in self.lines.iter().zip(&plan) {
            let state = breaker.state_mut();
            state.set_line_x(line.left);
            if self.has_floats {
                state.set_line_y(line.top as f64);
            }
            state.set_line_max_advance(planned.limit.min(widest));
            while let Some(YieldData::FloatedBox(_)) = breaker.break_next() {}
            breaker.set_prior_line_width(planned.width);
        }
        let is_done = breaker.break_next().is_none();
        breaker.finish();
        let same = layout.len() == plan.len()
            && layout
                .lines()
                .zip(&plan)
                .all(|(line, planned)| line.text_range().end == planned.end)
            && (layout.height() - before.height()).abs() < 0.5;
        if !is_done || !same {
            *layout = before;
            return Vec::new();
        }
        let scale = layout.scale();
        let old = boxes(&before);
        let moved = boxes(layout).into_iter().zip(old);
        moved
            .map(|((id, x, y), (_, from_x, from_y))| (NodeId::from_u64(id), (x - from_x) / scale, (y - from_y) / scale))
            .collect()
    }

    fn plan(&self) -> Option<Vec<Planned>> {
        let mut plan = Vec::with_capacity(self.lines.len());
        let mut start = 0;
        for lines in self.lines.split_inclusive(|line| line.is_last) {
            let end = lines.last()?.end;
            let from = self.gaps.partition_point(|gap| gap.at < start);
            let to = self.gaps.partition_point(|gap| gap.at < end);
            if self.gaps.get(from)?.at != start || self.gaps.get(to)?.at != end {
                return None;
            }
            let breaks = match from == to || lines.len() == 1 || self.keep {
                true => None,
                false => self.best(lines, from, to),
            };
            let breaks = breaks.or_else(|| self.as_before(lines, from))?;
            let found = lines.iter().zip(breaks);
            plan.extend(found.map(|(line, (start, end))| self.planned(line, start, end)));
            start = end;
        }
        Some(plan)
    }

    fn as_before(&self, lines: &[Line], mut start: usize) -> Option<Vec<(usize, usize)>> {
        let breaks = lines.iter().map(|line| {
            let end = self.gaps.binary_search_by_key(&line.end, |gap| gap.at).ok()?;
            Some((std::mem::replace(&mut start, end), end))
        });
        breaks.collect()
    }

    fn best(&self, lines: &[Line], from: usize, to: usize) -> Option<Vec<(usize, usize)>> {
        let room = |line: &Line| line.width - line.indent;
        let mut left: f32 = lines.iter().map(room).sum();
        let mut steps: Vec<Vec<(usize, Step)>> = Vec::with_capacity(lines.len());
        let mut starts = vec![(from, Step { cost: 0.0, before: 0 })];
        for (index, line) in lines.iter().enumerate() {
            let room = room(line);
            left -= room;
            let mut ends: Vec<Option<Step>> = Vec::new();
            let first = starts.first()?.0 + 1;
            for (position, (start, step)) in starts.iter().enumerate() {
                let range = match line.is_last {
                    true => to..to + 1,
                    false => start + 1..to,
                };
                for end in range {
                    let width = self.width(*start, end);
                    if width > room + self.gaps[end].hang + 0.01 {
                        break;
                    }
                    if !line.is_last
                        && (width < room * SHORTEST || self.gaps[to].from - self.gaps[end].to > left + self.size)
                    {
                        continue;
                    }
                    let cost = step.cost + self.cost(*start, end, room, line.is_last, index + 2 == lines.len());
                    let slot = end - first;
                    if ends.len() <= slot {
                        ends.resize_with(slot + 1, || None);
                    }
                    if ends[slot].as_ref().is_none_or(|best| cost < best.cost) {
                        ends[slot] = Some(Step { cost, before: position });
                    }
                }
            }
            steps.push(std::mem::take(&mut starts));
            let found = ends.into_iter().enumerate();
            starts = found.filter_map(|(slot, step)| Some((first + slot, step?))).collect();
        }
        let (mut end, step) = starts.pop()?;
        let mut before = step.before;
        let mut breaks = Vec::with_capacity(lines.len());
        for row in steps.iter().rev() {
            let (start, step) = &row[before];
            breaks.push((*start, end));
            end = *start;
            before = step.before;
        }
        breaks.reverse();
        Some(breaks)
    }

    fn width(&self, start: usize, end: usize) -> f32 {
        self.gaps[end].from - self.gaps[start].to
    }

    fn words(&self, start: usize, end: usize) -> usize {
        self.gaps[end].words_before.saturating_sub(self.gaps[start].words_after)
    }

    fn cost(&self, start: usize, end: usize, room: f32, is_last: bool, is_next_to_last: bool) -> f64 {
        let width = self.width(start, end);
        if is_last {
            let short = width < room * SHORT_LAST_LINE;
            let rest_of_word = self.gaps[start].hyphen == Hyphen::Soft && self.words(start, end) == 0;
            return match (rest_of_word, short) {
                (true, _) => 40_000.0,
                (false, true) => 5_000.0,
                _ => 0.0,
            };
        }
        let gap = &self.gaps[end];
        let slack = room + gap.hang - width;
        let badness = match self.justified {
            true => {
                let words = self.words(start, end).max(1) as f32;
                let extra = slack / words - self.tight;
                let ratio = match extra < 0.0 {
                    true => extra / self.tight.max(0.01),
                    false => extra / (SPACE * self.size / 2.0),
                };
                let lonely = if self.words(start, end) == 0 { 4.0 } else { 1.0 };
                100.0 * f64::from(ratio.abs() * lonely).powi(3)
            }
            false => 100.0 * f64::from(slack / (room * RAGGED)).powi(3),
        };
        let penalty: f64 = match (gap.hyphen, self.justified) {
            (Hyphen::None, _) => 0.0,
            (Hyphen::Written, _) => 25.0,
            (Hyphen::Soft, true) => 50.0,
            (Hyphen::Soft, false) => 200.0,
        };
        let ladder = gap.hyphen != Hyphen::None && self.gaps[start].hyphen != Hyphen::None;
        let mut cost = (10.0 + badness).powi(2) + penalty.powi(2);
        cost += if ladder { 10_000.0 } else { 0.0 };
        cost += if gap.hyphen == Hyphen::Soft && is_next_to_last {
            5_000.0
        } else {
            0.0
        };
        cost
    }

    fn planned(&self, line: &Line, start: usize, end: usize) -> Planned {
        let gap = &self.gaps[end];
        let width = self.width(start, end);
        let room = line.width - line.indent;
        let words = self.words(start, end);
        let normal = (width + words as f32 * self.tight).min(room + gap.hang);
        if line.is_last {
            return Planned {
                end: gap.at,
                limit: line.width,
                width: match self.tight > 0.0 {
                    true => normal + line.indent,
                    false => line.width,
                },
            };
        }
        let next = self.gaps.get(end + 1).map_or(self.size, |next| next.from - gap.from);
        let extra = (room + gap.hang - width) / words.max(1) as f32;
        let too_wide = self.justified && (words == 0 || extra > WIDEST_SPACE * self.size);
        Planned {
            end: gap.at,
            limit: width + line.indent + (next * 0.4).min(self.size),
            width: match too_wide && self.tight > 0.0 {
                true => normal + line.indent,
                false => line.width + if self.justified { gap.hang } else { 0.0 },
            },
        }
    }
}

fn boxes(layout: &Layout<TextBrush>) -> Vec<(u64, f32, f32)> {
    if layout.inline_boxes().len() == 0 {
        return Vec::new();
    }
    let items = layout.lines().flat_map(|line| line.items());
    let mut boxes: Vec<_> = items
        .filter_map(|item| match item {
            PositionedLayoutItem::InlineBox(found) => Some((found.id, found.x, found.y)),
            _ => None,
        })
        .collect();
    boxes.sort_by_key(|(id, ..)| *id);
    boxes
}

struct Letter {
    at: usize,
    x: f32,
    is_space: bool,
    is_word_gap: bool,
}

fn gaps(text: &TextLayout, segmenter: &LineSegmenterBorrowed<'static>, size: f32, hangs: bool) -> Vec<Gap> {
    let mut layout = text.layout.clone();
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    layout.break_all_lines(None);
    let mut letters: Vec<Letter> = Vec::with_capacity(text.text.len() + 1);
    for cluster in layout
        .lines()
        .flat_map(|line| line.runs())
        .flat_map(|run| run.clusters())
    {
        let range = cluster.text_range();
        let is_newline = cluster.is_hard_line_break();
        letters.push(Letter {
            at: range.start,
            x: if is_newline { 0.0 } else { cluster.advance() },
            is_space: is_newline || text.text[range.clone()].chars().all(|c| matches!(c, ' ' | '\t' | '\n')),
            is_word_gap: cluster.is_space_or_nbsp(),
        });
    }
    letters.sort_by_key(|letter| letter.at);
    letters.push(Letter {
        at: text.text.len(),
        x: 0.0,
        is_space: false,
        is_word_gap: false,
    });
    let mut x = 0.0;
    let mut words = 0;
    let mut counts = Vec::with_capacity(letters.len());
    for letter in &mut letters {
        counts.push(words);
        words += usize::from(letter.is_word_gap);
        let advance = letter.x;
        letter.x = x;
        x += advance;
    }
    let mut gaps = Vec::new();
    let mut index = 0;
    for at in std::iter::once(0).chain(segmenter.segment_str(&text.text)) {
        while letters[index].at < at {
            index += 1;
        }
        if letters[index].at != at || gaps.last().is_some_and(|gap: &Gap| gap.at == at) {
            continue;
        }
        let spaces = letters[..index]
            .iter()
            .rev()
            .take_while(|letter| letter.is_space)
            .count();
        let end = index - spaces;
        let before = text.text[..letters[end].at].chars().next_back();
        let own = end.checked_sub(1).map_or(0.0, |last| letters[end].x - letters[last].x);
        let (hyphen, hang) = match before {
            Some('\u{ad}') if spaces == 0 => (Hyphen::Soft, -0.5 * HYPHEN * size),
            Some('-' | '\u{2010}') => (Hyphen::Written, 0.5 * own),
            Some('.' | ',') => (Hyphen::None, 0.6 * own),
            Some('\'' | '"' | '\u{2018}'..='\u{201f}' | '\u{ab}' | '\u{bb}' | '\u{2039}' | '\u{203a}') => {
                (Hyphen::None, 0.5 * own)
            }
            Some(':' | ';' | '!' | '?') => (Hyphen::None, 0.2 * own),
            _ => (Hyphen::None, 0.0),
        };
        gaps.push(Gap {
            at,
            from: letters[end].x,
            to: letters[index].x,
            words_before: counts[end],
            words_after: counts[index],
            hyphen,
            hang: if hangs { hang } else { 0.0 },
        });
    }
    gaps
}
