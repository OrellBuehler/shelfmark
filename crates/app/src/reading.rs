use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use shelfmark_model::*;
use shelfmark_reading::{DayRead, Goal, Word};

use crate::openapi::later;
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

type Goals = BTreeMap<&'static str, i64>;

#[derive(Deserialize, JsonSchema)]
pub struct SentGoals(#[schemars(with = "BTreeMap<String, i64>")] Map<String, Value>);

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(transform = later(["listened", "audiobooks"]))]
pub struct ReadingStats {
    seconds: i64,
    pages: i64,
    listened: i64,
    streak: i64,
    longest_streak: i64,
    goal_streak: i64,
    today: i64,
    days: Vec<DayStats>,
    goals: Goals,
    progress: GoalProgress,
    months: Vec<MonthStats>,
    devices: Vec<DeviceStats>,
    years: Vec<YearStats>,
    finished: Vec<FinishedBook>,
    books: Vec<BookStats>,
    audiobooks: Vec<AudiobookStats>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(transform = later(["listened"]))]
struct DayStats {
    day: i64,
    date: String,
    seconds: i64,
    pages: i64,
    listened: i64,
    met: Option<bool>,
}

#[derive(Serialize, JsonSchema)]
struct GoalProgress {
    today: Achieved,
    week: Achieved,
    month: Achieved,
    year: Achieved,
}

#[derive(Default, Serialize, JsonSchema)]
struct Achieved {
    seconds: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pages: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    days: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    books: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(transform = later(["listened"]))]
struct MonthStats {
    month: String,
    seconds: i64,
    pages: i64,
    listened: i64,
    days: i64,
}

#[derive(Serialize, JsonSchema)]
struct DeviceStats {
    device: Option<String>,
    seconds: i64,
    pages: i64,
    recent: i64,
    last: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(transform = later(["listened"]))]
struct YearStats {
    year: i64,
    seconds: i64,
    pages: i64,
    listened: i64,
    days: i64,
    books: i64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct FinishedBook {
    book_id: BookId,
    title: Option<String>,
    authors: Option<Vec<String>>,
    date: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct BookStats {
    book_id: BookId,
    title: String,
    seconds: i64,
    pages: i64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct AudiobookStats {
    audiobook_id: AudiobookId,
    title: String,
    listened: i64,
}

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

fn current(history: &[Goal]) -> Goals {
    GOALS
        .iter()
        .map(|(name, kind, _)| {
            let value = history
                .iter()
                .rev()
                .find(|g| g.kind == *kind)
                .map_or(0, |g| g.value);
            (*name, value)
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

pub fn set_reading_goals(state: &AppState, user: i64, goals: SentGoals) -> R<Goals> {
    let open = state.current()?;
    save(&open, user, &goals.0, false)?;
    Ok(current(&open.reading.goals(user).map_err(e)?))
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
    (seconds > 0 || pages > 0).then(|| day.seconds + day.listened >= seconds && day.pages >= pages)
}

fn by_device(state: &AppState, open: &OpenLibrary, user: i64, offset: i64) -> R<Vec<DeviceStats>> {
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
        found.push(DeviceStats {
            device: name,
            seconds: read.seconds,
            pages: read.pages,
            recent: read.recent,
            last: read.last,
        });
    }
    found.sort_by_key(|device| -device.seconds);
    Ok(found)
}

pub fn reading_stats(state: &AppState, user: i64, offset: i64) -> R<ReadingStats> {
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
    let mut years: BTreeMap<i64, [i64; 5]> = BTreeMap::new();
    let mut months: HashMap<(i64, i64), [i64; 4]> = HashMap::new();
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
        total[2] += d.listened;
        total[3] += 1;
        let total = months.entry((y, m)).or_default();
        total[0] += d.seconds;
        total[1] += d.pages;
        total[2] += d.listened;
        total[3] += 1;
        if d.day == today {
            (now_seconds, now_pages) = (d.seconds + d.listened, d.pages);
        }
        if (monday..=today).contains(&d.day) {
            week_days += 1;
            week_seconds += d.seconds + d.listened;
        }
        if (y, m) == (year, month) {
            month_seconds += d.seconds + d.listened;
        }
        if y == year {
            year_seconds += d.seconds + d.listened;
        }
        listed.push(DayStats {
            day: d.day,
            date: d.date.clone(),
            seconds: d.seconds,
            pages: d.pages,
            listened: d.listened,
            met: reached,
        });
    }
    let streak = if last >= today - 1 { run } else { 0 };
    let goal_streak = if goal_last >= today - 1 { goal_run } else { 0 };

    let mut year_books = 0;
    for (_, date) in &finished {
        let y: i64 = date.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
        years.entry(y).or_default()[4] += 1;
        if y == year {
            year_books += 1;
        }
    }

    let top = open.reading.books_read(user, TOP_BOOKS).map_err(e)?;
    let heard = open.reading.books_heard(user, TOP_BOOKS).map_err(e)?;
    let mut titles: HashMap<BookId, (String, Vec<String>)> = HashMap::new();
    if !top.is_empty() || !finished.is_empty() {
        for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
            titles.insert(book.id, (book.title, book.authors));
        }
    }
    if !heard.is_empty() || finished.iter().any(|(id, _)| *id < 0) {
        for row in open.audio.list(user).map_err(e)?.iter() {
            titles.insert(-row.id, (row.title.clone(), row.authors.clone()));
        }
    }
    let months = (0..12)
        .rev()
        .map(|back| {
            let index = year * 12 + month - 1 - back;
            let (y, m) = (index.div_euclid(12), index.rem_euclid(12) + 1);
            let [seconds, pages, listened, days] = months.get(&(y, m)).copied().unwrap_or_default();
            MonthStats {
                month: format!("{y:04}-{m:02}"),
                seconds,
                pages,
                listened,
                days,
            }
        })
        .collect();

    Ok(ReadingStats {
        seconds: days.iter().map(|d| d.seconds).sum(),
        pages: days.iter().map(|d| d.pages).sum(),
        listened: days.iter().map(|d| d.listened).sum(),
        streak,
        longest_streak: longest,
        goal_streak,
        today,
        days: listed,
        goals: current(&history),
        progress: GoalProgress {
            today: Achieved {
                seconds: now_seconds,
                pages: Some(now_pages),
                ..Achieved::default()
            },
            week: Achieved {
                seconds: week_seconds,
                days: Some(week_days),
                ..Achieved::default()
            },
            month: Achieved {
                seconds: month_seconds,
                ..Achieved::default()
            },
            year: Achieved {
                seconds: year_seconds,
                books: Some(year_books),
                ..Achieved::default()
            },
        },
        months,
        devices: by_device(state, &open, user, offset)?,
        years: years
            .into_iter()
            .rev()
            .map(
                |(year, [seconds, pages, listened, days, books])| YearStats {
                    year,
                    seconds,
                    pages,
                    listened,
                    days,
                    books,
                },
            )
            .collect(),
        finished: finished
            .into_iter()
            .take(FINISHED_SHOWN)
            .map(|(book_id, date)| {
                let known = titles.get(&book_id).cloned();
                let (title, authors) = known.unzip();
                FinishedBook {
                    book_id,
                    title,
                    authors,
                    date,
                }
            })
            .collect(),
        books: top
            .into_iter()
            .filter_map(|(book_id, seconds, pages)| {
                Some(BookStats {
                    book_id,
                    title: titles.get(&book_id)?.0.clone(),
                    seconds,
                    pages,
                })
            })
            .collect(),
        audiobooks: heard
            .into_iter()
            .filter_map(|(audiobook_id, listened)| {
                Some(AudiobookStats {
                    audiobook_id,
                    title: titles.get(&-audiobook_id)?.0.clone(),
                    listened,
                })
            })
            .collect(),
    })
}
