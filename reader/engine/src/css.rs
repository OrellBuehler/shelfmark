use std::borrow::Cow;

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
    ("-epub-writing-mode", "writing-mode"),
    ("-epub-word-break", "word-break"),
    ("-epub-text-transform", "text-transform"),
    ("-epub-text-align-last", "text-align-last"),
    ("-epub-text-emphasis", "text-emphasis"),
    ("-epub-text-emphasis-color", "text-emphasis-color"),
    ("-epub-text-emphasis-position", "text-emphasis-position"),
    ("-epub-text-emphasis-style", "text-emphasis-style"),
    ("-epub-text-orientation", "text-orientation"),
    ("-epub-text-combine-horizontal", "text-combine-upright"),
    ("-epub-text-underline-position", "text-underline-position"),
    ("-epub-ruby-position", "ruby-position"),
];

pub const PROPERTIES: &str = "\
@property --break-before{syntax:'*';inherits:false}\
@property --break-after{syntax:'*';inherits:false}\
@property --break-inside{syntax:'*';inherits:false}\
@property --orphans{syntax:'*';inherits:true}\
@property --widows{syntax:'*';inherits:true}\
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
pub struct Uses {
    pub hyphens: bool,
    pub vertical: bool,
}

impl Uses {
    pub fn read(css: &str) -> Self {
        Self {
            hyphens: css.contains("hyphen"),
            vertical: ["vertical-rl", "vertical-lr", "tb-rl"]
                .iter()
                .any(|mode| css.contains(mode)),
        }
    }

    pub fn or(self, other: Self) -> Self {
        Self {
            hyphens: self.hyphens || other.hyphens,
            vertical: self.vertical || other.vertical,
        }
    }
}

pub fn rewrite(css: &str, align: Option<Align>) -> Cow<'_, str> {
    if !["break-", "hyphen", "-epub-", "orphans", "widows", "text-align"]
        .iter()
        .any(|word| css.contains(word))
    {
        return Cow::Borrowed(css);
    }
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len() + 64);
    let mut copied = 0;
    let mut at = 0;
    let mut declaration = true;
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
            }
            byte if byte.is_ascii_whitespace() => at += 1,
            byte if byte == b'-' || byte.is_ascii_alphabetic() => {
                let start = at;
                while at < bytes.len() && (bytes[at] == b'-' || bytes[at] == b'_' || bytes[at].is_ascii_alphanumeric())
                {
                    at += 1;
                }
                let name = css[start..at].to_ascii_lowercase();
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

pub fn rewrite_markup(markup: &str, align: Option<Align>) -> Cow<'_, str> {
    let lower = markup.to_ascii_lowercase();
    if !lower.contains("<style") && !lower.contains("style=") {
        return Cow::Borrowed(markup);
    }
    let mut out = String::with_capacity(markup.len());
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
        push_tag(&mut out, &markup[start..end], &lower[start..end], align);
        at = end;
        if lower[start..end].starts_with("<style") && !lower[start..end].ends_with("/>") {
            let close = lower[end..].find("</style").map_or(markup.len(), |n| end + n);
            out.push_str(&rewrite(&markup[end..close], align));
            at = close;
        }
    }
    out.push_str(&markup[at..]);
    Cow::Owned(out)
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

fn push_tag(out: &mut String, tag: &str, lower: &str, align: Option<Align>) {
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
        out.push_str(&rewrite(&tag[value + 1..end], align));
        at = end;
    }
    out.push_str(&tag[at..]);
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
