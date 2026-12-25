use std::borrow::Cow;
use std::fmt::Write;

use crate::turn::{Turn, words};

const RENAMED: &[(&str, &str)] = &[
    ("page-break-before", "--break-before"),
    ("page-break-after", "--break-after"),
    ("page-break-inside", "--break-inside"),
    ("break-before", "--break-before"),
    ("break-after", "--break-after"),
    ("break-inside", "--break-inside"),
    ("-webkit-column-break-before", "--break-before"),
    ("-webkit-column-break-after", "--break-after"),
    ("-webkit-column-break-inside", "--break-inside"),
    ("orphans", "--orphans"),
    ("widows", "--widows"),
    ("hyphens", "--hyphens"),
    ("-webkit-hyphens", "--hyphens"),
    ("-moz-hyphens", "--hyphens"),
    ("-epub-hyphens", "--hyphens"),
    ("adobe-hyphenate", "--hyphens"),
    ("shape-outside", "--shape-outside"),
    ("-webkit-shape-outside", "--shape-outside"),
    ("shape-margin", "--shape-margin"),
    ("-webkit-shape-margin", "--shape-margin"),
    ("shape-image-threshold", "--shape-image-threshold"),
    ("-webkit-shape-image-threshold", "--shape-image-threshold"),
    ("speak", "--speak"),
    ("-epub-speak", "--speak"),
    ("writing-mode", "--writing-mode"),
    ("-epub-writing-mode", "--writing-mode"),
    ("-webkit-writing-mode", "--writing-mode"),
    ("-epub-word-break", "word-break"),
    ("-epub-text-transform", "text-transform"),
    ("-epub-text-align-last", "text-align-last"),
    ("text-emphasis-color", "--text-emphasis-color"),
    ("-epub-text-emphasis-color", "--text-emphasis-color"),
    ("-webkit-text-emphasis-color", "--text-emphasis-color"),
    ("text-emphasis-position", "--text-emphasis-position"),
    ("-epub-text-emphasis-position", "--text-emphasis-position"),
    ("-webkit-text-emphasis-position", "--text-emphasis-position"),
    ("text-emphasis-style", "--text-emphasis-style"),
    ("-epub-text-emphasis-style", "--text-emphasis-style"),
    ("-webkit-text-emphasis-style", "--text-emphasis-style"),
    ("text-orientation", "--text-orientation"),
    ("-epub-text-orientation", "--text-orientation"),
    ("-webkit-text-orientation", "--text-orientation"),
    ("text-combine-upright", "--text-combine"),
    ("text-combine-horizontal", "--text-combine"),
    ("-epub-text-combine", "--text-combine"),
    ("-epub-text-combine-horizontal", "--text-combine"),
    ("-webkit-text-combine", "--text-combine"),
    ("-epub-text-underline-position", "text-underline-position"),
    ("-webkit-text-underline-position", "text-underline-position"),
    ("ruby-position", "--ruby-position"),
    ("-epub-ruby-position", "--ruby-position"),
    ("-webkit-ruby-position", "--ruby-position"),
    ("-epub-line-break", "line-break"),
    ("-webkit-line-break", "line-break"),
];

pub const PROPERTIES: &str = "\
@property --break-before{syntax:'*';inherits:false}\
@property --break-after{syntax:'*';inherits:false}\
@property --break-inside{syntax:'*';inherits:false}\
@property --shape-outside{syntax:'*';inherits:false}\
@property --shape-margin{syntax:'*';inherits:false}\
@property --shape-image-threshold{syntax:'*';inherits:false}\
@property --orphans{syntax:'*';inherits:true}\
@property --widows{syntax:'*';inherits:true}\
@property --speak{syntax:'*';inherits:true}\
@property --writing-mode{syntax:'*';inherits:true}\
@property --text-orientation{syntax:'*';inherits:true}\
@property --text-combine{syntax:'*';inherits:true}\
@property --text-emphasis-style{syntax:'*';inherits:true}\
@property --text-emphasis-color{syntax:'*';inherits:true}\
@property --text-emphasis-position{syntax:'*';inherits:true}\
@property --ruby-position{syntax:'*';inherits:true}\
@property --hyphens{syntax:'*';inherits:true}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Justify,
    Start,
}

impl Align {
    fn replace(self, value: &str) -> Option<&'static str> {
        match (self, value) {
            (Align::Justify, "left" | "start") => Some("justify"),
            (Align::Start, "justify") => Some("start"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Changes {
    pub align: Option<Align>,
    pub turn: Option<Turn>,
}

#[derive(Debug, Clone, Default)]
pub struct Uses {
    pub vertical: bool,
    pub asian: bool,
    pub languages: bool,
    pub first_letters: Vec<String>,
    pub first_lines: Vec<String>,
}

const WORDS: &[&str] = &[
    "break-",
    "hyphen",
    "-epub-",
    "orphans",
    "widows",
    "text-align",
    "writing-mode",
    "text-orientation",
    "text-combine",
    "text-emphasis",
    "text-underline",
    "ruby-position",
    "line-break",
    "-epub-fullwidth",
    ":lang(",
    ":first-l",
    "shape-",
    "speak",
];

const ASIAN: &[&str] = &[
    "text-orientation",
    "text-combine",
    "text-emphasis",
    "text-underline",
    "ruby-position",
];

fn declarations(name: &str, value: &str, turn: Option<Turn>) -> Option<String> {
    if let Some((name, value)) = turn.and_then(|turn| turn.property(name, value)) {
        return Some(format!("{name}:{value}"));
    }
    let important = if value.contains('!') { "!important" } else { "" };
    let value = value.split('!').next().unwrap_or_default().trim();
    match name {
        "text-emphasis" | "-epub-text-emphasis" | "-webkit-text-emphasis" => {
            let is_style = |word: &&str| {
                let word = word.to_ascii_lowercase();
                word.starts_with(['"', '\''])
                    || matches!(
                        word.as_str(),
                        "none" | "filled" | "open" | "dot" | "circle" | "double-circle" | "triangle" | "sesame"
                    )
            };
            let (style, color): (Vec<&str>, Vec<&str>) = words(value).into_iter().partition(is_style);
            let color = color.first().copied().unwrap_or("currentcolor");
            Some(format!(
                "--text-emphasis-style:{}{important};--text-emphasis-color:{color}{important}",
                style.join(" ")
            ))
        }
        "text-transform" | "-epub-text-transform" if value.contains("-epub-fullwidth") => Some(format!(
            "text-transform:{}{important}",
            value.replace("-epub-fullwidth", "full-width")
        )),
        _ => None,
    }
}

fn value_length(css: &str) -> usize {
    let mut depth = 0;
    let mut quote = None;
    let mut escaped = false;
    for (at, byte) in css.bytes().enumerate() {
        match (quote, byte) {
            _ if escaped => escaped = false,
            (_, b'\\') => escaped = true,
            (Some(open), byte) if open == byte => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'(') => depth += 1,
            (None, b')') => depth -= 1,
            (None, b';' | b'}') if depth <= 0 => return at,
            _ => {}
        }
    }
    css.len()
}

pub fn rewrite<'a>(css: &'a str, changes: Changes, uses: &mut Uses) -> Cow<'a, str> {
    let Changes { align, turn } = changes;
    if turn.is_none() && !WORDS.iter().any(|word| css.contains(word)) {
        return Cow::Borrowed(css);
    }
    uses.vertical |= ["vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr", "tb-rl"]
        .iter()
        .any(|mode| css.contains(mode));
    uses.asian |= ASIAN.iter().any(|word| css.contains(word));
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len() + 64);
    let mut copied = 0;
    let mut at = 0;
    let mut declaration = true;
    let mut selector = 0;
    let mut depth = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                at = css[at + 2..].find("*/").map_or(bytes.len(), |end| at + end + 4);
            }
            quote @ (b'"' | b'\'') => {
                at += 1;
                while at < bytes.len() && bytes[at] != quote {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
                declaration = false;
            }
            b'{' | b'}' | b';' => {
                declaration = true;
                at += 1;
                depth = 0;
                selector = out.len() + at - copied;
            }
            byte @ (b'(' | b')') => {
                depth += if byte == b'(' { 1 } else { -1 };
                declaration = false;
                at += 1;
            }
            b',' if depth == 0 => {
                declaration = false;
                at += 1;
                selector = out.len() + at - copied;
            }
            b':' => {
                let name = css[at..].trim_start_matches(':');
                let known = match name {
                    _ if name.starts_with("first-letter") => Some((&mut uses.first_letters, "first-letter")),
                    _ if name.starts_with("first-line") => Some((&mut uses.first_lines, "first-line")),
                    _ => None,
                };
                if let Some((selectors, element)) = known {
                    out.push_str(&css[copied..at]);
                    let origin = match out[selector..].trim() {
                        "" => "*",
                        origin => origin,
                    };
                    selectors.push(origin.to_string());
                    let _ = write!(out, " {element}[data-for~=\"{}\"]", selectors.len());
                    at = css.len() - name.len() + element.len();
                    copied = at;
                } else if let Some((languages, rest)) = name.strip_prefix("lang(").and_then(|n| n.split_once(')')) {
                    uses.languages = true;
                    out.push_str(&css[copied..at]);
                    let tests = languages.split(',').map(|language| {
                        let language = language.trim().trim_matches(['"', '\'']);
                        format!("[data-lang|=\"{language}\" i]")
                    });
                    let _ = write!(out, ":is({})", tests.collect::<Vec<_>>().join(","));
                    at = css.len() - rest.len();
                    copied = at;
                } else {
                    at = css.len() - name.len();
                }
                declaration = false;
            }
            byte if byte.is_ascii_whitespace() => at += 1,
            byte if byte == b'-' || byte.is_ascii_alphabetic() => {
                let start = at;
                while at < bytes.len() && (bytes[at] == b'-' || bytes[at] == b'_' || bytes[at].is_ascii_alphanumeric())
                {
                    at += 1;
                }
                let name = css[start..at].to_ascii_lowercase();
                let value = css[at..].trim_start().strip_prefix(':').filter(|_| declaration);
                if let Some(value) = value {
                    let length = value_length(value);
                    if let Some(changed) = declarations(&name, value[..length].trim(), turn) {
                        out.push_str(&css[copied..start]);
                        out.push_str(&changed);
                        at = css.len() - value.len() + length;
                        copied = at;
                        continue;
                    }
                }
                let renamed = RENAMED.iter().find(|(from, _)| *from == name);
                if let Some((_, to)) = renamed.filter(|_| declaration)
                    && css[at..].trim_start().starts_with(':')
                {
                    out.push_str(&css[copied..start]);
                    out.push_str(to);
                    copied = at;
                }
                if declaration
                    && name == "text-align"
                    && let Some(value) = css[at..].trim_start().strip_prefix(':').map(str::trim_start)
                {
                    let length = value.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(value.len());
                    let keyword = value[..length].to_ascii_lowercase();
                    let short = match keyword.as_str() {
                        "center" | "right" | "end" | "left" => keyword.as_str(),
                        "justify" | "start" => "start",
                        "inherit" | "unset" => "inherit",
                        _ => "",
                    };
                    if !short.is_empty() {
                        let rest = &value[length..value.find([';', '}']).unwrap_or(value.len())];
                        out.push_str(&css[copied..start]);
                        copied = start;
                        out.push_str("--align:");
                        out.push_str(short);
                        out.push_str(if rest.contains("important") { "!important;" } else { ";" });
                    }
                    if let Some(replacement) = align.and_then(|align| align.replace(&keyword)) {
                        out.push_str(&css[copied..start]);
                        out.push_str("text-align:");
                        out.push_str(replacement);
                        at = css.len() - value.len() + length;
                        copied = at;
                    }
                }
                if name == "url" && bytes.get(at) == Some(&b'(') {
                    let inner = css[at + 1..].trim_start();
                    if !inner.starts_with(['"', '\'']) {
                        at = css[at..].find(')').map_or(bytes.len(), |end| at + end);
                    }
                }
                declaration = false;
            }
            _ => {
                declaration = false;
                at += 1;
            }
        }
    }
    out.push_str(&css[copied.min(css.len())..]);
    Cow::Owned(out)
}

pub fn rewrite_markup<'a>(markup: &'a str, changes: Changes, uses: &mut Uses) -> Cow<'a, str> {
    let lower = markup.to_ascii_lowercase();
    if !["<style", "style=", "<?xml-stylesheet", "alternate"]
        .iter()
        .any(|word| lower.contains(word))
    {
        return Cow::Borrowed(markup);
    }
    let mut out = String::with_capacity(markup.len());
    let mut links = String::new();
    let mut at = 0;
    while let Some(start) = lower[at..].find('<').map(|n| at + n) {
        out.push_str(&markup[at..start]);
        if lower[start..].starts_with("<!--") {
            let end = lower[start..].find("-->").map_or(markup.len(), |n| start + n + 3);
            out.push_str(&markup[start..end]);
            at = end;
            continue;
        }
        let end = tag_end(&lower, start);
        let (tag, name) = (&markup[start..end], &lower[start..end]);
        at = end;
        if name.starts_with("<?xml-stylesheet") {
            if let Some(href) = attribute(tag, "href").filter(|_| attribute(tag, "alternate") != Some("yes")) {
                let media = attribute(tag, "media").unwrap_or("all");
                let _ = write!(links, "<link rel=\"stylesheet\" href=\"{href}\" media=\"{media}\"/>");
            }
            continue;
        }
        let is_alternate = name.starts_with("<link")
            && attribute(name, "rel").is_some_and(|rel| rel.contains("alternate") && rel.contains("stylesheet"));
        if is_alternate {
            push_tag(&mut out, &tag.replacen("rel=", "data-rel=", 1), changes, uses);
        } else {
            push_tag(&mut out, tag, changes, uses);
        }
        if name.starts_with("<head") && !name.starts_with("<header") && !name.ends_with("/>") {
            out.push_str(&std::mem::take(&mut links));
        }
        if name.starts_with("<style") && !name.ends_with("/>") {
            let close = lower[end..].find("</style").map_or(markup.len(), |n| end + n);
            out.push_str(&rewrite(&markup[end..close], changes, uses));
            at = close;
        }
    }
    out.push_str(&markup[at..]);
    Cow::Owned(out)
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut at = 0;
    while let Some(found) = tag[at..].find(name).map(|n| at + n) {
        at = found + name.len();
        let before = tag.as_bytes()[found.saturating_sub(1)];
        let value = tag[at..].trim_start().strip_prefix('=').map(str::trim_start);
        let quoted = value.and_then(|value| Some((value.chars().next().filter(|c| matches!(c, '"' | '\''))?, value)));
        if let (Some((quote, value)), true) = (quoted, before.is_ascii_whitespace()) {
            return value[1..].split(quote).next();
        }
    }
    None
}

fn tag_end(text: &str, start: usize) -> usize {
    let mut quote = None;
    for (index, byte) in text.bytes().enumerate().skip(start) {
        match (quote, byte) {
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'>') => return index + 1,
            (Some(open), byte) if open == byte => quote = None,
            _ => {}
        }
    }
    text.len()
}

fn push_tag(out: &mut String, tag: &str, changes: Changes, uses: &mut Uses) {
    let lower = tag.to_ascii_lowercase();
    let mut at = 0;
    while let Some(found) = lower[at..].find("style=").map(|n| at + n) {
        let value = found + 6;
        let before = lower.as_bytes()[found.saturating_sub(1)];
        let quote = lower.as_bytes().get(value).copied();
        let (Some(quote @ (b'"' | b'\'')), true) = (quote, before.is_ascii_whitespace()) else {
            out.push_str(&tag[at..value]);
            at = value;
            continue;
        };
        let end = lower[value + 1..]
            .find(quote as char)
            .map_or(tag.len(), |n| value + 1 + n);
        out.push_str(&tag[at..=value]);
        out.push_str(&rewrite(&tag[value + 1..end], changes, uses));
        at = end;
    }
    out.push_str(&tag[at..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewrite(css: &str, align: Option<Align>) -> Cow<'_, str> {
        super::rewrite(css, Changes { align, turn: None }, &mut Uses::default())
    }

    fn rewrite_markup(markup: &str, align: Option<Align>) -> Cow<'_, str> {
        super::rewrite_markup(markup, Changes { align, turn: None }, &mut Uses::default())
    }

    #[test]
    fn renames_only_property_names() {
        assert_eq!(
            rewrite(
                "h1{page-break-before : always;color:red}/* break-after: x; */p{ -epub-hyphens:auto }",
                None
            ),
            "h1{--break-before : always;color:red}/* break-after: x; */p{ --hyphens:auto }"
        );
        assert_eq!(
            rewrite(
                ".a{content:'; break-after: x';background:url(;hyphens:a);Widows:3}",
                None
            ),
            ".a{content:'; break-after: x';background:url(;hyphens:a);--widows:3}"
        );
        assert_eq!(rewrite("break-inside:avoid", None), "--break-inside:avoid");
        assert_eq!(rewrite(".break-before{x:y}", None), ".break-before{x:y}");
        assert_eq!(
            rewrite("a{transition: break-before 1s; 'unclosed", None),
            "a{transition: break-before 1s; 'unclosed"
        );
    }

    #[test]
    fn replaces_only_body_text_alignment() {
        let css = "p{text-align : left;x:y}h1{text-align:center}q{TEXT-ALIGN:justify!important}";
        assert_eq!(
            rewrite(css, Some(Align::Justify)),
            "p{--align:left;text-align:justify;x:y}h1{--align:center;text-align:center}\
             q{--align:start!important;TEXT-ALIGN:justify!important}"
        );
        assert_eq!(
            rewrite(css, Some(Align::Start)),
            "p{--align:left;text-align : left;x:y}h1{--align:center;text-align:center}\
             q{--align:start!important;text-align:start!important}"
        );
        assert_eq!(rewrite("text-align:right", None), "--align:right;text-align:right");
        assert_eq!(rewrite("p{text-align:var(--x)}", None), "p{text-align:var(--x)}");
    }

    #[test]
    fn rewrites_style_elements_and_attributes() {
        assert_eq!(
            rewrite_markup(
                "<style>p{hyphens:none}</style><p title='>' style=\"break-after:page\">hyphens:x; style=\"break-after:a\"</p>",
                None
            ),
            "<style>p{--hyphens:none}</style><p title='>' style=\"--break-after:page\">hyphens:x; style=\"break-after:a\"</p>"
        );
    }

    #[test]
    fn collects_first_letters_and_lines() {
        let mut uses = Uses::default();
        let css = "a{b:c}@media all{p.x, h1:is(.a,.b) > p::first-letter{x:y}}p:first-line,:first-letter{x:y}";
        assert_eq!(
            super::rewrite(css, Changes::default(), &mut uses),
            "a{b:c}@media all{p.x, h1:is(.a,.b) > p first-letter[data-for~=\"1\"]{x:y}}\
             p first-line[data-for~=\"1\"], first-letter[data-for~=\"2\"]{x:y}"
        );
        assert_eq!(uses.first_letters, ["h1:is(.a,.b) > p", "*"]);
        assert_eq!(uses.first_lines, ["p"]);
    }

    #[test]
    fn replaces_language_selectors() {
        assert_eq!(
            rewrite("q:lang(de, 'fr') p{x:y}", None),
            "q:is([data-lang|=\"de\" i],[data-lang|=\"fr\" i]) p{x:y}"
        );
    }

    #[test]
    fn uses_only_the_preferred_style_sheets() {
        assert_eq!(
            rewrite_markup(
                "<?xml-stylesheet href='a.css' type='text/css'?><?xml-stylesheet alternate='yes' href='b.css'?>\
                 <html><head><link href='c.css' rel='alternate stylesheet'/></head></html>",
                None
            ),
            "<html><head><link rel=\"stylesheet\" href=\"a.css\" media=\"all\"/>\
             <link href='c.css' data-rel='alternate stylesheet'/></head></html>"
        );
    }
}
