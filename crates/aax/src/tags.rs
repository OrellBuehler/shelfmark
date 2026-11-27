use std::fmt;
use std::path::Path;

use crate::error::{Error, Result};
use crate::mp4::{Name, Node, full_box, parse};
use crate::update::update;

const TONE: &str = "com.pilabor.tone";

#[derive(Clone, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub subtitle: Option<String>,
    pub authors: Vec<String>,
    pub narrators: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub release_date: Option<String>,
    pub description: Option<String>,
    pub asin: Option<String>,
    pub genres: Vec<String>,
    pub cover: Option<Vec<u8>>,
}

struct Size(usize);

impl fmt::Debug for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

impl fmt::Debug for Tags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cover = self.cover.as_ref().map(|c| Size(c.len()));
        f.debug_struct("Tags")
            .field("title", &self.title)
            .field("subtitle", &self.subtitle)
            .field("authors", &self.authors)
            .field("narrators", &self.narrators)
            .field("series", &self.series)
            .field("series_index", &self.series_index)
            .field("publisher", &self.publisher)
            .field("language", &self.language)
            .field("release_date", &self.release_date)
            .field("description", &self.description)
            .field("asin", &self.asin)
            .field("genres", &self.genres)
            .field("cover", &cover)
            .finish()
    }
}

pub fn write_tags(path: &Path, tags: &Tags) -> Result<()> {
    if tags.title.trim().is_empty() {
        return Err(Error::Invalid("the title is empty".into()));
    }
    let cover = tags.cover.as_deref().map(cover_item).transpose()?;
    update(path, |moov| {
        let ilst = ilst_mut(moov)?;
        fix_copyright(ilst);
        for item in items(tags) {
            put(ilst, item);
        }
        if let Some(item) = cover {
            put(ilst, item);
        }
        Ok(None)
    })
}

pub(crate) fn data_box(kind: u32, payload: &[u8]) -> Vec<u8> {
    let mut data = kind.to_be_bytes().to_vec();
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(payload);
    Node::leaf(b"data", data).to_bytes()
}

pub(crate) fn text_item(name: &Name, value: &str) -> Node {
    Node::leaf(name, data_box(1, value.as_bytes()))
}

fn freeform_item(mean: &str, name: &str, value: &str) -> Node {
    let mut payload = full_box(b"mean", mean.as_bytes()).to_bytes();
    payload.extend(full_box(b"name", name.as_bytes()).to_bytes());
    payload.extend(data_box(1, value.as_bytes()));
    Node::leaf(b"----", payload)
}

fn cover_item(bytes: &[u8]) -> Result<Node> {
    let kind = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        13
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        14
    } else {
        return Err(Error::Invalid(
            "the cover must be a JPEG or PNG image".into(),
        ));
    };
    Ok(Node::leaf(b"covr", data_box(kind, bytes)))
}

fn clean(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

fn joined(values: &[String], separator: &str) -> Option<String> {
    let kept: Vec<&str> = values
        .iter()
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .collect();
    (!kept.is_empty()).then(|| kept.join(separator))
}

fn items(tags: &Tags) -> Vec<Node> {
    let mut out = Vec::new();
    let mut text = |names: &[&Name], value: Option<&str>| {
        if let Some(v) = value {
            out.extend(names.iter().map(|n| text_item(n, v)));
        }
    };
    text(&[b"\xa9nam", b"\xa9alb"], clean(Some(&tags.title)));
    text(
        &[b"\xa9ART", b"aART"],
        joined(&tags.authors, "; ").as_deref(),
    );
    text(
        &[b"\xa9nrt", b"\xa9wrt"],
        joined(&tags.narrators, "; ").as_deref(),
    );
    text(&[b"\xa9pub"], clean(tags.publisher.as_deref()));
    text(&[b"rldt", b"\xa9day"], clean(tags.release_date.as_deref()));
    text(
        &[b"\xa9cmt", b"\xa9des", b"ldes"],
        clean(tags.description.as_deref()),
    );
    text(&[b"asin", b"CDEK"], clean(tags.asin.as_deref()));
    text(&[b"\xa9gen"], joined(&tags.genres, ", ").as_deref());
    let mut free = |name: &str, value: Option<&str>| {
        if let Some(v) = value {
            out.push(freeform_item(TONE, name, v));
        }
    };
    free("SUBTITLE", clean(tags.subtitle.as_deref()));
    free("PUBLISHER", clean(tags.publisher.as_deref()));
    free("LANGUAGE", clean(tags.language.as_deref()));
    free("AUDIBLE_ASIN", clean(tags.asin.as_deref()));
    free("SERIES", clean(tags.series.as_deref()));
    let part = tags
        .series_index
        .filter(|i| i.is_finite())
        .map(|i| i.to_string());
    free("PART", part.as_deref());
    out
}

fn freeform_key(item: &Node) -> Option<(Vec<u8>, Vec<u8>)> {
    let kids = parse(&item.data).ok()?;
    let part = |name: &Name| {
        Some(
            kids.iter()
                .find(|k| &k.name == name)?
                .data
                .get(4..)?
                .to_vec(),
        )
    };
    Some((part(b"mean")?, part(b"name")?))
}

fn same(a: &Node, b: &Node) -> bool {
    a.name == b.name && (&a.name != b"----" || freeform_key(a) == freeform_key(b))
}

fn put(ilst: &mut Node, item: Node) {
    let at = ilst.kids.iter().position(|k| same(k, &item));
    ilst.kids.retain(|k| !same(k, &item));
    match at {
        Some(i) => ilst.kids.insert(i, item),
        None => ilst.kids.push(item),
    }
}

fn item_text(item: &Node) -> Option<String> {
    let kids = parse(&item.data).ok()?;
    let data = kids.iter().find(|k| &k.name == b"data")?;
    if data.data.get(..4)? != [0, 0, 0, 1] {
        return None;
    }
    Some(String::from_utf8_lossy(data.data.get(8..)?).into_owned())
}

fn fix_copyright(ilst: &mut Node) {
    let Some(text) = ilst
        .kids
        .iter()
        .find(|k| &k.name == b"cprt")
        .and_then(item_text)
    else {
        return;
    };
    let fixed = text.replace("(P)", "\u{2117}").replace("&#169;", "\u{a9}");
    if fixed != text {
        put(ilst, text_item(b"cprt", &fixed));
    }
}

fn new_meta() -> Node {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(b"mdirappl");
    hdlr.extend_from_slice(&[0; 9]);
    Node::boxed(
        b"meta",
        vec![0; 4],
        vec![
            Node::leaf(b"hdlr", hdlr),
            Node::boxed(b"ilst", Vec::new(), Vec::new()),
        ],
    )
}

fn ilst_mut(moov: &mut Node) -> Result<&mut Node> {
    if moov.child(b"udta").is_none() {
        moov.kids.push(Node::boxed(b"udta", Vec::new(), Vec::new()));
    }
    let udta = moov.child_mut(b"udta").expect("udta exists");
    if !udta.data.is_empty() {
        return Err(Error::Corrupt("the udta box is malformed".into()));
    }
    if udta.child(b"meta").is_none() {
        udta.kids.push(new_meta());
    }
    let meta = udta.child_mut(b"meta").expect("meta exists");
    if meta.child(b"ilst").is_none() {
        meta.kids.push(Node::boxed(b"ilst", Vec::new(), Vec::new()));
    }
    Ok(meta.child_mut(b"ilst").expect("ilst exists"))
}
