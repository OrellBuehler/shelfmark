use std::ops::Range;

#[derive(Debug, Clone, Copy)]
pub struct Atom {
    pub top: f32,
    pub bottom: f32,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Head {
    pub top: f32,
    pub bottom: f32,
    pub end: f32,
}

#[derive(Debug, Default)]
pub struct Flow {
    pub atoms: Vec<Atom>,
    pub keep: Vec<(f32, f32)>,
    pub breaks: Vec<f32>,
    pub heads: Vec<Head>,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub top: f32,
    pub bottom: f32,
    pub start: usize,
    pub end: usize,
    pub head: Option<(f32, f32)>,
    pub above: f32,
    pub height: u32,
}

impl Page {
    pub fn head_height(&self) -> f32 {
        self.head.map_or(0.0, |(top, bottom)| bottom - top)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Strip {
    pub scale: f32,
    pub height: u32,
    pub above: u32,
    pub below: u32,
    pub fill: bool,
    pub crop: bool,
}

struct Intervals(Vec<(f32, f32)>);

impl Intervals {
    fn new(mut intervals: Vec<(f32, f32)>) -> Self {
        intervals.retain(|(top, bottom)| bottom - top > SLACK);
        intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f32, f32)> = Vec::with_capacity(intervals.len());
        for (top, bottom) in intervals {
            match merged.last_mut() {
                Some(last) if top < last.1 - ROUNDING => last.1 = last.1.max(bottom),
                Some(last) => {
                    last.1 = last.1.min(top);
                    merged.push((top, bottom));
                }
                None => merged.push((top, bottom)),
            }
        }
        Self(merged)
    }

    fn last_cut(&self, limit: f32) -> f32 {
        let index = self.0.partition_point(|(top, _)| *top < limit - SLACK);
        match index.checked_sub(1).map(|index| self.0[index]) {
            Some((top, bottom)) if bottom > limit + SLACK => top,
            _ => limit,
        }
    }

    fn covers(&self, at: f32) -> bool {
        let index = self.0.partition_point(|(top, _)| *top < at - SLACK);
        index > 0 && self.0[index - 1].1 > at + SLACK
    }
}

const SLACK: f32 = 0.05;
const ROUNDING: f32 = 1.0;

impl Flow {
    fn sort(&mut self) -> f32 {
        self.atoms.sort_by(|a, b| a.top.total_cmp(&b.top));
        self.breaks.sort_by(f32::total_cmp);
        self.atoms.iter().fold(self.height, |end, atom| end.max(atom.bottom))
    }

    pub fn cut_strip(mut self, strip: Strip, length: usize) -> Vec<Page> {
        let (mut top, mut end) = (0, (self.sort() * strip.scale).round() as u32);
        if strip.crop && !self.atoms.is_empty() {
            let bottom = self.atoms.iter().fold(0.0, |bottom: f32, atom| bottom.max(atom.bottom));
            top = (self.atoms[0].top.max(0.0) * strip.scale).floor() as u32;
            end = (bottom * strip.scale).ceil() as u32;
        }
        let tallest = strip.height as f32 / strip.scale / 4.0;
        let lines = self.atoms.iter().filter(|atom| atom.bottom - atom.top < tallest);
        let lines = Intervals::new(lines.map(|atom| (atom.top, atom.bottom)).collect());
        let mut above = strip.above.min(strip.height / 2);
        let mut pages = Vec::new();
        while top < end || pages.is_empty() {
            let limit = top + (strip.height - above).max(1);
            let cut = match limit < end {
                true => (lines.last_cut(limit as f32 / strip.scale) * strip.scale).floor() as u32,
                false => end,
            };
            let cut = if cut > top || limit >= end { cut } else { limit };
            pages.push(Page {
                top: top as f32 / strip.scale,
                bottom: cut as f32 / strip.scale,
                start: 0,
                end: length,
                head: None,
                above: above as f32,
                height: above + cut - top,
            });
            above = 0;
            top = cut;
        }
        let missing = match strip.fill {
            true => strip
                .height
                .saturating_sub(pages.iter().map(|page| page.height).sum::<u32>() + strip.below),
            false => 0,
        };
        if let Some(page) = pages.last_mut() {
            page.height = (page.height + strip.below + missing).max(1);
        }
        self.fill(&mut pages);
        pages
    }

    fn fill(&self, pages: &mut [Page]) {
        let mut atoms = self.atoms.iter().peekable();
        for index in 0..pages.len() {
            let mut start = usize::MAX;
            while let Some(atom) = atoms.next_if(|atom| atom.top < pages[index].bottom - SLACK) {
                start = start.min(atom.offset);
            }
            let Some(before) = index.checked_sub(1) else {
                continue;
            };
            let previous = pages[before].start;
            let start = match start {
                usize::MAX if atoms.peek().is_none() => pages[index].end,
                usize::MAX => previous,
                start => start.max(previous),
            };
            pages[before].end = start;
            pages[index].start = start;
        }
    }

    pub fn paginate(mut self, height: f32, length: usize, centered: bool) -> Vec<Page> {
        let height = height.max(1.0);
        let end = self.sort();
        let lines = || self.atoms.iter().map(|atom| (atom.top, atom.bottom));
        let strong = Intervals::new(lines().collect());
        let weak = Intervals::new(lines().chain(self.keep.iter().copied()).collect());

        let mut slices: Vec<Range<f32>> = Vec::new();
        let mut top = 0.0;
        let mut breaks = self.breaks.iter().copied().peekable();
        while top < end - SLACK {
            let limit = top + height - self.head_at(top, height).map_or(0.0, |(top, bottom)| bottom - top);
            while breaks.next_if(|b| *b <= top + SLACK).is_some() {}
            let first = match strong.covers(top) {
                true => Some(top),
                false => self.next_atom(top),
            };
            if let Some(forced) = breaks.next_if(|b| *b <= limit + SLACK) {
                if first.is_some_and(|first| first < forced - SLACK) {
                    slices.push(top..forced);
                }
                top = forced;
                continue;
            }
            if limit >= end - SLACK {
                if first.is_some() || slices.is_empty() {
                    slices.push(top..end);
                }
                break;
            }
            let Some(first) = first else {
                break;
            };
            if first >= limit {
                top = first;
                continue;
            }
            let cut = [weak.last_cut(limit), strong.last_cut(limit)]
                .into_iter()
                .find(|cut| *cut > first + SLACK)
                .unwrap_or_else(|| self.rough_cut(first, limit));
            slices.push(top..cut);
            top = match self.next_atom(cut) {
                Some(next) if next > cut && !strong.covers(cut) => match breaks.peek() {
                    Some(forced) if *forced <= next => *forced,
                    _ => next,
                },
                _ => cut,
            };
        }
        if slices.is_empty() {
            slices.push(0.0..end.max(1.0));
        }

        let mut pages: Vec<Page> = slices
            .into_iter()
            .map(|slice| Page {
                top: slice.start,
                bottom: slice.end,
                start: 0,
                end: length,
                above: match centered {
                    true => self.space_above(&slice, height),
                    false => 0.0,
                },
                head: self.head_at(slice.start, height),
                height: 0,
            })
            .collect();
        self.fill(&mut pages);
        pages
    }

    fn space_above(&self, slice: &Range<f32>, height: f32) -> f32 {
        let atoms = || self.atoms.iter().filter(|atom| slice.contains(&atom.top));
        let top = atoms().map(|atom| atom.top).fold(slice.end, f32::min);
        let bottom = atoms().map(|atom| atom.bottom).fold(top, f32::max);
        ((height - (bottom - top)) / 2.0 - (top - slice.start)).max(0.0)
    }

    fn head_at(&self, top: f32, height: f32) -> Option<(f32, f32)> {
        self.heads
            .iter()
            .rfind(|head| head.bottom <= top + SLACK && top < head.end - SLACK)
            .map(|head| (head.top, head.bottom))
            .filter(|(top, bottom)| bottom - top <= height / 3.0)
    }

    fn next_atom(&self, top: f32) -> Option<f32> {
        let index = self.atoms.partition_point(|atom| atom.top < top - SLACK);
        self.atoms.get(index).map(|atom| atom.top)
    }

    fn rough_cut(&self, first: f32, limit: f32) -> f32 {
        let from = self.atoms.partition_point(|atom| atom.top <= first + SLACK);
        let to = self.atoms.partition_point(|atom| atom.top < limit);
        self.atoms[from..to.max(from)]
            .iter()
            .map(|atom| atom.top)
            .rev()
            .take(64)
            .map(|cut| {
                let crossed = self.atoms[..to]
                    .iter()
                    .filter(|atom| atom.top < cut - SLACK && atom.bottom > cut + SLACK)
                    .count();
                (crossed, cut)
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)))
            .map_or(limit, |(_, cut)| cut)
    }
}

pub fn page_at(pages: &[Page], offset: usize) -> usize {
    let mut index = pages.partition_point(|page| page.start <= offset).saturating_sub(1);
    while index > 0 && pages[index - 1].start == pages[index].start {
        index -= 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(count: usize, height: f32) -> Flow {
        Flow {
            atoms: (0..count)
                .map(|n| Atom {
                    top: n as f32 * height,
                    bottom: (n + 1) as f32 * height,
                    offset: n * 10,
                })
                .collect(),
            height: count as f32 * height,
            ..Default::default()
        }
    }

    fn cuts(pages: &[Page]) -> Vec<(f32, f32)> {
        pages.iter().map(|p| (p.top, p.bottom)).collect()
    }

    #[test]
    fn repeats_table_heads() {
        let mut flow = lines(30, 10.0);
        flow.heads.push(Head {
            top: 50.0,
            bottom: 70.0,
            end: 250.0,
        });
        let pages = flow.paginate(100.0, 300, false);
        let slices: Vec<_> = pages.iter().map(|page| (page.top, page.bottom, page.head)).collect();
        let head = Some((50.0, 70.0));
        assert_eq!(
            slices,
            [
                (0.0, 100.0, None),
                (100.0, 180.0, head),
                (180.0, 260.0, head),
                (260.0, 300.0, None)
            ]
        );
    }

    #[test]
    fn ignores_overlaps_from_rounding() {
        let mut flow = lines(10, 20.0);
        for atom in &mut flow.atoms[3..] {
            atom.top -= 0.3;
            atom.bottom -= 0.3;
        }
        flow.keep = vec![(20.0, 60.0), (59.7, 99.7)];
        let pages = flow.paginate(70.0, 100, false);
        assert_eq!(cuts(&pages)[0], (0.0, 59.7));
        assert_eq!(pages[1].start, 30);
    }

    #[test]
    fn cuts_between_lines() {
        let pages = lines(10, 20.0).paginate(70.0, 100, false);
        assert_eq!(
            cuts(&pages),
            [(0.0, 60.0), (60.0, 120.0), (120.0, 180.0), (180.0, 200.0)]
        );
        assert_eq!(pages[1].start, 30);
        assert_eq!(pages[1].end, 60);
        assert_eq!(pages[3].end, 100);
        assert_eq!(page_at(&pages, 59), 1);
        assert_eq!(page_at(&pages, 60), 2);
        assert_eq!(page_at(&pages, 1000), 3);
    }

    #[test]
    fn keeps_groups_together_when_they_fit() {
        let mut flow = lines(10, 20.0);
        flow.keep.push((40.0, 100.0));
        assert_eq!(
            cuts(&flow.paginate(70.0, 100, false))[..2],
            [(0.0, 40.0), (40.0, 100.0)]
        );
        let mut flow = lines(10, 20.0);
        flow.keep.push((0.0, 200.0));
        assert_eq!(cuts(&flow.paginate(70.0, 100, false))[0], (0.0, 60.0));
    }

    #[test]
    fn follows_forced_breaks_without_blank_pages() {
        let mut flow = lines(6, 20.0);
        flow.breaks = vec![0.0, 40.0, 40.0];
        assert_eq!(
            cuts(&flow.paginate(70.0, 60, false)),
            [(0.0, 40.0), (40.0, 100.0), (100.0, 120.0)]
        );
    }

    #[test]
    fn skips_gaps_at_page_starts_and_cuts_tall_pictures() {
        let flow = Flow {
            atoms: vec![
                Atom {
                    top: 0.0,
                    bottom: 50.0,
                    offset: 0,
                },
                Atom {
                    top: 90.0,
                    bottom: 300.0,
                    offset: 5,
                },
            ],
            height: 320.0,
            ..Default::default()
        };
        assert_eq!(
            cuts(&flow.paginate(80.0, 6, false)),
            [(0.0, 80.0), (90.0, 170.0), (170.0, 250.0), (250.0, 320.0)]
        );
    }

    #[test]
    fn strips_after_the_text_are_empty() {
        let strip = Strip {
            scale: 1.0,
            height: 100,
            above: 20,
            below: 30,
            fill: false,
            crop: false,
        };
        let mut flow = lines(4, 20.0);
        flow.height = 95.0;
        let pages = flow.cut_strip(strip, 40);
        let ranges: Vec<_> = pages.iter().map(|page| (page.start, page.end, page.height)).collect();
        assert_eq!(ranges, [(0, 40, 100), (40, 40, 45)]);
        assert_eq!((page_at(&pages, 39), page_at(&pages, 40)), (0, 1));
    }

    #[test]
    fn always_has_a_page() {
        assert_eq!(Flow::default().paginate(80.0, 0, false).len(), 1);
    }
}
