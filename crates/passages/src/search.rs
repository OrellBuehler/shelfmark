use std::collections::{HashMap, HashSet};
use std::ops::Range;

use rusqlite::{Connection, params};

use crate::cut::ink;
use crate::index::{lock, unpack};
use crate::words::{Word, words};
use crate::{Index, Result};

const TYPED: usize = 3;
const WIDEST: usize = 240;
const BEFORE: usize = 100;
const AFTER: usize = 180;
const LEAD: usize = 40;
const SPREAD: f64 = 0.7;
const RANKED: usize = 200;
const RARE: usize = 8;
const NEAR: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub book: i64,
    pub format: String,
    pub href: String,
    pub media_type: String,
    pub chapter: Option<String>,
    pub before: String,
    pub text: String,
    pub after: String,
    pub lead: String,
    pub progression: f64,
    pub total: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub closest: bool,
    pub more: bool,
}

struct Row {
    id: i64,
    section: i64,
    place: Range<usize>,
    ink: usize,
    hit: Hit,
    start: f64,
    span: f64,
    all: usize,
}

struct Near {
    weight: f64,
    score: f64,
    at: Range<usize>,
}

struct Asked {
    words: Vec<String>,
    typing: bool,
}

struct Query<'c> {
    conn: &'c Connection,
    texts: HashMap<i64, String>,
}

impl Asked {
    fn is(&self, index: usize, word: &Word) -> bool {
        match self.typing && index + 1 == self.words.len() {
            true => word.text.starts_with(&self.words[index]),
            false => word.text == self.words[index],
        }
    }

    fn phrase(&self) -> String {
        let star = if self.typing { "*" } else { "" };
        format!("\"{}\"{star}", self.words.join(" "))
    }

    fn some(&self, indexes: &[usize], with: &str) -> String {
        let last = self.words.len() - 1;
        let each = indexes.iter().map(|&index| {
            let star = if self.typing && index == last { "*" } else { "" };
            format!("\"{}\"{star}", self.words[index])
        });
        each.collect::<Vec<_>>().join(with)
    }

    fn different(&self) -> Vec<usize> {
        let mut seen = HashSet::new();
        let last = self.words.len() - 1;
        let fresh = |&index: &usize| self.typing && index == last || seen.insert(&self.words[index]);
        (0..self.words.len()).filter(fresh).collect()
    }

    fn in_order(&self, there: &[Word]) -> Option<Range<usize>> {
        let long = self.words.len();
        let mut runs = there.windows(long);
        let run = runs.find(|run| run.iter().enumerate().all(|(at, word)| self.is(at, word)))?;
        Some(run[0].at.start..run[long - 1].at.end)
    }

    fn together(&self, there: &[Word], weights: &[(usize, f64)]) -> Option<Near> {
        let which = |word: &Word| weights.iter().position(|(index, _)| self.is(*index, word));
        let marks: Vec<(usize, &Range<usize>)> = there
            .iter()
            .filter_map(|word| Some((which(word)?, &word.at)))
            .collect();
        let mut best: Option<Near> = None;
        for (from, (_, first)) in marks.iter().enumerate() {
            let mut seen = vec![false; weights.len()];
            let mut weight = 0.0;
            for (which, at) in &marks[from..] {
                let long = at.end - first.start;
                if long > WIDEST {
                    break;
                }
                if std::mem::replace(&mut seen[*which], true) {
                    continue;
                }
                weight += weights[*which].1;
                let score = weight * (1.0 - SPREAD * long as f64 / WIDEST as f64);
                if best.as_ref().is_none_or(|best| score > best.score) {
                    let at = first.start..at.end;
                    best = Some(Near { weight, score, at });
                }
            }
        }
        best
    }
}

fn spaced(text: &str) -> String {
    text.replace('\n', " ")
}

fn before(text: &str) -> String {
    let text = text.rsplit('\n').next().unwrap_or(text);
    let from = text.ceil_char_boundary(text.len().saturating_sub(BEFORE));
    let near = &text[from..];
    let ends = [". ", "! ", "? ", "” "].iter();
    let sentence = ends.filter_map(|end| near.find(end).map(|at| at + end.len()));
    let word = near.find(' ').map_or(0, |at| at + 1);
    match sentence.min() {
        _ if from == 0 => near.to_string(),
        Some(at) => near[at..].to_string(),
        None => format!("…{}", &near[word..]),
    }
}

fn after(text: &str) -> String {
    let to = text.floor_char_boundary(AFTER);
    match to == text.len() {
        true => spaced(text),
        false => {
            let word = text[..to].rfind([' ', '\n']).unwrap_or(to);
            format!("{}…", spaced(&text[..word]))
        }
    }
}

impl Query<'_> {
    fn rows(&self, query: &str, limit: usize) -> Result<Vec<Row>> {
        let mut rows = self.conn.prepare_cached(
            "SELECT p.id, p.section, p.start, p.end, p.ink, p.chapter,
                    s.book, s.href, s.media_type, s.ink, s.start, s.span, b.format
             FROM (SELECT rowid AS id, rank FROM words WHERE words MATCH ?1
                   ORDER BY rank LIMIT ?2) AS w
             JOIN passages AS p ON p.id = w.id
             JOIN sections AS s ON s.id = p.section
             JOIN books AS b ON b.id = s.book
             ORDER BY w.rank, p.id",
        )?;
        let number = |row: &rusqlite::Row, at: usize| row.get::<_, i64>(at).map(|n| n as usize);
        let rows = rows.query_map(params![query, limit as i64], |row| {
            Ok(Row {
                id: row.get(0)?,
                section: row.get(1)?,
                place: number(row, 2)?..number(row, 3)?,
                ink: number(row, 4)?,
                all: number(row, 9)?,
                start: row.get(10)?,
                span: row.get(11)?,
                hit: Hit {
                    book: row.get(6)?,
                    format: row.get(12)?,
                    href: row.get(7)?,
                    media_type: row.get(8)?,
                    chapter: row.get(5)?,
                    before: String::new(),
                    text: String::new(),
                    after: String::new(),
                    lead: String::new(),
                    progression: 0.0,
                    total: 0.0,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn text(&mut self, row: &Row) -> Result<&str> {
        if !self.texts.contains_key(&row.section) {
            let bytes: Vec<u8> = self
                .conn
                .prepare_cached("SELECT text FROM sections WHERE id = ?1")?
                .query_row([row.section], |found| found.get(0))?;
            self.texts.insert(row.section, unpack(&bytes)?);
        }
        let text = &self.texts[&row.section];
        Ok(text.get(row.place.clone()).unwrap_or(""))
    }

    fn hit(&mut self, mut row: Row, at: Range<usize>) -> Result<Hit> {
        let text = self.text(&row)?;
        let (head, tail) = (&text[..at.start], &text[at.end..]);
        let lead = head.ceil_char_boundary(head.len().saturating_sub(LEAD));
        let hit = Hit {
            before: before(head),
            text: spaced(&text[at.clone()]),
            after: after(tail),
            lead: spaced(&head[lead..]),
            ..row.hit.clone()
        };
        let place = (row.ink + ink(head)) as f64 / row.all.max(1) as f64;
        row.hit = hit;
        row.hit.progression = if row.span > 0.0 { place } else { 0.0 };
        row.hit.total = row.start + place * row.span;
        Ok(row.hit)
    }

    fn in_order(&mut self, asked: &Asked, limit: usize) -> Result<(Vec<Hit>, HashSet<i64>)> {
        let mut hits = Vec::new();
        let mut seen = HashSet::new();
        for row in self.rows(&asked.phrase(), limit)? {
            let there = words(self.text(&row)?);
            if let Some(at) = asked.in_order(&there) {
                seen.insert(row.id);
                hits.push(self.hit(row, at)?);
            }
        }
        Ok((hits, seen))
    }

    fn together(
        &mut self,
        asked: &Asked,
        query: &str,
        weights: &[(usize, f64)],
        seen: &HashSet<i64>,
    ) -> Result<Vec<(f64, Hit)>> {
        let mut found = Vec::new();
        for row in self.rows(query, RANKED)? {
            if seen.contains(&row.id) {
                continue;
            }
            let there = words(self.text(&row)?);
            if let Some(near) = asked.together(&there, weights) {
                found.push((near, row));
            }
        }
        found.sort_by(|(a, _), (b, _)| b.score.total_cmp(&a.score));
        let found = found.into_iter();
        found
            .map(|(near, row)| Ok((near.weight, self.hit(row, near.at)?)))
            .collect()
    }

    fn passages_with(&self, asked: &Asked, index: usize) -> Result<i64> {
        let word = &asked.words[index];
        let to = match asked.typing && index + 1 == asked.words.len() {
            true => format!("{word}\u{10ffff}"),
            false => word.clone(),
        };
        let mut terms = self.conn.prepare_cached(
            "SELECT coalesce(sum(doc), 0) FROM terms WHERE term >= ?1 AND term <= ?2",
        )?;
        Ok(terms.query_row([word, &to], |row| row.get(0))?)
    }

    fn closest(&mut self, asked: &Asked) -> Result<Vec<Hit>> {
        let all: i64 = self
            .conn
            .query_row("SELECT coalesce(max(id), 0) FROM passages", [], |row| {
                row.get(0)
            })?;
        let mut known = Vec::new();
        let mut unknown = 0.0;
        for index in asked.different() {
            match self.passages_with(asked, index)? {
                0 => unknown += (1.0 + all as f64).ln() / 2.0,
                count => known.push((count, index)),
            }
        }
        known.sort();
        let rare = known.iter().enumerate();
        let rare = rare.filter(|(at, (count, _))| *at < 2 || *at < RARE && count * 10 < all);
        let rare: Vec<usize> = rare.map(|(_, (_, index))| *index).collect();
        if rare.is_empty() {
            return Ok(Vec::new());
        }
        let weigh = |count: i64| (1.0 + all as f64 / count as f64).ln();
        let weights = known.iter().map(|(count, index)| (*index, weigh(*count)));
        let weights: Vec<_> = weights.collect();
        let half = weights.iter().fold(unknown, |sum, (_, weight)| sum + weight) / 2.0;
        let query = asked.some(&rare, " OR ");
        let found = self.together(asked, &query, &weights, &HashSet::new())?;
        let found = found.into_iter().filter(|(weight, _)| *weight >= half);
        Ok(found.take(NEAR).map(|(_, hit)| hit).collect())
    }
}

impl Index {
    pub fn search(&self, query: &str, limit: usize) -> Result<Found> {
        let mut asked = Asked {
            words: words(query).into_iter().map(|word| word.text).collect(),
            typing: false,
        };
        let Some(last) = asked.words.last() else {
            return Ok(Found::default());
        };
        let typing = query.ends_with(char::is_alphanumeric);
        let short = last.chars().count() < TYPED;
        asked.typing = typing && !short;
        let conn = lock(&self.read);
        let mut query = Query {
            conn: &conn,
            texts: HashMap::new(),
        };
        let mut found = query.all(&asked, limit)?;
        if found.hits.is_empty() && typing && short && asked.words.len() > 1 {
            let words = asked.words[..asked.words.len() - 1].to_vec();
            let typing = false;
            found = query.all(&Asked { words, typing }, limit)?;
        }
        if found.hits.is_empty() {
            found.hits = query.closest(&asked)?;
            found.closest = !found.hits.is_empty();
        }
        Ok(found)
    }
}

impl Query<'_> {
    fn all(&mut self, asked: &Asked, limit: usize) -> Result<Found> {
        let (mut hits, seen) = self.in_order(asked, limit + 1)?;
        if hits.len() <= limit && asked.words.len() > 1 {
            let indexes = asked.different();
            let weights: Vec<_> = indexes.iter().map(|index| (*index, 1.0)).collect();
            let query = asked.some(&indexes, " AND ");
            let more = self.together(asked, &query, &weights, &seen)?;
            hits.extend(more.into_iter().map(|(_, hit)| hit));
        }
        let more = hits.len() > limit;
        hits.truncate(limit);
        Ok(Found {
            hits,
            closest: false,
            more,
        })
    }
}
