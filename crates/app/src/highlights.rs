use std::collections::HashMap;

use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_model::*;

use crate::kindle::fnv;
use crate::reading::{civil, local_day};
use crate::state::AppState;
use crate::{R, e, library};

const OLD_DAYS: i64 = 30;

#[derive(Serialize, JsonSchema)]
pub struct Highlights {
    today: Option<String>,
    books: Vec<MarkedBook>,
}

#[derive(Serialize, JsonSchema)]
struct MarkedBook {
    book: BookSummary,
    marks: Vec<Annotation>,
}

pub fn highlights(state: &AppState, user: i64, offset: i64) -> R<Highlights> {
    let mut marks: HashMap<BookId, Vec<Annotation>> = HashMap::new();
    for mark in state.current()?.reading.highlights(user).map_err(e)? {
        marks.entry(mark.book_id).or_default().push(mark);
    }
    let mut books = Vec::new();
    if !marks.is_empty() {
        for book in library::list_books(state, user, ListQuery::default())? {
            if let Some(marks) = marks.remove(&book.id) {
                books.push(MarkedBook { book, marks });
            }
        }
    }
    books.sort_by(|a, b| newest(b).cmp(newest(a)));
    Ok(Highlights {
        today: of_the_day(books.iter().flat_map(|b| &b.marks), local_day(offset)),
        books,
    })
}

fn newest(book: &MarkedBook) -> &str {
    book.marks.last().map_or("", |mark| &mark.created)
}

fn of_the_day<'a>(marks: impl Iterator<Item = &'a Annotation>, today: i64) -> Option<String> {
    let quotes: Vec<_> = marks
        .filter(|m| m.kind == AnnotationKind::Highlight)
        .filter(|m| m.text.as_deref().is_some_and(|t| !t.trim().is_empty()))
        .collect();
    [OLD_DAYS, 1].into_iter().find_map(|age| {
        let (y, m, d) = civil(today - age);
        let last = format!("{y:04}-{m:02}-{d:02}");
        let mut old: Vec<_> = quotes
            .iter()
            .filter(|m| m.created.get(..10).unwrap_or("") <= last.as_str())
            .map(|m| (fnv(&m.id), &m.id))
            .collect();
        old.sort_unstable();
        let at = today.checked_rem_euclid(old.len() as i64)?;
        Some(old[at as usize].1.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(id: &str, created: &str) -> Annotation {
        Annotation {
            id: id.into(),
            book_id: 1,
            text: Some("so it goes".into()),
            created: created.into(),
            ..Annotation::default()
        }
    }

    #[test]
    fn an_old_highlight_comes_back_each_day() {
        let today = 20_816;
        assert_eq!(civil(today), (2026, 12, 29));
        let marks = [
            mark("a", "2026-01-05T10:00:00Z"),
            mark("b", "2026-11-29T23:00:00Z"),
            mark("c", ""),
            mark("d", "2026-11-30T00:00:00Z"),
            Annotation { kind: AnnotationKind::Bookmark, ..mark("e", "2026-01-05T10:00:00Z") },
            Annotation { text: Some(" ".into()), ..mark("f", "2026-01-05T10:00:00Z") },
        ];
        let shown = |from: usize, day| of_the_day(marks[from..].iter(), day);
        let week: Vec<_> = (0..6).filter_map(|n| shown(0, today + n)).collect();
        assert_eq!(week, ["b", "a", "c", "b", "d", "a"]);
        assert_eq!(shown(3, today).as_deref(), Some("d"));
        assert_eq!(shown(3, today - 29), None);
        assert_eq!(shown(4, today), None);
    }
}
