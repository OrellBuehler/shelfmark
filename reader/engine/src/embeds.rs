use blitz_dom::{BaseDocument, NodeId, parse_media_query};

use crate::book::Book;
use crate::container;
use crate::fixes::{all, name, tag};
use crate::package::{self, SectionKind};

pub const DENSITY: &str = "data-density";

struct Choice {
    href: String,
    density: f32,
}

fn attribute(doc: &BaseDocument, node: NodeId, name: &str) -> Option<String> {
    let element = doc.get_node(node)?.element_data()?;
    let attribute = element.attrs().iter().find(|a| &*a.name.local == name)?;
    Some(attribute.value.trim().to_string()).filter(|value| !value.is_empty())
}

fn kind(doc: &BaseDocument, book: &Book, href: &str, named: Option<&str>) -> SectionKind {
    let base = container::path(doc.base_url()).unwrap_or_default();
    let Some(url) = container::resolve(&base, href) else {
        return SectionKind::Unsupported;
    };
    if url.scheme() == "data" {
        return package::kind(url.path().split([';', ',']).next().unwrap_or_default());
    }
    let path = container::path(&url).map(|path| book.package.replacement(path));
    let Some(path) = path.filter(|path| book.container.find(path).is_some()) else {
        return SectionKind::Unsupported;
    };
    let extension = path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match book.package.types.get(&path).map(String::as_str).or(named) {
        Some(known) => package::kind(known),
        None => match extension.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" => SectionKind::Image,
            "svg" => SectionKind::Svg,
            "xhtml" | "html" | "htm" => SectionKind::Html,
            _ => SectionKind::Unsupported,
        },
    }
}

fn candidates(srcset: &str) -> Vec<(&str, &str)> {
    let mut rest = srcset;
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            return found;
        }
        let end = rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len());
        let (href, after) = rest.split_at(end);
        let bare = href.trim_end_matches(',');
        if bare.len() < href.len() {
            found.push((bare, ""));
            rest = after;
        } else {
            let end = after.find(',').unwrap_or(after.len());
            found.push((href, after[..end].trim()));
            rest = &after[end..];
        }
    }
}

fn slot(doc: &mut BaseDocument, sizes: &str) -> f32 {
    let (width, _) = doc.viewport().window_size;
    let width = width as f32 / doc.viewport().scale();
    let length = |text: &str| {
        let at = text.find(|c: char| c.is_ascii_alphabetic())?;
        let number: f32 = text[..at].trim().parse().ok()?;
        match &text[at..] {
            "vw" => Some(number / 100.0 * width),
            "em" | "rem" => Some(number * 16.0),
            "px" => Some(number),
            _ => None,
        }
    };
    for size in sizes.split(',').map(str::trim) {
        let (condition, last) = size.rsplit_once(char::is_whitespace).unwrap_or(("", size));
        if let Some(length) = length(last)
            && (condition.trim().is_empty() || parse_media_query(condition).matches(doc))
        {
            return length.max(1.0);
        }
    }
    width
}

fn choose(doc: &mut BaseDocument, book: &Book, srcset: &str, sizes: &str, scale: f32) -> Option<Choice> {
    let slot = slot(doc, sizes);
    let mut choices: Vec<Choice> = candidates(srcset)
        .into_iter()
        .filter(|(href, _)| matches!(kind(doc, book, href, None), SectionKind::Image | SectionKind::Svg))
        .filter_map(|(href, descriptor)| {
            let density = match descriptor.strip_suffix('w') {
                Some(width) => width.parse::<f32>().ok()? / slot,
                None if descriptor.is_empty() => 1.0,
                None => descriptor.strip_suffix('x')?.parse().ok()?,
            };
            (density > 0.0).then(|| Choice {
                href: href.to_string(),
                density,
            })
        })
        .collect();
    choices.sort_by(|a, b| a.density.total_cmp(&b.density));
    let best = choices.iter().position(|choice| choice.density >= scale);
    let best = best.or(choices.len().checked_sub(1))?;
    Some(choices.swap_remove(best))
}

fn sources(doc: &mut BaseDocument, book: &Book, scale: f32) {
    for image in all(doc, "picture > img, img[srcset]") {
        let mut offers = Vec::new();
        if let Some(parent) = doc.get_node(image).and_then(|node| node.parent_node())
            && tag(parent) == "picture"
        {
            let before = parent.children.iter().take_while(|child| **child != image);
            offers.extend(before.filter(|child| doc.get_node(**child).is_some_and(|node| tag(node) == "source")));
        }
        offers.push(image);
        let choice = offers.into_iter().find_map(|offer| {
            let get = |name: &str| attribute(doc, offer, name);
            let (srcset, sizes, media, named) = (get("srcset")?, get("sizes"), get("media"), get("type"));
            if offer != image {
                let known = named.is_none_or(|named| {
                    let kind = package::kind(&named.to_ascii_lowercase());
                    matches!(kind, SectionKind::Image | SectionKind::Svg)
                });
                if !known || media.is_some_and(|media| !parse_media_query(&media).matches(doc)) {
                    return None;
                }
            }
            choose(doc, book, &srcset, sizes.as_deref().unwrap_or_default(), scale)
        });
        if let Some(choice) = choice {
            let mut mutator = doc.mutate();
            mutator.set_attribute(image, name(DENSITY), &choice.density.to_string());
            mutator.set_attribute(image, name("src"), &choice.href);
        }
    }
}

fn rename(doc: &mut BaseDocument, node: NodeId, name: &str) {
    if let Some(element) = doc.get_node_mut(node).and_then(|node| node.element_data_mut()) {
        element.name.local = name.into();
    }
}

fn objects(doc: &mut BaseDocument, book: &Book) {
    for node in all(doc, "object, embed") {
        let source = attribute(doc, node, "data").or_else(|| attribute(doc, node, "src"));
        let named = attribute(doc, node, "type");
        let kind = source.as_deref().map(|href| kind(doc, book, href, named.as_deref()));
        let (Some(href), Some(kind)) = (source, kind) else {
            continue;
        };
        let element = match kind {
            SectionKind::Image | SectionKind::Svg => "img",
            SectionKind::Html => "iframe",
            SectionKind::Unsupported => continue,
        };
        rename(doc, node, element);
        doc.mutate().set_attribute(node, name("src"), &href);
    }
}

fn media(doc: &mut BaseDocument) {
    for node in all(doc, "canvas, video, audio") {
        rename(doc, node, "media-fallback");
    }
}

pub fn apply(doc: &mut BaseDocument, book: &Book) {
    let scale = doc.viewport().scale();
    sources(doc, book, scale);
    objects(doc, book);
    media(doc);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_srcset() {
        assert_eq!(candidates("a.png"), [("a.png", "")]);
        assert_eq!(
            candidates(" a,b.png 1x,\n c.png  2x , d.png,e.png 300w"),
            [("a,b.png", "1x"), ("c.png", "2x"), ("d.png,e.png", "300w")]
        );
        assert_eq!(
            candidates("data:image/png;base64,AA 1x, b.png, "),
            [("data:image/png;base64,AA", "1x"), ("b.png", "")]
        );
    }
}
