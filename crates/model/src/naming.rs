use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MAX_LENGTH: usize = 300;
const MAX_FOLDERS: usize = 8;
const SHORTEST_CUT: usize = 8;
const FORBIDDEN: &[char] = &['\\', ':', '*', '?', '"', '|'];
const SEPARATORS: &[char] = &[' ', '-', '_', ',', '.', '#'];
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
const ID_SUFFIX: &str = " ({id})";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum NameKind {
    Ebooks,
    Audiobooks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Title,
    TitleSort,
    Subtitle,
    Author,
    Authors,
    AuthorSort,
    Narrator,
    Narrators,
    Series,
    SeriesIndex,
    Year,
    Publisher,
    Language,
    Isbn,
    Asin,
    Track,
}

impl Token {
    fn find(name: &str, kind: NameKind) -> Option<Token> {
        let token = match name {
            "title" => Token::Title,
            "title_sort" => Token::TitleSort,
            "subtitle" => Token::Subtitle,
            "author" => Token::Author,
            "authors" => Token::Authors,
            "author_sort" => Token::AuthorSort,
            "narrator" => Token::Narrator,
            "narrators" => Token::Narrators,
            "series" => Token::Series,
            "series_index" => Token::SeriesIndex,
            "year" => Token::Year,
            "publisher" => Token::Publisher,
            "language" => Token::Language,
            "isbn" => Token::Isbn,
            "asin" => Token::Asin,
            "track" => Token::Track,
            _ => return None,
        };
        let known = match token {
            Token::TitleSort | Token::AuthorSort => kind == NameKind::Ebooks,
            Token::Subtitle | Token::Narrator | Token::Narrators | Token::Asin | Token::Track => {
                kind == NameKind::Audiobooks
            }
            _ => true,
        };
        known.then_some(token)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Token(Token, usize),
    Optional(Vec<Part>),
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Text(String),
    Number(f64),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values(HashMap<Token, Value>);

#[derive(Clone, Copy, Debug)]
pub struct Limit {
    pub chars: usize,
    pub bytes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    source: String,
    kind: NameKind,
    segments: Vec<Vec<Part>>,
}

pub fn clean(value: &str) -> String {
    let spaced = value.replace(": ", " - ");
    let mapped: String = spaced
        .chars()
        .filter_map(|c| match c {
            '/' | '\\' | ':' => Some('-'),
            '"' => Some('\''),
            '?' | '*' | '<' | '>' | '|' => None,
            c if c.is_control() => Some(' '),
            c => Some(c),
        })
        .collect();
    squash(&mapped)
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Values {
    pub fn text(&mut self, token: Token, value: Option<&str>) {
        if let Some(value) = value.map(clean).filter(|v| !v.is_empty()) {
            self.0.insert(token, Value::Text(value));
        }
    }

    pub fn names(&mut self, first: Token, all: Token, names: &[String]) {
        self.text(first, names.first().map(String::as_str));
        self.text(all, Some(&names.join(", ")));
    }

    pub fn number(&mut self, token: Token, value: Option<f64>) {
        if let Some(value) = value.filter(|v| v.is_finite()) {
            self.0.insert(token, Value::Number(value));
        }
    }

    pub fn map_text(&mut self, change: impl Fn(&str) -> String) {
        for value in self.0.values_mut() {
            if let Value::Text(text) = value {
                *text = change(text);
            }
        }
    }
}

fn number(value: f64, width: usize) -> String {
    let text = value.abs().to_string();
    let whole = text.split('.').next().unwrap_or(&text).len();
    let sign = if value < 0.0 { "-" } else { "" };
    format!("{sign}{}{text}", "0".repeat(width.saturating_sub(whole)))
}

fn write(parts: &[Part], values: &Values, out: &mut String) -> bool {
    let mut complete = true;
    for part in parts {
        match part {
            Part::Text(text) => out.push_str(text),
            Part::Token(token, width) => match values.0.get(token) {
                Some(Value::Text(text)) => out.push_str(text),
                Some(Value::Number(n)) => out.push_str(&number(*n, *width)),
                None => complete = false,
            },
            Part::Optional(inner) => {
                let mut text = String::new();
                if write(inner, values, &mut text) {
                    out.push_str(&text);
                }
            }
        }
    }
    complete
}

fn tidy(text: &str) -> String {
    let mut text = squash(text);
    loop {
        let next = squash(
            &text
                .replace("()", "")
                .replace("( )", "")
                .replace("[]", "")
                .replace("[ ]", "")
                .replace(" - - ", " - "),
        );
        if next == text {
            break;
        }
        text = next;
    }
    text.trim_matches(SEPARATORS).to_string()
}

fn finish(text: &str) -> String {
    let mut text = squash(text).trim_matches([' ', '.']).to_string();
    let base = text.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&base.as_str()) {
        text.insert(0, '_');
    }
    text
}

fn fits(text: &str, limit: Limit) -> bool {
    text.len() <= limit.bytes && text.chars().count() <= limit.chars
}

fn cut(text: &str, chars: usize) -> String {
    let mut text: String = text.chars().take(chars).collect();
    if let Some(space) = text.rfind(' ').filter(|i| i * 2 >= text.len()) {
        text.truncate(space);
    }
    text.trim_end().to_string()
}

fn used(parts: &[Part], out: &mut Vec<Token>) {
    for part in parts {
        match part {
            Part::Token(token, _) => out.push(*token),
            Part::Optional(inner) => used(inner, out),
            Part::Text(_) => {}
        }
    }
}

fn render(parts: &[Part], values: &Values, limit: Limit) -> String {
    let draw = |values: &Values| {
        let mut text = String::new();
        let complete = write(parts, values, &mut text);
        finish(&if complete { text } else { tidy(&text) })
    };
    let mut text = draw(values);
    if fits(&text, limit) {
        return text;
    }
    let mut tokens = Vec::new();
    used(parts, &mut tokens);
    let mut values = values.clone();
    loop {
        let longest = tokens
            .iter()
            .filter_map(|token| match values.0.get(token) {
                Some(Value::Text(v)) if *token != Token::Asin => Some((v.chars().count(), *token)),
                _ => None,
            })
            .max_by_key(|(len, _)| *len);
        let Some((len, token)) = longest.filter(|(len, _)| *len > SHORTEST_CUT) else {
            break;
        };
        if let Some(Value::Text(v)) = values.0.get_mut(&token) {
            *v = cut(v, len - 1);
        }
        text = draw(&values);
        if fits(&text, limit) {
            return text;
        }
    }
    while !fits(&text, limit) {
        text.pop();
    }
    finish(&text)
}

fn token(raw: &str, kind: NameKind) -> Result<Part, String> {
    let (name, format) = match raw.split_once(':') {
        Some((name, format)) => (name.trim(), Some(format.trim())),
        None => (raw.trim(), None),
    };
    if name == "id" {
        return Err(match kind {
            NameKind::Ebooks => {
                "{id} can only be used once, at the end of the second folder".to_string()
            }
            NameKind::Audiobooks => "{id} is only for ebooks".to_string(),
        });
    }
    let token = Token::find(name, kind)
        .ok_or_else(|| format!("There is no placeholder called {{{name}}}"))?;
    let width = match format {
        None => 0,
        Some(zeros)
            if matches!(token, Token::SeriesIndex | Token::Track)
                && (1..=6).contains(&zeros.len())
                && zeros.bytes().all(|b| b == b'0') =>
        {
            zeros.len()
        }
        Some(_) => {
            return Err(format!(
                "{{{raw}}} is not right: only {{series_index:00}} and {{track:00}} take zeros after the colon"
            ));
        }
    };
    Ok(Part::Token(token, width))
}

fn parts(source: &str, kind: NameKind) -> Result<Vec<Part>, String> {
    let mut out = Vec::new();
    let mut optional: Option<Vec<Part>> = None;
    let mut text = String::new();
    let mut chars = source.chars();
    let flush = |text: &mut String, to: &mut Vec<Part>| {
        if !text.is_empty() {
            to.push(Part::Text(std::mem::take(text)));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some('{') | None => {
                            return Err("A { is missing its closing }".to_string());
                        }
                        Some(c) => name.push(c),
                    }
                }
                let to = optional.as_mut().unwrap_or(&mut out);
                flush(&mut text, to);
                to.push(token(&name, kind)?);
            }
            '}' => return Err("A } is missing its opening {".to_string()),
            '<' if optional.is_some() => {
                return Err("A < cannot be inside another < >".to_string());
            }
            '<' => {
                flush(&mut text, &mut out);
                optional = Some(Vec::new());
            }
            '>' => {
                let mut inner = optional.take().ok_or("A > is missing its opening <")?;
                flush(&mut text, &mut inner);
                out.push(Part::Optional(inner));
            }
            c if FORBIDDEN.contains(&c) || c.is_control() => {
                return Err(match c {
                    '\\' => "Use / between folders, not \\".to_string(),
                    _ => format!("File names cannot contain {c}"),
                });
            }
            c => text.push(c),
        }
    }
    if optional.is_some() {
        return Err("A < is missing its closing >, in the same folder or file name".to_string());
    }
    flush(&mut text, &mut out);
    Ok(out)
}

fn always_has(parts: &[Part], wanted: &[Token]) -> bool {
    parts
        .iter()
        .any(|p| matches!(p, Part::Token(token, _) if wanted.contains(token)))
}

impl Template {
    pub fn parse(source: &str, kind: NameKind) -> Result<Template, String> {
        let source = source.trim();
        if source.is_empty() {
            return Err("The template is empty".to_string());
        }
        if source.chars().count() > MAX_LENGTH {
            return Err(format!("A template has at most {MAX_LENGTH} characters"));
        }
        let mut raw: Vec<&str> = source.split('/').collect();
        if raw.iter().any(|s| s.trim().is_empty()) {
            return Err("There is an empty name before or after a /".to_string());
        }
        match kind {
            NameKind::Ebooks => {
                const SHAPE: &str = "calibre needs two folders and a file name, and the second folder has to end in ({id}), such as {author}/{title} ({id})/{title}";
                if raw.len() != 3 {
                    return Err(SHAPE.to_string());
                }
                raw[1] = raw[1]
                    .trim_end()
                    .strip_suffix(ID_SUFFIX)
                    .filter(|rest| !rest.trim().is_empty())
                    .ok_or(SHAPE)?;
            }
            NameKind::Audiobooks if raw.len() < 2 => {
                return Err(
                    "An audiobook needs a folder of its own, such as {author}/{title}/{title}"
                        .to_string(),
                );
            }
            NameKind::Audiobooks if raw.len() > MAX_FOLDERS + 1 => {
                return Err(format!("A template has at most {MAX_FOLDERS} folders"));
            }
            NameKind::Audiobooks => {}
        }
        let segments = raw
            .iter()
            .map(|segment| parts(segment, kind))
            .collect::<Result<Vec<_>, _>>()?;
        let (file, folders) = segments.split_last().ok_or("The template is empty")?;
        let mut tokens = Vec::new();
        folders.iter().for_each(|folder| used(folder, &mut tokens));
        if tokens.contains(&Token::Track) {
            return Err("{track} can only be in the file name".to_string());
        }
        if kind == NameKind::Audiobooks
            && !always_has(&folders[folders.len() - 1], &[Token::Title, Token::Asin])
        {
            return Err("The last folder has to contain {title} or {asin}, so that every audiobook gets a folder of its own".to_string());
        }
        tokens.clear();
        used(file, &mut tokens);
        if tokens.is_empty() {
            return Err("The file name needs a placeholder, such as {title}".to_string());
        }
        Ok(Template {
            source: source.to_string(),
            kind,
            segments,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn example(&self) -> (String, String) {
        let title = "Dune Messiah";
        let mut v = Values::default();
        v.text(Token::Title, Some(title));
        v.text(Token::TitleSort, Some(title));
        v.names(Token::Author, Token::Authors, &["Frank Herbert".into()]);
        v.text(Token::AuthorSort, Some("Herbert, Frank"));
        v.names(Token::Narrator, Token::Narrators, &["Scott Brick".into()]);
        v.text(Token::Series, Some("Dune"));
        v.number(Token::SeriesIndex, Some(2.0));
        v.text(Token::Year, Some("1969"));
        v.text(Token::Publisher, Some("Ace"));
        v.text(Token::Language, Some("eng"));
        v.text(Token::Isbn, Some("9780593098233"));
        v.text(Token::Asin, Some("B002UZN4SQ"));
        let limit = Limit {
            chars: 100,
            bytes: 200,
        };
        let path = match self.kind {
            NameKind::Ebooks => {
                let (path, file) = self.ebook(1, &v, limit);
                format!("{path}/{file}.epub")
            }
            NameKind::Audiobooks => {
                let (folders, files) = self.audiobook(&v, &[], limit);
                format!("{}/{}.m4b", folders.join("/"), files[0])
            }
        };
        (title.to_string(), path)
    }

    pub fn ebook(&self, id: i64, values: &Values, limit: Limit) -> (String, String) {
        debug_assert_eq!(self.kind, NameKind::Ebooks);
        let suffix = format!(" ({id})");
        let short = Limit {
            chars: limit.chars.saturating_sub(suffix.len()),
            bytes: limit.bytes.saturating_sub(suffix.len()),
        };
        let part = |n: usize, limit| {
            let text = render(&self.segments[n], values, limit);
            if text.is_empty() {
                "Unknown".to_string()
            } else {
                text
            }
        };
        (
            format!("{}/{}{suffix}", part(0, limit), part(1, short)),
            part(2, limit),
        )
    }

    pub fn audiobook(
        &self,
        values: &Values,
        tracks: &[u32],
        limit: Limit,
    ) -> (Vec<String>, Vec<String>) {
        debug_assert_eq!(self.kind, NameKind::Audiobooks);
        let (file, folders) = self
            .segments
            .split_last()
            .unwrap_or((&self.segments[0], &[]));
        let own = folders.len() - 1;
        let folders: Vec<String> = folders
            .iter()
            .enumerate()
            .map(|(n, folder)| (n, render(folder, values, limit)))
            .filter(|(n, name)| *n == own || !name.is_empty())
            .map(|(_, name)| {
                if name.is_empty() {
                    "Untitled".to_string()
                } else {
                    name
                }
            })
            .collect();
        let fallback = folders.last().cloned().unwrap_or_default();
        let named = |values: &Values, limit: Limit| {
            let name = render(file, values, limit);
            if name.is_empty() {
                fallback.clone()
            } else {
                name
            }
        };
        if tracks.is_empty() {
            return (folders, vec![named(values, limit)]);
        }
        let mut tokens = Vec::new();
        used(file, &mut tokens);
        let width = tracks
            .iter()
            .max()
            .map_or(1, |n| n.to_string().len())
            .max(2);
        let files = tracks
            .iter()
            .map(|track| {
                let mut values = values.clone();
                values.number(Token::Track, Some(f64::from(*track)));
                if tokens.contains(&Token::Track) {
                    return named(&values, limit);
                }
                let suffix = format!(" - {track:0width$}");
                let short = Limit {
                    chars: limit.chars.saturating_sub(suffix.len()),
                    bytes: limit.bytes.saturating_sub(suffix.len()),
                };
                format!("{}{suffix}", named(&values, short))
            })
            .collect();
        (folders, files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Limit = Limit {
        chars: 100,
        bytes: 200,
    };

    fn dune() -> Values {
        let mut v = Values::default();
        v.text(Token::Title, Some("Dune: Messiah"));
        v.names(
            Token::Author,
            Token::Authors,
            &["Frank Herbert".into(), "B. Other".into()],
        );
        v.text(Token::Series, Some("Dune"));
        v.number(Token::SeriesIndex, Some(2.0));
        v.text(Token::Year, Some("1969"));
        v.text(Token::Asin, Some("B002V1A0WE"));
        v
    }

    fn lone() -> Values {
        let mut v = Values::default();
        v.text(Token::Title, Some("Emma"));
        v.names(Token::Author, Token::Authors, &["Jane Austen".into()]);
        v
    }

    fn audio(template: &str, values: &Values) -> String {
        let (folders, files) = Template::parse(template, NameKind::Audiobooks)
            .unwrap()
            .audiobook(values, &[], LIMIT);
        format!("{}/{}", folders.join("/"), files[0])
    }

    fn ebook(template: &str, values: &Values) -> String {
        let (path, file) = Template::parse(template, NameKind::Ebooks)
            .unwrap()
            .ebook(5, values, LIMIT);
        format!("{path}/{file}")
    }

    fn problem(template: &str, kind: NameKind) -> String {
        Template::parse(template, kind).unwrap_err()
    }

    #[test]
    fn values_fill_the_template_and_missing_ones_leave_no_trace() {
        let t = "{author}/{series}/{series_index:00} - {title} ({year})/{title}";
        assert_eq!(
            audio(t, &dune()),
            "Frank Herbert/Dune/02 - Dune - Messiah (1969)/Dune - Messiah"
        );
        assert_eq!(audio(t, &lone()), "Jane Austen/Emma/Emma");
        let t = "{authors}/{title} [{asin}]/{title}< (read by {narrator})>";
        assert_eq!(
            audio(t, &dune()),
            "Frank Herbert, B. Other/Dune - Messiah [B002V1A0WE]/Dune - Messiah"
        );
        assert_eq!(audio(t, &lone()), "Jane Austen/Emma/Emma");
        let t = "{author}/{title}<, {series} #{series_index}>/{title}";
        assert_eq!(audio(t, &lone()), "Jane Austen/Emma/Emma");
        assert_eq!(
            audio(t, &dune()),
            "Frank Herbert/Dune - Messiah, Dune #2/Dune - Messiah"
        );
    }

    #[test]
    fn an_example_stands_in_for_an_empty_library() {
        let t = Template::parse(
            "{author}/{series}/{series_index:00} - {title}/{title}",
            NameKind::Audiobooks,
        );
        assert_eq!(
            t.unwrap().example().1,
            "Frank Herbert/Dune/02 - Dune Messiah/Dune Messiah.m4b"
        );
        let t = Template::parse("{author_sort}/{title} ({id})/{title}", NameKind::Ebooks);
        assert_eq!(
            t.unwrap().example().1,
            "Herbert, Frank/Dune Messiah (1)/Dune Messiah.epub"
        );
    }

    #[test]
    fn series_numbers_keep_their_fraction() {
        assert_eq!(number(1.5, 2), "01.5");
        assert_eq!(number(12.0, 2), "12");
        assert_eq!(number(3.0, 0), "3");
        assert_eq!(number(0.0, 2), "00");
    }

    #[test]
    fn ebooks_always_keep_calibres_two_folders_and_id() {
        let t = "{author}/{series} {series_index:00} - {title} ({id})/{title} - {author}";
        assert_eq!(
            ebook(t, &dune()),
            "Frank Herbert/Dune 02 - Dune - Messiah (5)/Dune - Messiah - Frank Herbert"
        );
        assert_eq!(ebook(t, &lone()), "Jane Austen/Emma (5)/Emma - Jane Austen");
        assert_eq!(
            ebook("{series}/{series} ({id})/{publisher}", &lone()),
            "Unknown/Unknown (5)/Unknown"
        );
        for wrong in [
            "{title}",
            "{author}/{title}",
            "{author}/{title}/{title}",
            "{author}/({id})/{title}",
            "{author}/{title}<({id})>/{title}",
            "{author}/{series}/{title} ({id})/{title}",
        ] {
            assert!(
                problem(wrong, NameKind::Ebooks).contains("calibre needs"),
                "{wrong}"
            );
        }
        assert!(
            problem("{author}/{id} ({id})/{title}", NameKind::Ebooks).contains("only be used once")
        );
    }

    #[test]
    fn multi_file_audiobooks_are_numbered() {
        let named = |t: &str, tracks: &[u32]| {
            Template::parse(t, NameKind::Audiobooks)
                .unwrap()
                .audiobook(&lone(), tracks, LIMIT)
                .1
        };
        assert_eq!(
            named("{author}/{title}/{title}", &[1, 2]),
            ["Emma - 01", "Emma - 02"]
        );
        assert_eq!(
            named("{author}/{title}/<{track:000} - >{title}", &[1, 120]),
            ["001 - Emma", "120 - Emma"]
        );
        assert_eq!(
            named("{author}/{title}/<{track:000} - >{title}", &[]),
            ["Emma"]
        );
        assert_eq!(
            named("{author}/{title}/{title}", &[9, 100])[0],
            "Emma - 009"
        );
        assert_eq!(named("{author}/{title}/{track}", &[]), ["Emma"]);
    }

    #[test]
    fn names_are_safe_on_every_system() {
        assert_eq!(clean("AC/DC: \"Who\" is <it>?\n"), "AC-DC - 'Who' is it");
        let mut v = lone();
        v.text(Token::Title, Some("con"));
        assert_eq!(audio("{title}/{title}", &v), "_con/_con");
        v.text(Token::Title, Some("..hidden. "));
        assert_eq!(audio("{title}/{title}", &v), "hidden/hidden");
        v.text(Token::Title, Some("???"));
        assert_eq!(audio("{title}/{title}", &v), "hidden/hidden");
    }

    #[test]
    fn long_names_lose_the_end_of_their_longest_value() {
        let limit = Limit {
            chars: 40,
            bytes: 200,
        };
        let mut v = dune();
        v.text(Token::Title, Some(&"word ".repeat(30)));
        let t = Template::parse(
            "{author}/{series_index:00} - {title} [{asin}]/{title}",
            NameKind::Audiobooks,
        )
        .unwrap();
        let (folders, files) = t.audiobook(&v, &[7], limit);
        assert_eq!(folders[1], "02 - word word word word [B002V1A0WE]");
        assert!(files[0].ends_with(" - 07") && files[0].chars().count() <= 40);
        v.text(Token::Title, Some(&"書".repeat(90)));
        let (folders, _) = t.audiobook(&v, &[], LIMIT);
        assert!(folders[1].len() <= 200 && folders[1].ends_with("[B002V1A0WE]"));
    }

    #[test]
    fn mistakes_are_explained() {
        let audio = |t| problem(t, NameKind::Audiobooks);
        assert!(audio("").contains("empty"));
        assert!(audio("{author}//{title}").contains("empty name"));
        assert!(audio("{author}/{title}/").contains("empty name"));
        assert!(audio("{title}").contains("folder of its own"));
        assert!(audio("{author}/{series}/{title}").contains("last folder"));
        assert!(audio("{author}/<{title}>/{title}").contains("last folder"));
        assert!(audio("{author}/{titel}/{title}").contains("{titel}"));
        assert!(audio("{author}/{title/{title}").contains("closing }"));
        assert!(audio("{author}/title}/{title}").contains("opening {"));
        assert!(audio("{author}/<{title}/{title}>").contains("closing >"));
        assert!(audio("{author}/{title} {track}/{title}").contains("only be in the file name"));
        assert!(audio("{author}/{title:00}/{title}").contains("zeros"));
        assert!(audio("{author}/{title}/{series_index:x}").contains("zeros"));
        assert!(audio("{author}\\{title}/{title}").contains("Use /"));
        assert!(audio("{author}/{title}?/{title}").contains("cannot contain ?"));
        assert!(audio("{author}/{title}/book").contains("needs a placeholder"));
        assert!(audio("{author}/{title} ({id})/{title}").contains("only for ebooks"));
        assert!(
            problem("{narrator}/{title} ({id})/{title}", NameKind::Ebooks).contains("{narrator}")
        );
    }
}
