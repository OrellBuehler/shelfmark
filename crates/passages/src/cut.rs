use std::ops::Range;

const WHOLE: usize = 800;
const LONG: usize = 1200;
const ENDS: &str = ".!?…。！？";
const CLOSES: &str = "\"'”’»«)]」』";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Passage {
    pub ink: usize,
    pub chapter: Option<String>,
    pub text: String,
}

pub(crate) fn ink(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn end(text: &str) -> usize {
    let limit = text.floor_char_boundary(LONG);
    if limit == text.len() {
        return limit;
    }
    let (mut sentence, mut word) = (None, None);
    let mut closing = false;
    for (at, c) in text[..limit].char_indices() {
        let next = at + c.len_utf8();
        if c == ' ' {
            word = Some(next);
        }
        if closing && c == ' ' || "。！？".contains(c) {
            sentence = Some(next);
        }
        closing = ENDS.contains(c) || closing && CLOSES.contains(c);
    }
    let sentence = sentence.filter(|at| *at > LONG / 3);
    sentence.or(word).unwrap_or(limit)
}

fn pieces(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from;
        from += end(&text[from..]);
        (start < text.len()).then_some(start..from)
    })
}

pub(crate) fn passages(
    blocks: &[(usize, String)],
    chapters: &[(usize, String)],
    chapter: &mut Option<String>,
) -> Vec<Passage> {
    let mut chapters = chapters.iter().peekable();
    let mut out: Vec<Passage> = Vec::new();
    for (at, block) in blocks {
        let mut fresh = out.is_empty();
        while let Some((_, title)) = chapters.next_if(|(from, _)| from <= at) {
            *chapter = Some(title.clone()).filter(|title| !title.is_empty());
            fresh = true;
        }
        for piece in pieces(block) {
            let text = block[piece.clone()].trim_end();
            match out.last_mut() {
                Some(last) if !fresh && last.text.len() + text.len() < WHOLE => {
                    last.text.push('\n');
                    last.text.push_str(text);
                }
                _ => out.push(Passage {
                    ink: at + ink(&block[..piece.start]),
                    chapter: chapter.clone(),
                    text: text.to_string(),
                }),
            }
            fresh = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_paragraphs_share_a_passage_within_their_chapter() {
        let block = |at: usize, text: &str| (at, text.to_string());
        let blocks = [block(0, "One"), block(3, "It was late."), block(13, "Two")];
        let titles = [block(0, "One"), block(13, "Two")];
        let mut chapter = Some("Before".to_string());
        let made = passages(&blocks, &titles, &mut chapter);
        let texts: Vec<_> = made
            .iter()
            .map(|p| (p.ink, p.chapter.as_deref().unwrap(), p.text.as_str()))
            .collect();
        assert_eq!(texts, [(0, "One", "One\nIt was late."), (13, "Two", "Two")]);
        assert_eq!(chapter.as_deref(), Some("Two"));
    }

    #[test]
    fn a_long_paragraph_is_cut_after_a_sentence() {
        let text = "The keeper went up. “Is it lit?” he asked. ".repeat(60);
        let made = passages(&[(5, text.trim_end().to_string())], &[], &mut None);
        assert!(made.len() > 2);
        for passage in &made {
            assert!(passage.text.len() <= LONG);
            assert!(passage.text.ends_with(['.', '”']));
        }
        let all: usize = made.iter().map(|p| ink(&p.text)).sum();
        assert_eq!(all, ink(&text));
        assert_eq!(made[1].ink, 5 + ink(&made[0].text));
        let solid = "x".repeat(3000);
        assert_eq!(passages(&[(0, solid)], &[], &mut None).len(), 3);
    }
}
