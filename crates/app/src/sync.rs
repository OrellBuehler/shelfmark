use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shelfmark_convert::{Places, Spot};
use shelfmark_model::*;
use shelfmark_reading::{Changes, ListenSession, ReadAt, Session, Word};

use crate::kindle;
use crate::library::status_id;
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const MAX_ENTRIES: usize = 1000;
const MAX_POSITION: usize = 2000;
const MAX_TEXT: usize = 20_000;
const MAX_ID: usize = 64;
const MAX_NAME: usize = 60;
const MAX_AGE: i64 = 10 * 365 * 86_400_000;
const MAX_SECONDS: i64 = 86_400;
const MAX_LISTENED: f64 = 30.0 * 86_400.0;
const AUDIO: &str = "AUDIO";
const PAGE_CHARACTERS: usize = 1500;
const PAGE_SECONDS: i64 = 5;
const PAGE_EDGE: f64 = 1e-6;
const MAX_RATING: u8 = 10;
const MAX_WORD: usize = 100;
const MAX_AROUND: usize = 500;
const MAX_STREAK: i64 = 1000;
pub(crate) const PAGED: &[&str] = &["PDF", "CBZ", "CBR", "CB7", "DJVU"];
const MAX_PAGES: i64 = 100_000;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Sync {
    device: Reader,
    sent_at: i64,
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default = "yes")]
    pull: bool,
    #[serde(default)]
    positions: Vec<SentPosition>,
    #[serde(default)]
    spans: Vec<SentSpan>,
    #[serde(default)]
    annotations: Vec<SentAnnotation>,
    #[serde(default)]
    statuses: Vec<SentStatus>,
    #[serde(default)]
    words: Vec<SentWord>,
    #[serde(default)]
    books: Vec<BookId>,
    #[serde(default)]
    audio: bool,
    #[serde(default)]
    listened: Vec<SentListening>,
}

#[derive(Deserialize, JsonSchema)]
struct Reader {
    id: String,
    name: String,
}

#[derive(Deserialize, JsonSchema)]
struct SentPosition {
    book: BookId,
    format: String,
    at: i64,
    fraction: f64,
    #[serde(default)]
    cfi: Option<String>,
    #[serde(default)]
    locator: Option<Locator>,
    #[serde(default)]
    page: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct Locator {
    href: String,
    #[serde(default)]
    locations: Locations,
    #[serde(default)]
    text: Around,
}

#[derive(Default, Deserialize, JsonSchema)]
struct Locations {
    #[serde(default)]
    progression: Option<f64>,
}

#[derive(Default, Deserialize, JsonSchema)]
struct Around {
    #[serde(default)]
    highlight: Option<String>,
    #[serde(default)]
    after: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct SentSpan {
    id: String,
    book: BookId,
    start: i64,
    seconds: f64,
    from: f64,
    to: f64,
    #[serde(default)]
    pages: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
struct SentAnnotation {
    id: String,
    book: BookId,
    updated: i64,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    kind: AnnotationKind,
    #[serde(default)]
    cfi: Option<String>,
    #[serde(default)]
    locator: Option<Locator>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    chapter: Option<String>,
    #[serde(default)]
    created: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct SentStatus {
    book: BookId,
    status: Option<ReadStatus>,
    #[serde(default)]
    rating: Option<u8>,
    at: i64,
}

#[derive(Deserialize, JsonSchema)]
struct SentWord {
    word: String,
    #[serde(default)]
    book: Option<BookId>,
    #[serde(default)]
    before: String,
    #[serde(default)]
    after: String,
    #[serde(default)]
    looked: i64,
    #[serde(default)]
    streak: i64,
    #[serde(default)]
    due: i64,
    updated: i64,
    #[serde(default)]
    deleted: bool,
}

#[derive(Deserialize, JsonSchema)]
struct SentListening {
    id: String,
    audiobook: AudiobookId,
    start: i64,
    at: i64,
    #[serde(default)]
    seconds: f64,
    position: f64,
    fraction: f64,
}

pub(crate) fn is_word(word: &str) -> bool {
    !word.trim().is_empty() && word.chars().count() <= MAX_WORD
}

pub(crate) fn around(text: &str, before: bool) -> String {
    let skip = text.chars().count().saturating_sub(MAX_AROUND);
    if before {
        text.chars().skip(skip).collect()
    } else {
        text.chars().take(MAX_AROUND).collect()
    }
}

fn yes() -> bool {
    true
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn reader_target(id: &str) -> String {
    format!("reader:{id}")
}

pub(crate) fn is_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub(crate) fn is_cfi(cfi: &str) -> bool {
    cfi.starts_with("epubcfi(") && cfi.ends_with(')') && cfi.len() <= MAX_POSITION
}

pub(crate) fn page_cfi(page: i64) -> String {
    format!("epubcfi(/6/{})", 2 * page)
}

fn cfi_page(cfi: &str) -> Option<i64> {
    let rest = cfi.strip_prefix("epubcfi(/6/")?;
    let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse::<i64>().ok().map(|step| step / 2)
}

pub(crate) struct Books<'a> {
    open: &'a OpenLibrary,
    formats: HashMap<BookId, Vec<String>>,
    places: Option<(BookId, Option<Places>)>,
}

impl<'a> Books<'a> {
    pub(crate) fn new(open: &'a OpenLibrary) -> Self {
        Books {
            open,
            formats: HashMap::new(),
            places: None,
        }
    }

    fn formats(&mut self, book: BookId) -> R<&[String]> {
        if !self.formats.contains_key(&book) {
            let found = if book > 0 && self.open.library.has_book(book).map_err(e)? {
                self.open.library.get_book(book).map_err(e)?.summary.formats
            } else {
                Vec::new()
            };
            self.formats.insert(book, found);
        }
        Ok(&self.formats[&book])
    }

    fn known(&mut self, book: BookId) -> R<bool> {
        Ok(book > 0 && self.open.library.has_book(book).map_err(e)?)
    }

    pub(crate) fn places(&mut self, book: BookId) -> Option<&mut Places> {
        if self.places.as_ref().is_none_or(|(id, _)| *id != book) {
            let path = self.open.library.format_path(book, "EPUB").ok();
            let places = path.and_then(|path| Places::open(&path).ok());
            self.places = Some((book, places));
        }
        self.places.as_mut()?.1.as_mut()
    }

    fn find(&mut self, book: BookId, at: &Locator) -> Option<Spot> {
        let text = at.text.highlight.as_ref().or(at.text.after.as_ref());
        let text = text.map_or("", String::as_str);
        let progression = at.locations.progression.unwrap_or(0.0);
        self.places(book)?.find_locator(&at.href, progression, text)
    }

    fn range(&mut self, book: BookId, at: &Locator) -> Option<String> {
        let spot = self.find(book, at)?;
        let text = at.text.highlight.as_deref().unwrap_or("");
        let range = self.places(book)?.range(&spot, text);
        Some(range.unwrap_or(spot.cfi))
    }

    fn pages(&mut self, user: i64, book: BookId, sent: Option<i64>) -> R<i64> {
        if let Some(pages) = sent.filter(|pages| (1..=MAX_PAGES).contains(pages)) {
            return Ok(pages);
        }
        if let Some(pages) = self.open.reading.total_pages(user, book).map_err(e)? {
            return Ok(pages);
        }
        let characters = self.places(book).map_or(0, Places::characters);
        Ok(characters.div_ceil(PAGE_CHARACTERS).max(1) as i64)
    }
}

fn position_of(
    books: &mut Books,
    sent: &SentPosition,
) -> R<Result<(String, Option<String>), &'static str>> {
    let formats = books.formats(sent.book)?;
    if formats.is_empty() {
        return Ok(Err("no such book"));
    }
    let Some(format) = formats
        .iter()
        .find(|f| f.eq_ignore_ascii_case(&sent.format))
    else {
        return Ok(Err("the book has no such format"));
    };
    let format = format.to_ascii_uppercase();
    if !sent.fraction.is_finite() {
        return Ok(Err("the fraction is not a number"));
    }
    if let Some(cfi) = &sent.cfi {
        return Ok(if is_cfi(cfi) {
            Ok((format, Some(cfi.clone())))
        } else {
            Err("the cfi is not valid")
        });
    }
    let position = match (&sent.locator, sent.page) {
        (Some(at), _) if format == "EPUB" => books.find(sent.book, at).map(|spot| spot.cfi),
        (_, Some(page)) if (1..=MAX_PAGES).contains(&page) => Some(page_cfi(page)),
        _ => None,
    };
    Ok(Ok((format, position)))
}

fn sessions(span: &SentSpan, pages: i64, start: i64) -> Vec<Session> {
    let seconds = span.seconds as i64;
    let (from, to) = (span.from.min(span.to), span.from.max(span.to));
    let last = ((to * pages as f64 - PAGE_EDGE).ceil() as i64).clamp(1, pages);
    let first = ((from * pages as f64 + PAGE_EDGE).floor() as i64 + 1).clamp(1, last);
    let count = (last - first + 1).min((seconds / PAGE_SECONDS).max(1));
    (0..count)
        .map(|n| {
            let (begin, end) = (seconds * n / count, seconds * (n + 1) / count);
            Session {
                book_id: span.book,
                page: last - count + 1 + n,
                start: start / 1000 + begin,
                duration: end - begin,
                total_pages: pages,
            }
        })
        .collect()
}

fn locator(spot: &Spot, fraction: Option<f64>, text: &str) -> Value {
    json!({
        "href": spot.href,
        "type": spot.media_type,
        "locations": { "progression": spot.progression, "totalProgression": fraction },
        "text": { "before": spot.before, "highlight": text },
    })
}

fn told(books: &mut Books, names: &HashMap<String, String>, read: &ReadAt) -> R<Value> {
    let on_device = read.format == "KOREADER";
    let position = read.position.as_deref();
    let page = position
        .filter(|_| on_device || PAGED.contains(&read.format.as_str()))
        .and_then(|p| p.parse().ok().or_else(|| cfi_page(p)));
    let cfi = position.filter(|p| is_cfi(p)).map(str::to_string);
    let cfi = cfi.or_else(|| page.map(page_cfi));
    let paged = books
        .formats(read.book)?
        .iter()
        .map(|f| f.to_ascii_uppercase())
        .find(|f| PAGED.contains(&f.as_str()));
    let format = if on_device {
        page.and(paged)
    } else {
        Some(read.format.clone())
    };
    let spot = match &cfi {
        Some(cfi) if read.format == "EPUB" => books
            .places(read.book)
            .and_then(|places| places.find_cfi(cfi)),
        _ => None,
    };
    Ok(json!({
        "book": read.book,
        "source": read.device,
        "device": names.get(&read.device),
        "format": format,
        "at": read.at,
        "fraction": read.progress,
        "cfi": cfi,
        "locator": spot.map(|spot| locator(&spot, Some(read.progress), &spot.after)),
        "page": page,
    }))
}

pub fn names(state: &AppState, open: &OpenLibrary, user: i64) -> R<HashMap<String, String>> {
    let readers = open.reading.reader_names(user).map_err(e)?;
    let mut names: HashMap<_, _> = readers
        .into_iter()
        .map(|(id, name)| (reader_target(&id), name))
        .collect();
    for device in kindle::owned(state, user).unwrap_or_default() {
        names.insert(kindle::device_target(device.id), device.name);
    }
    Ok(names)
}

pub fn reading_position(state: &AppState, user: i64, id: BookId) -> R<Vec<Value>> {
    let open = state.current()?;
    let names = names(state, &open, user)?;
    let mut books = Books::new(&open);
    let found = open.reading.read_at(user, id).map_err(e)?;
    found
        .iter()
        .map(|read| told(&mut books, &names, read))
        .collect()
}

pub fn sync(state: &AppState, user: i64, sent: Sync) -> R<Value> {
    let open = state.current()?;
    let reading = &open.reading;
    if !is_id(&sent.device.id) {
        return Err(format!(
            "A device id has 1 to {MAX_ID} letters, digits and dashes"
        ));
    }
    let counts = [
        sent.positions.len(),
        sent.spans.len(),
        sent.annotations.len(),
        sent.statuses.len(),
        sent.words.len(),
        sent.books.len(),
        sent.listened.len(),
    ];
    if counts.iter().any(|count| *count > MAX_ENTRIES) {
        return Err(format!("At most {MAX_ENTRIES} entries of a kind at a time"));
    }
    let since = match sent.cursor.as_deref() {
        None | Some("") => 0,
        Some(cursor) => cursor
            .parse()
            .map_err(|_| "The cursor is not one of this server's".to_string())?,
    };
    let name: String = sent.device.name.trim().chars().take(MAX_NAME).collect();
    let name = if name.is_empty() { "Reader" } else { &name };
    reading
        .name_reader(user, &sent.device.id, name)
        .map_err(e)?;

    let now = now();
    let on_time = |at: i64| {
        let ago = sent.sent_at.saturating_sub(at).clamp(0, MAX_AGE);
        now - ago
    };
    let own = reader_target(&sent.device.id);
    let mut books = Books::new(&open);
    let mut refused = Vec::new();

    for position in &sent.positions {
        let (format, found) = match position_of(&mut books, position)? {
            Ok(found) => found,
            Err(reason) => {
                refused
                    .push(json!({ "kind": "position", "book": position.book, "reason": reason }));
                continue;
            }
        };
        let read = ReadAt {
            book: position.book,
            device: own.clone(),
            format,
            position: found,
            progress: position.fraction,
            at: on_time(position.at),
        };
        reading.set_read_at(user, &read).map_err(e)?;
    }

    for span in &sent.spans {
        let reason = if !is_id(&span.id) {
            Some("the id is not valid")
        } else if !(1.0..=MAX_SECONDS as f64).contains(&span.seconds) {
            Some("the time is not valid")
        } else if ![span.from, span.to].iter().all(|f| (0.0..=1.0).contains(f)) {
            Some("the fractions are not between 0 and 1")
        } else if !books.known(span.book)? {
            Some("no such book")
        } else {
            None
        };
        if let Some(reason) = reason {
            refused.push(json!({ "kind": "span", "id": span.id, "reason": reason }));
            continue;
        }
        let pages = books.pages(user, span.book, span.pages)?;
        let read = sessions(span, pages, on_time(span.start));
        reading.add_span(user, &own, &span.id, &read).map_err(e)?;
    }

    let mut taken = HashSet::new();
    for mut a in sent.annotations {
        let at = on_time(a.updated);
        if a.deleted {
            if reading.sync_deletion(user, &a.id, at).map_err(e)? {
                taken.insert(a.id);
            }
            continue;
        }
        let long = [&a.text, &a.note, &a.chapter, &a.color, &a.created]
            .into_iter()
            .flatten()
            .any(|text| text.len() > MAX_TEXT);
        let reason = if !is_id(&a.id) {
            Some("the id is not valid")
        } else if a.cfi.as_deref().is_some_and(|cfi| !is_cfi(cfi)) {
            Some("the cfi is not valid")
        } else if long {
            Some("the text is too long")
        } else if !books.known(a.book)? {
            Some("no such book")
        } else {
            if let (None, Some(at)) = (&a.cfi, &a.locator) {
                a.cfi = books.range(a.book, at);
            }
            let old = |id| {
                reading
                    .annotations(user, a.book)
                    .map(|all| all.iter().any(|o| o.id == id))
            };
            (a.cfi.is_none() && !old(a.id.clone()).map_err(e)?)
                .then_some("no such place in the book")
        };
        if let Some(reason) = reason {
            refused.push(json!({ "kind": "annotation", "id": a.id, "reason": reason }));
            continue;
        }
        let note = Annotation {
            id: a.id,
            book_id: a.book,
            kind: a.kind,
            position: a.cfi.unwrap_or_default(),
            text: a.text,
            note: a.note,
            color: a.color,
            chapter: a.chapter,
            created: a.created.unwrap_or_default(),
            updated: String::new(),
        };
        if reading.sync_annotation(user, &note, at).map_err(e)? {
            taken.insert(note.id);
        }
    }

    let mut set = HashSet::new();
    for mut s in sent.statuses {
        let known = if s.book < 0 {
            open.audio.visible(user, -s.book).map_err(e)?
        } else {
            books.known(s.book)?
        };
        if known {
            s.book = status_id(&open, user, s.book)?;
        }
        if !known {
            refused.push(json!({ "kind": "status", "book": s.book, "reason": "no such book" }));
        } else if s.rating.is_some_and(|r| r > MAX_RATING) {
            refused.push(
                json!({ "kind": "status", "book": s.book, "reason": "the rating is not valid" }),
            );
        } else if reading
            .sync_status(user, s.book, s.status, s.rating, on_time(s.at))
            .map_err(e)?
        {
            set.insert(s.book);
        }
    }

    let mut heard = HashSet::new();
    for l in sent.listened {
        let reason = if !is_id(&l.id) || reading.listen_session_taken(user, &l.id).map_err(e)? {
            Some("the id is not valid")
        } else if !(0.0..=MAX_LISTENED).contains(&l.seconds) {
            Some("the time is not valid")
        } else if !l.position.is_finite() || !(0.0..=1.0).contains(&l.fraction) {
            Some("the position is not valid")
        } else if !open.audio.visible(user, l.audiobook).map_err(e)? {
            Some("no such audiobook")
        } else {
            None
        };
        if let Some(reason) = reason {
            refused.push(json!({ "kind": "listened", "id": l.id, "reason": reason }));
            continue;
        }
        let updated = on_time(l.at);
        let session = ListenSession {
            id: l.id,
            audiobook: l.audiobook,
            client: name.to_string(),
            started: on_time(l.start).min(updated),
            updated,
            seconds: l.seconds,
            position: l.position.max(0.0) / 1000.0,
        };
        reading.save_listen_session(user, &session).map_err(e)?;
        if reading
            .listen(user, l.audiobook, l.position, l.fraction, updated, true)
            .map_err(e)?
        {
            heard.insert(l.audiobook);
        }
    }

    let mut kept = HashSet::new();
    for w in sent.words {
        if !is_word(&w.word) {
            refused
                .push(json!({ "kind": "word", "word": w.word, "reason": "the word is not valid" }));
            continue;
        }
        let updated = on_time(w.updated);
        let book = match w.book {
            Some(book) if books.known(book)? => Some(book),
            _ => None,
        };
        let word = Word {
            word: w.word.trim().to_string(),
            book,
            before: around(&w.before, true),
            after: around(&w.after, false),
            looked: on_time(w.looked).min(updated),
            streak: w.streak.clamp(0, MAX_STREAK),
            due: w.due.saturating_sub(w.updated).clamp(0, MAX_AGE) + updated,
            updated,
            gone: w.deleted,
        };
        if reading.sync_word(user, &word).map_err(e)? {
            kept.insert(word.word);
        }
    }

    let found = if sent.pull {
        reading.changes(user, since).map_err(e)?
    } else {
        Changes {
            cursor: since,
            ..Changes::default()
        }
    };
    let names = names(state, &open, user)?;
    let mut positions = Vec::new();
    let mut asked: BTreeSet<_> = sent.books.into_iter().collect();
    for read in found.positions.iter().filter(|read| read.device != own) {
        if books.known(read.book)? {
            positions.push(told(&mut books, &names, read)?);
            asked.insert(read.book);
        }
    }
    let mut reads = Vec::new();
    for book in asked {
        if books.known(book)? {
            let (seconds, fraction) = reading.book_read(user, book).map_err(e)?;
            let pages = books.pages(user, book, None)?;
            reads.push(
                json!({ "book": book, "pages": pages, "seconds": seconds, "fraction": fraction }),
            );
        }
    }
    let mut annotations = Vec::new();
    for change in found
        .notes
        .iter()
        .filter(|change| !taken.contains(&change.id))
    {
        let Some(a) = &change.note else {
            annotations.push(json!({
                "id": change.id, "book": change.book, "updated": change.at, "deleted": true,
            }));
            continue;
        };
        let cfi = Some(&a.position).filter(|p| is_cfi(p));
        let spot = cfi.and_then(|cfi| {
            let places = books.places(a.book_id)?;
            let spot = places.find_cfi(cfi)?;
            Some((places.fraction(&spot), spot))
        });
        annotations.push(json!({
            "id": change.id,
            "book": change.book,
            "updated": change.at,
            "deleted": false,
            "kind": a.kind,
            "cfi": cfi,
            "locator": spot.map(|(at, s)| locator(&s, at, a.text.as_deref().unwrap_or(&s.after))),
            "text": a.text,
            "note": a.note,
            "color": a.color,
            "chapter": a.chapter,
            "created": a.created,
        }));
    }
    let statuses: Vec<Value> = found
        .statuses
        .iter()
        .filter(|change| (change.book > 0 || sent.audio) && !set.contains(&change.book))
        .map(|change| {
            json!({
                "book": change.book, "status": change.status, "rating": change.rating, "at": change.at,
            })
        })
        .collect();
    let mut listened = Vec::new();
    for read in found
        .positions
        .iter()
        .filter(|read| sent.audio && read.book < 0)
    {
        let place = read.position.as_deref().and_then(|p| p.parse::<f64>().ok());
        if let Some(position) = place.filter(|_| read.format == AUDIO)
            && !heard.contains(&-read.book)
            && open.audio.visible(user, -read.book).map_err(e)?
        {
            listened.push(json!({
                "audiobook": -read.book, "at": read.at, "position": position as i64, "fraction": read.progress,
            }));
        }
    }
    let words: Vec<Value> = found
        .words
        .iter()
        .filter(|word| !kept.contains(&word.word))
        .map(|w| {
            json!({
                "word": w.word, "book": w.book, "before": w.before, "after": w.after, "looked": w.looked,
                "streak": w.streak, "due": w.due, "updated": w.updated, "deleted": w.gone,
            })
        })
        .collect();
    Ok(json!({
        "cursor": found.cursor.to_string(),
        "more": found.more,
        "positions": positions,
        "annotations": annotations,
        "statuses": statuses,
        "words": words,
        "listened": listened,
        "books": reads,
        "refused": refused,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_is_split_into_pages() {
        let read = |from: f64, to: f64, seconds: f64, pages: i64| {
            let span = SentSpan {
                id: "s".into(),
                book: 7,
                start: 0,
                seconds,
                from,
                to,
                pages: None,
            };
            let found: Vec<_> = sessions(&span, pages, 1_000_000)
                .into_iter()
                .map(|s| (s.page, s.start, s.duration))
                .collect();
            found
        };
        assert_eq!(read(0.0, 0.1, 50.0, 10), [(1, 1000, 50)]);
        assert_eq!(read(0.28, 0.29, 50.0, 100), [(29, 1000, 50)]);
        assert_eq!(
            read(0.1, 0.4, 100.0, 10),
            [(2, 1000, 33), (3, 1033, 33), (4, 1066, 34)]
        );
        assert_eq!(read(0.0, 1.0, 11.0, 10), [(9, 1000, 5), (10, 1005, 6)]);
        assert_eq!(read(0.55, 0.55, 5.0, 10), [(6, 1000, 5)]);
        assert_eq!(read(1.0, 1.0, 5.0, 10), [(10, 1000, 5)]);
        assert_eq!(read(0.0, 0.0, 5.0, 1), [(1, 1000, 5)]);
    }

    #[test]
    fn pages_are_named_as_the_browser_does() {
        assert_eq!(page_cfi(12), "epubcfi(/6/24)");
        assert_eq!(cfi_page("epubcfi(/6/24)"), Some(12));
        assert_eq!(cfi_page("epubcfi(/6/24!/4)"), Some(12));
        assert_eq!(cfi_page("12"), None);
    }
}
