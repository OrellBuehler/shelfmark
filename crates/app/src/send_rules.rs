use std::collections::{HashMap, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shelfmark_model::*;

use crate::kindle::{self, EMAIL, check_target, choose, device_target};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const MAX_MATCHES: usize = 50;
const MAX_VALUE: usize = 200;
const MAX_KEEP: usize = 50;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "SendRuleField")]
enum Field {
    Series,
    Author,
    Tag,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SendRule")]
struct Match {
    field: Field,
    value: String,
}

#[derive(Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendRules {
    #[serde(default, rename = "match")]
    matches: Vec<Match>,
    #[serde(default)]
    keep: Option<usize>,
}

fn fold(text: &str) -> String {
    text.trim().to_lowercase()
}

struct Wanted(HashSet<(Field, String)>);

impl Wanted {
    fn new(rules: &SendRules) -> Self {
        Wanted(
            rules
                .matches
                .iter()
                .map(|rule| (rule.field, fold(&rule.value)))
                .collect(),
        )
    }

    fn book(&self, book: &BookSummary) -> bool {
        let has = |field, text: &String| self.0.contains(&(field, fold(text)));
        self.0.is_empty()
            || book.series.as_ref().is_some_and(|s| has(Field::Series, s))
            || book.authors.iter().any(|a| has(Field::Author, a))
            || book.tags.iter().any(|t| has(Field::Tag, t))
    }
}

fn tidy(rules: SendRules, target: &str) -> R<Option<SendRules>> {
    if let Some(keep) = rules.keep {
        if target == EMAIL {
            return Err("Only a device can keep a number of books".into());
        }
        if !(1..=MAX_KEEP).contains(&keep) {
            return Err(format!("Keep between 1 and {MAX_KEEP} books"));
        }
    }
    let mut seen = HashSet::new();
    let mut matches = Vec::new();
    for rule in rules.matches {
        let value = rule.value.trim();
        if value.is_empty() || value.chars().count() > MAX_VALUE {
            return Err(format!(
                "A rule needs a value of 1 to {MAX_VALUE} characters"
            ));
        }
        if seen.insert((rule.field, fold(value))) {
            matches.push(Match {
                field: rule.field,
                value: value.to_string(),
            });
        }
    }
    if matches.len() > MAX_MATCHES {
        return Err(format!("At most {MAX_MATCHES} rules"));
    }
    let keep = rules.keep;
    Ok((!matches.is_empty() || keep.is_some()).then_some(SendRules { matches, keep }))
}

pub(crate) fn stored(open: &OpenLibrary, user: i64) -> R<HashMap<String, SendRules>> {
    Ok(open
        .reading
        .send_rules(user)
        .map_err(e)?
        .into_iter()
        .filter_map(|(target, rules)| Some((target, serde_json::from_str(&rules).ok()?)))
        .collect())
}

pub(crate) fn set(state: &AppState, user: i64, target: String, rules: Option<SendRules>) -> R<()> {
    let open = state.current()?;
    check_target(state, &open, user, &target)?;
    let rules = match rules {
        Some(rules) => tidy(rules, &target)?,
        None => None,
    };
    let newest = open.library.last_book_id().map_err(e)?;
    if stored(&open, user)?
        .get(&target)
        .is_none_or(|old| old.keep.is_none())
    {
        auto_enqueue(state, &open, user, &target)?;
    }
    let text = rules
        .map(|rules| serde_json::to_string(&rules))
        .transpose()
        .map_err(e)?;
    open.reading
        .set_send_rules(user, &target, text.as_deref(), newest)
        .map_err(e)?;
    if target == EMAIL {
        state.kindle.wake.notify_one();
    }
    Ok(())
}

pub(crate) fn auto_enqueue(state: &AppState, open: &OpenLibrary, user: i64, target: &str) -> R<()> {
    let Some(after) = open
        .reading
        .send_target(user, target)
        .map_err(e)?
        .and_then(|t| t.auto_after)
    else {
        return Ok(());
    };
    let rules = stored(open, user)?.remove(target).unwrap_or_default();
    let (books, upto) = match rules.keep {
        Some(keep) => top_up(state, open, user, target, &Wanted::new(&rules), keep)?,
        None => newer(open, user, target, &Wanted::new(&rules), after)?,
    };
    if books.is_empty() && upto <= after {
        return Ok(());
    }
    open.reading
        .enqueue_new(user, target, &books, upto)
        .map_err(e)
}

fn newer(
    open: &OpenLibrary,
    user: i64,
    target: &str,
    wanted: &Wanted,
    after: BookId,
) -> R<(Vec<BookId>, BookId)> {
    let mut new = open.library.book_ids_after(after).map_err(e)?;
    let upto = new.iter().copied().max().unwrap_or(after);
    if !new.is_empty() {
        let seen = open.reading.seen_books(user, target).map_err(e)?;
        new.retain(|id| !seen.contains(id));
    }
    if !new.is_empty() && !wanted.0.is_empty() {
        let fitting: HashSet<BookId> = open
            .library
            .list_books(&ListQuery::default())
            .map_err(e)?
            .iter()
            .filter(|book| book.id > after && wanted.book(book))
            .map(|book| book.id)
            .collect();
        new.retain(|id| fitting.contains(id));
    }
    Ok((new, upto))
}

fn top_up(
    state: &AppState,
    open: &OpenLibrary,
    user: i64,
    target: &str,
    wanted: &Wanted,
    keep: usize,
) -> R<(Vec<BookId>, BookId)> {
    let books = open.library.list_books(&ListQuery::default()).map_err(e)?;
    let upto = books.iter().map(|book| book.id).max().unwrap_or(0);
    let kindle = kindle::owned(state, user)?
        .iter()
        .any(|d| d.kindle && device_target(d.id) == target);
    let held = open.reading.held_books(user, target, kindle).map_err(e)?;
    let statuses = open.reading.statuses(user).map_err(e)?;
    let progress = open.reading.progress(user).map_err(e)?;
    let status = |id| statuses.get(&id).and_then(|s| s.status);
    let finished =
        |id| status(id) == Some(ReadStatus::Read) || progress.get(&id).is_some_and(|p| *p >= 1.0);
    let started = |id| {
        finished(id)
            || status(id) == Some(ReadStatus::Reading)
            || progress.get(&id).is_some_and(|p| *p > 0.0)
    };
    let have = books
        .iter()
        .filter(|b| held.contains(&b.id) && !finished(b.id) && wanted.book(b))
        .count();
    let missing = keep.saturating_sub(have);
    if missing == 0 {
        return Ok((Vec::new(), upto));
    }
    let seen = open.reading.seen_books(user, target).map_err(e)?;
    let mut series: HashMap<&str, (bool, BookId)> = HashMap::new();
    for book in &books {
        if let Some(name) = &book.series {
            let group = series.entry(name).or_insert((false, book.id));
            group.0 |= started(book.id);
            group.1 = group.1.min(book.id);
        }
    }
    let mut pool: Vec<(bool, BookId, f64, BookId)> = books
        .iter()
        .filter(|b| {
            !seen.contains(&b.id)
                && !held.contains(&b.id)
                && !finished(b.id)
                && wanted.book(b)
                && choose(&b.formats, kindle).is_some()
        })
        .map(|b| {
            let (begun, first) = b
                .series
                .as_deref()
                .map_or_else(|| (started(b.id), b.id), |name| series[name]);
            (!begun, first, b.series_index, b.id)
        })
        .collect();
    pool.sort_by(|a, b| {
        (a.0, a.1)
            .cmp(&(b.0, b.1))
            .then(a.2.total_cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    Ok((pool.into_iter().take(missing).map(|p| p.3).collect(), upto))
}
