use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8};
use roxmltree::{Document, Node, ParsingOptions};

pub fn decode(bytes: &[u8]) -> String {
    let encoding = Encoding::for_bom(bytes)
        .map(|(encoding, _)| encoding)
        .or_else(|| declared_encoding(bytes))
        .unwrap_or(UTF_8);
    encoding.decode(bytes).0.into_owned()
}

fn declared_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.starts_with(&[0, b'<']) {
        return Some(encoding_rs::UTF_16BE);
    }
    if bytes.starts_with(&[b'<', 0]) {
        return Some(encoding_rs::UTF_16LE);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let label = if head.trim_start().starts_with("<?xml") {
        let head = &head[..head.find("?>")?];
        let rest = head[head.find("encoding")? + 8..]
            .trim_start()
            .strip_prefix('=')?
            .trim_start();
        let quote = rest.chars().next()?;
        rest[1..].split(quote).next()?.to_string()
    } else if let Some(rest) = head.strip_prefix("@charset \"") {
        rest.split('"').next()?.to_string()
    } else {
        head[head.find("charset=")? + 8..]
            .trim_start_matches(['"', '\''])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
            .collect()
    };
    Encoding::for_label(label.as_bytes()).filter(|e| *e != encoding_rs::UTF_16LE && *e != encoding_rs::UTF_16BE)
}

fn options<'a>() -> ParsingOptions<'a> {
    ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    }
}

pub fn prepare(text: &str) -> Option<Cow<'_, str>> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if Document::parse_with_options(text, options()).is_ok() {
        return Some(Cow::Borrowed(text));
    }
    let text = resolve_entities(text);
    Document::parse_with_options(&text, options())
        .is_ok()
        .then_some(Cow::Owned(text))
}

pub fn parse(text: &str) -> Option<Document<'_>> {
    Document::parse_with_options(text, options()).ok()
}

fn resolve_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest
            .char_indices()
            .skip(1)
            .take(33)
            .find(|(_, c)| !c.is_ascii_alphanumeric() && *c != '#')
            .filter(|(at, c)| *c == ';' && *at > 1)
            .map(|(at, _)| at + 1);
        let Some(end) = end else {
            out.push_str("&amp;");
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[..end];
        if entity.starts_with("&#") || matches!(entity, "&amp;" | "&lt;" | "&gt;" | "&quot;" | "&apos;") {
            out.push_str(entity);
        } else {
            let decoded = html_escape::decode_html_entities(entity);
            if decoded != entity {
                out.push_str(&decoded);
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    children(node, name).next()
}

pub fn children<'a, 'i: 'a>(node: Node<'a, 'i>, name: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children()
        .filter(move |n| n.is_element() && n.tag_name().name() == name)
}

pub fn text(node: Node) -> String {
    let mut out = String::new();
    for part in node.descendants() {
        if part.is_text() {
            out.push_str(part.text().unwrap_or_default());
        } else if let Some(alt) = part.attribute("alt").filter(|_| part.tag_name().name() == "img") {
            out.push_str(alt);
        }
    }
    collapse(&out)
}

pub fn collapse(text: &str) -> String {
    text.split([' ', '\t', '\n', '\r', '\u{c}'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn epub_types<'a>(node: Node<'a, '_>) -> impl Iterator<Item = &'a str> {
    node.attribute(("http://www.idpf.org/2007/ops", "type"))
        .unwrap_or_default()
        .split_ascii_whitespace()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_declared_and_detected_encodings() {
        assert_eq!(decode("<a>é</a>".as_bytes()), "<a>é</a>");
        assert_eq!(
            decode(b"<?xml version='1.0' encoding='ISO-8859-1'?><a>\xe9</a>")
                .chars()
                .rev()
                .nth(4),
            Some('é')
        );
        let utf16: Vec<u8> = "\u{feff}<a>é</a>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&utf16), "<a>é</a>");
        let utf16: Vec<u8> = "<a>é</a>".encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(decode(&utf16), "<a>é</a>");
    }

    #[test]
    fn repairs_unknown_entities() {
        let text = prepare("<a>x&nbsp;&amp;&eacute; R&D &bogus;</a>").unwrap();
        assert_eq!(parse(&text).unwrap().root_element().text(), Some("x\u{a0}&é R&D "));
        assert!(prepare("<a><b></a>").is_none());
    }
}
