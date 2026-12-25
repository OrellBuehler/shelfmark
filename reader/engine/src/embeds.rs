use blitz_dom::{BaseDocument, NodeId, parse_media_query};

use crate::book::Book;
use crate::container;
use crate::fixes::{all, name, rename, tag};
use crate::package::{self, SectionKind};

pub const DENSITY: &str = "data-density";
pub const MEDIA: &str = "data-media";
const PLAY: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24'%3E\
%3Ccircle cx='12' cy='12' r='12' fill='%23000' fill-opacity='.6'/%3E\
%3Cpath d='M9.5 7v10l8-5z' fill='%23fff'/%3E%3C/svg%3E";
pub const CONTROLS: &str = "\
img[data-media]{box-sizing:border-box;width:18em;max-width:100%!important;height:3em;padding:.5em;border-radius:1.5em;\
object-fit:contain;object-position:left;vertical-align:middle;background:rgba(128,128,128,.25)}";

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
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "jxl" => SectionKind::Image,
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

fn is_sound(path: &str, media_type: Option<&str>) -> bool {
    let extension = path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match media_type {
        Some(media_type) => matches!(
            media_type
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "audio/mpeg"
                | "audio/mp3"
                | "audio/mp4"
                | "audio/x-m4a"
                | "audio/aac"
                | "audio/ogg"
                | "audio/opus"
                | "audio/wav"
                | "audio/x-wav"
                | "application/ogg"
        ),
        None => matches!(
            extension.as_str(),
            "mp3" | "m4a" | "m4b" | "mp4" | "aac" | "opus" | "ogg" | "oga" | "wav"
        ),
    }
}

fn sound(doc: &BaseDocument, book: &Book, node: NodeId) -> Option<String> {
    let children = doc.get_node(node)?.children.iter().copied();
    let sources = children.filter(|child| doc.get_node(*child).is_some_and(|node| tag(node) == "source"));
    let base = container::path(doc.base_url())?;
    std::iter::once(node).chain(sources).find_map(|source| {
        let url = container::resolve(&base, &attribute(doc, source, "src")?)?;
        let path = book.container.find(&container::path(&url)?)?.to_string();
        let named = attribute(doc, source, "type");
        let media_type = book.package.types.get(&path).or(named.as_ref());
        is_sound(&path, media_type.map(String::as_str)).then_some(path)
    })
}

fn media(doc: &mut BaseDocument, book: &Book) {
    for node in all(doc, "canvas, video") {
        rename(doc, node, "media-fallback");
    }
    for node in all(doc, "audio") {
        let Some(path) = sound(doc, book, node) else {
            rename(doc, node, "media-fallback");
            continue;
        };
        let element = doc.get_node(node).and_then(|node| node.element_data());
        let is_shown = element.is_some_and(|element| {
            let mut attributes = element.attrs().iter();
            attributes.any(|attribute| matches!(&*attribute.name.local, "controls" | "autoplay"))
        });
        let title = attribute(doc, node, "aria-label").or_else(|| attribute(doc, node, "title"));
        rename(doc, node, "img");
        let mut mutator = doc.mutate();
        mutator.set_attribute(node, name(MEDIA), &path);
        mutator.set_attribute(node, name("src"), PLAY);
        mutator.set_attribute(node, name("alt"), title.as_deref().unwrap_or_default());
        if !is_shown {
            mutator.set_attribute(node, name("style"), "display:none");
        }
    }
}

pub fn apply(doc: &mut BaseDocument, book: &Book) {
    let scale = doc.viewport().scale();
    sources(doc, book, scale);
    objects(doc, book);
    media(doc, book);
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
