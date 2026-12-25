use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use shelfmark_model::*;
use shelfmark_reading::{DayRead, Goal, Word};

use crate::state::{AppState, OpenLibrary};
use crate::sync::{around, is_word};
use crate::{R, e};

const MAX_OFFSET: i64 = 14 * 60;
const TOP_BOOKS: usize = 10;
const FINISHED_SHOWN: usize = 200;
const MAX_FINISHED: usize = 2000;
const DAY: i64 = 86_400;
const RECENT_DAYS: i64 = 30;

pub const GOALS: [(&str, &str, i64); 5] = [
    ("booksYear", "books_year", 365),
    ("secondsMonth", "seconds_month", 350 * 3600),
    ("secondsDay", "seconds_day", 720 * 60),
    ("pagesDay", "pages_day", 1000),
    ("daysWeek", "days_week", 7),
];

fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn current(history: &[Goal]) -> Map<String, Value> {
    GOALS
        .iter()
        .map(|(name, kind, _)| {
            let value = history
                .iter()
                .rev()
                .find(|g| g.kind == *kind)
                .map_or(0, |g| g.value);
            ((*name).to_owned(), json!(value))
        })
        .collect()
}

fn in_force(history: &[Goal], kind: &str, when: i64) -> i64 {
    let mut of_kind = history.iter().filter(|g| g.kind == kind);
    let first = of_kind.next();
    history
        .iter()
        .filter(|g| g.kind == kind && g.since <= when)
        .next_back()
        .or(first)
        .map_or(0, |g| g.value)
}

fn save(open: &OpenLibrary, user: i64, goals: &Map<String, Value>, clamp: bool) -> R<()> {
    let mut checked = Vec::new();
    for (name, value) in goals {
        let Some((_, kind, most)) = GOALS.iter().find(|g| g.0 == name) else {
            if clamp {
                continue;
            }
            return Err(format!("Unknown goal {name}"));
        };
        let wrong = || format!("{name} is a whole number from 0 to {most}");
        let given = value.as_f64().filter(|n| n.is_finite()).ok_or_else(wrong)?;
        let fits = given.fract() == 0.0 && (0.0..=*most as f64).contains(&given);
        if !fits && !clamp {
            return Err(wrong());
        }
        checked.push((*kind, (given.max(0.0) as i64).min(*most)));
    }
    let at = now();
    for (kind, value) in checked {
        open.reading.set_goal(user, kind, value, at).map_err(e)?;
    }
    Ok(())
}

pub fn set_reading_goals(state: &AppState, user: i64, goals: Map<String, Value>) -> R<Value> {
    let open = state.current()?;
    save(&open, user, &goals, false)?;
    Ok(Value::Object(current(
        &open.reading.goals(user).map_err(e)?,
    )))
}

#[derive(Deserialize)]
pub struct DeviceReading {
    #[serde(default)]
    goals: Option<Map<String, Value>>,
    #[serde(default)]
    initial: bool,
    #[serde(default)]
    finished: Vec<DeviceFinished>,
    #[serde(default)]
    ratings: Vec<DeviceRating>,
    #[serde(default)]
    words: Vec<DeviceWord>,
}

#[derive(Deserialize)]
struct DeviceWord {
    book: f64,
    word: String,
    at: f64,
    #[serde(default)]
    before: String,
    #[serde(default)]
    after: String,
}

#[derive(Deserialize)]
struct DeviceFinished {
    book: f64,
    #[serde(default)]
    date: Option<String>,
}

#[derive(Deserialize)]
struct DeviceRating {
    book: f64,
    rating: f64,
    #[serde(default)]
    initial: bool,
}

fn dated(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

pub fn device_reading(state: &AppState, user: i64, sent: DeviceReading) -> R<Option<Value>> {
    if sent.finished.len() > MAX_FINISHED {
        return Err(format!("At most {MAX_FINISHED} finished books at a time"));
    }
    if sent.ratings.len() > MAX_FINISHED {
        return Err(format!("At most {MAX_FINISHED} ratings at a time"));
    }
    if sent.words.len() > MAX_FINISHED {
        return Err(format!("At most {MAX_FINISHED} words at a time"));
    }
    let open = state.current()?;
    if let Some(goals) = &sent.goals
        && (!sent.initial || open.reading.goals(user).map_err(e)?.is_empty())
    {
        save(&open, user, goals, true)?;
    }
    let (y, m, d) = civil(now().div_euclid(DAY));
    let today = format!("{y:04}-{m:02}-{d:02}");
    let mut marked = 0;
    for done in sent.finished {
        let id = done.book as BookId;
        if id <= 0 || !open.library.has_book(id).map_err(e)? {
            continue;
        }
        let date = done
            .date
            .filter(|date| dated(date) && *date <= today)
            .unwrap_or_else(|| today.clone());
        if open.reading.finish(user, id, &date).map_err(e)? {
            marked += 1;
        }
    }
    let mut rated = 0;
    for given in sent.ratings {
        let (id, rating) = (given.book as BookId, given.rating as u8);
        if id <= 0 || !(1..=10).contains(&rating) || !open.library.has_book(id).map_err(e)? {
            continue;
        }
        if open
            .reading
            .rate(user, id, rating, given.initial)
            .map_err(e)?
        {
            rated += 1;
        }
    }
    let mut words = 0;
    for looked in sent.words {
        let id = looked.book as BookId;
        if !is_word(&looked.word) || id <= 0 || !open.library.has_book(id).map_err(e)? {
            continue;
        }
        let at = (looked.at.clamp(0.0, now() as f64) as i64) * 1000;
        let word = Word {
            word: looked.word.trim().to_string(),
            book: Some(id),
            before: around(&looked.before, true),
            after: around(&looked.after, false),
            looked: at,
            streak: 0,
            due: at,
            updated: at,
            gone: false,
        };
        if open.reading.sync_word(user, &word).map_err(e)? {
            words += 1;
        }
    }
    let goals = current(&open.reading.goals(user).map_err(e)?);
    Ok(Some(
        json!({ "goals": goals, "finished": marked, "rated": rated, "words": words }),
    ))
}

fn met(history: &[Goal], day: &DayRead, offset: i64) -> Option<bool> {
    let end = (day.day + 1) * DAY - offset - 1;
    let seconds = in_force(history, "seconds_day", end);
    let pages = in_force(history, "pages_day", end);
    (seconds > 0 || pages > 0).then(|| day.seconds >= seconds && day.pages >= pages)
}

fn by_device(state: &AppState, open: &OpenLibrary, user: i64, offset: i64) -> R<Vec<Value>> {
    let names = crate::sync::names(state, open, user)?;
    let mut named: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
    for target in open.reading.reading_targets(user).map_err(e)? {
        named
            .entry(names.get(&target).cloned())
            .or_default()
            .push(target);
    }
    let today = (now() + offset).div_euclid(DAY);
    let since = (today + 1 - RECENT_DAYS) * DAY - offset;
    let mut found = Vec::new();
    for (name, targets) in named {
        let read = open
            .reading
            .device_read(user, &targets, since, offset)
            .map_err(e)?;
        found.push((
            read.seconds,
            json!({
                "device": name, "seconds": read.seconds, "pages": read.pages,
                "recent": read.recent, "last": read.last,
            }),
        ));
    }
    found.sort_by_key(|(seconds, _)| -seconds);
    Ok(found.into_iter().map(|(_, device)| device).collect())
}

pub fn reading_stats(state: &AppState, user: i64, offset: i64) -> R<Value> {
    let open = state.current()?;
    let offset = offset.clamp(-MAX_OFFSET, MAX_OFFSET) * 60;
    let days = open.reading.days_read(user, offset).map_err(e)?;
    let history = open.reading.goals(user).map_err(e)?;
    let finished = open.reading.finished(user).map_err(e)?;
    let today = (now() + offset).div_euclid(DAY);
    let (year, month, _) = civil(today);
    let monday = today - (today + 3).rem_euclid(7);

    let (mut longest, mut run, mut last) = (0, 0, i64::MIN);
    let (mut goal_run, mut goal_last) = (0, i64::MIN);
    let mut years: BTreeMap<i64, [i64; 4]> = BTreeMap::new();
    let mut months: HashMap<(i64, i64), [i64; 3]> = HashMap::new();
    let (mut now_seconds, mut now_pages) = (0, 0);
    let (mut week_days, mut week_seconds, mut month_seconds, mut year_seconds) = (0, 0, 0, 0);
    let mut listed = Vec::new();
    for d in &days {
        run = if d.day == last + 1 { run + 1 } else { 1 };
        longest = longest.max(run);
        last = d.day;
        let reached = met(&history, d, offset);
        if reached == Some(true) {
            goal_run = if d.day == goal_last + 1 {
                goal_run + 1
            } else {
                1
            };
            goal_last = d.day;
        }
        let (y, m, _) = civil(d.day);
        let total = years.entry(y).or_default();
        total[0] += d.seconds;
        total[1] += d.pages;
        total[2] += 1;
        let total = months.entry((y, m)).or_default();
        total[0] += d.seconds;
        total[1] += d.pages;
        total[2] += 1;
        if d.day == today {
            (now_seconds, now_pages) = (d.seconds, d.pages);
        }
        if (monday..=today).contains(&d.day) {
            week_days += 1;
            week_seconds += d.seconds;
        }
        if (y, m) == (year, month) {
            month_seconds += d.seconds;
        }
        if y == year {
            year_seconds += d.seconds;
        }
        listed.push(json!({
            "day": d.day, "date": d.date, "seconds": d.seconds, "pages": d.pages, "met": reached,
        }));
    }
    let streak = if last >= today - 1 { run } else { 0 };
    let goal_streak = if goal_last >= today - 1 { goal_run } else { 0 };

    let mut year_books = 0;
    for (_, date) in &finished {
        let y: i64 = date.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
        years.entry(y).or_default()[3] += 1;
        if y == year {
            year_books += 1;
        }
    }

    let top = open.reading.books_read(user, TOP_BOOKS).map_err(e)?;
    let mut titles: HashMap<BookId, (String, Vec<String>)> = HashMap::new();
    if !top.is_empty() || !finished.is_empty() {
        for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
            titles.insert(book.id, (book.title, book.authors));
        }
        if finished.iter().any(|(id, _)| *id < 0) {
            for row in open.audio.list(user).map_err(e)?.iter() {
                titles.insert(-row.id, (row.title.clone(), row.authors.clone()));
            }
        }
    }
    let recent: Vec<Value> = (0..12)
        .rev()
        .map(|back| {
            let index = year * 12 + month - 1 - back;
            let (y, m) = (index.div_euclid(12), index.rem_euclid(12) + 1);
            let [seconds, pages, read] = months.get(&(y, m)).copied().unwrap_or_default();
            json!({ "month": format!("{y:04}-{m:02}"), "seconds": seconds, "pages": pages, "days": read })
        })
        .collect();

    Ok(json!({
        "seconds": days.iter().map(|d| d.seconds).sum::<i64>(),
        "pages": days.iter().map(|d| d.pages).sum::<i64>(),
        "streak": streak,
        "longestStreak": longest,
        "goalStreak": goal_streak,
        "today": today,
        "days": listed,
        "goals": current(&history),
        "progress": {
            "today": { "seconds": now_seconds, "pages": now_pages },
            "week": { "days": week_days, "seconds": week_seconds },
            "month": { "seconds": month_seconds },
            "year": { "seconds": year_seconds, "books": year_books },
        },
        "months": recent,
        "devices": by_device(state, &open, user, offset)?,
        "years": years
            .iter()
            .rev()
            .map(|(y, [seconds, pages, read, books])| {
                json!({ "year": y, "seconds": seconds, "pages": pages, "days": read, "books": books })
            })
            .collect::<Vec<_>>(),
        "finished": finished
            .iter()
            .take(FINISHED_SHOWN)
            .map(|(id, date)| {
                let known = titles.get(id);
                json!({
                    "bookId": id,
                    "title": known.map(|k| &k.0),
                    "authors": known.map(|k| &k.1),
                    "date": date,
                })
            })
            .collect::<Vec<_>>(),
        "books": top
            .iter()
            .filter_map(|(id, seconds, pages)| {
                Some(json!({ "bookId": id, "title": titles.get(id)?.0, "seconds": seconds, "pages": pages }))
            })
            .collect::<Vec<_>>(),
    }))
}
