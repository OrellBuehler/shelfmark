use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use shelfmark_model::Metadata;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::convert::{exth_meta, now_utc};
use crate::cut::{self, Page, Shape, in_parallel};
use crate::dom::{self, Elem, Node, escape_attr, escape_text};
use crate::epub::{Epub, TocNode, collapse};
use crate::error::{Result, internal};
use crate::image;
use crate::util::resolve_href;
use crate::writer::ExthMeta;

const MIN_PAGES: usize = 8;
const TEXT_PER_PAGE: usize = 20;
const TEXT_LIMIT: usize = 4000;
const BATCH: usize = 32;
const COVER: &str = "images/cover.jpg";
const CONTAINER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>
"#;
const CSS: &str = "html, body, main { margin: 0; padding: 0; }
main { display: block; }
div { margin: 0; padding: 0; text-align: center; text-indent: 0; page-break-inside: avoid; break-inside: avoid; }
.page { page-break-inside: auto; break-inside: auto; }
img { display: block; margin: 0 auto; height: auto; vertical-align: bottom; }
p { margin: 0.5em 0; }
";

enum Part {
    Picture(String),
    Text(String),
}

#[derive(Default)]
struct Content {
    parts: Vec<Part>,
    anchors: HashMap<(String, String), usize>,
    text: usize,
}

pub struct PagePictures {
    epub: Epub,
    content: Content,
    shape: Shape,
}

#[derive(Default)]
struct Doc {
    body: Vec<u8>,
    ends: bool,
}

fn read_content(epub: &mut Epub) -> Result<Option<Content>> {
    let mut content = Content::default();
    for i in epub.spine.clone() {
        let href = epub.items[i].href.clone();
        let root = dom::parse(&epub.read(&href)?);
        content
            .anchors
            .insert((href.clone(), String::new()), content.parts.len());
        if let Some(body) = root.first("body") {
            let mut text = String::new();
            collect(body, &href, &mut content, &mut text);
            flush(&mut content, &mut text);
        }
        if content.text > TEXT_LIMIT {
            return Ok(None);
        }
    }
    Ok(Some(content))
}

fn flush(content: &mut Content, text: &mut String) {
    let line = collapse(text);
    text.clear();
    if !line.is_empty() {
        content.text += line.chars().count();
        content.parts.push(Part::Text(line));
    }
}

fn collect(e: &Elem, doc: &str, content: &mut Content, text: &mut String) {
    for id in [e.attr("id"), e.attr("name")].into_iter().flatten() {
        let next = content.parts.len();
        content
            .anchors
            .entry((doc.to_string(), id.to_string()))
            .or_insert(next);
    }
    for node in &e.children {
        let child = match node {
            Node::Text(t) => {
                text.push_str(t);
                continue;
            }
            Node::Elem(child) => child,
        };
        let source = match child.lname().as_str() {
            "script" | "style" => continue,
            "a" | "b" | "em" | "i" | "small" | "span" | "strong" | "sub" | "sup" | "u" => {
                collect(child, doc, content, text);
                continue;
            }
            "img" => child.attr("src"),
            "image" => child.attr_local("href"),
            _ => None,
        };
        flush(content, text);
        if let Some((href, _)) = source.and_then(|s| resolve_href(doc, s)) {
            content.parts.push(Part::Picture(href));
        }
        collect(child, doc, content, text);
        flush(content, text);
    }
}

pub fn page_pictures(src: &Path) -> Result<Option<PagePictures>> {
    let mut epub = Epub::open(src)?;
    if epub.rtl {
        return Ok(None);
    }
    let Some(content) = read_content(&mut epub)? else {
        return Ok(None);
    };
    let pictures: Vec<&String> = content
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Picture(href) => Some(href),
            Part::Text(_) => None,
        })
        .collect();
    if pictures.len() < MIN_PAGES || content.text > pictures.len() * TEXT_PER_PAGE {
        return Ok(None);
    }
    let sample = cut::sample(pictures.len())
        .into_iter()
        .map(|i| epub.read(pictures[i]))
        .collect::<Result<Vec<_>>>()?;
    Ok(cut::shape(&sample).map(|shape| PagePictures {
        epub,
        content,
        shape,
    }))
}

struct Book {
    zip: ZipWriter<BufWriter<File>>,
    names: Vec<String>,
}

impl Book {
    fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let picture = name.starts_with("images/");
        let method = if picture || self.names.is_empty() {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default().compression_method(method);
        self.zip.start_file(name, options)?;
        self.zip.write_all(data)?;
        self.names.push(name.to_string());
        Ok(())
    }
}

fn doc_name(n: usize) -> String {
    format!("text-{:04}.xhtml", n + 1)
}

fn text(s: &str) -> String {
    let mut out = Vec::new();
    escape_text(s, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn attr(s: &str) -> String {
    let mut out = Vec::new();
    escape_attr(s, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn wrap(title: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head><body>{body}</body></html>\n",
        text(title)
    )
}

impl PagePictures {
    pub fn write(mut self, dst: &Path, meta: &Metadata, cover: Option<&[u8]>) -> Result<()> {
        let meta = exth_meta(&self.epub, meta, dst);
        let made = File::create(dst)
            .map_err(Into::into)
            .and_then(|file| self.write_book(file, &meta, cover));
        if made.is_err() {
            let _ = std::fs::remove_file(dst);
        }
        made
    }

    fn cover_picture(&self) -> Option<String> {
        let id = self.epub.cover_id.as_deref();
        let items = self.epub.items.iter();
        items
            .filter(|i| i.media_type.starts_with("image/"))
            .find(|i| i.properties.iter().any(|p| p == "cover-image") || Some(i.id.as_str()) == id)
            .map(|i| i.href.clone())
    }

    fn write_book(&mut self, file: File, meta: &ExthMeta, cover: Option<&[u8]>) -> Result<()> {
        let mut book = Book {
            zip: ZipWriter::new(BufWriter::new(file)),
            names: Vec::new(),
        };
        book.add("mimetype", b"application/epub+zip")?;
        book.add("META-INF/container.xml", CONTAINER.as_bytes())?;
        book.add("style.css", CSS.as_bytes())?;
        let own = self.cover_picture();
        let cover = cover.and_then(image::process_cover).or_else(|| {
            let own = self.epub.read(own.as_deref()?).ok()?;
            image::process_cover(&own)
        });
        if let Some(cover) = &cover {
            book.add(COVER, cover)?;
        }
        let own = own.filter(|_| cover.is_some());

        let parts = std::mem::take(&mut self.content.parts);
        let mut chapters = HashSet::new();
        self.chapters(&self.epub.toc, &mut chapters);
        let mut docs: Vec<Doc> = Vec::new();
        let mut places: Vec<Option<usize>> = vec![None; parts.len()];
        let mut cover_doc = None;
        for (batch, chunk) in parts.chunks(BATCH).enumerate() {
            let raw = chunk
                .iter()
                .map(|part| match part {
                    Part::Picture(href) if Some(href) != own.as_ref() => {
                        self.epub.read(href).map(Some)
                    }
                    _ => Ok(None),
                })
                .collect::<Result<Vec<_>>>()?;
            let pages = in_parallel(&raw, |data| {
                data.as_ref().map(|data| cut::cut_page(data, &self.shape))
            });
            for (i, (part, page)) in chunk.iter().zip(pages).enumerate() {
                let at = batch * BATCH + i;
                let is_cover = matches!(part, Part::Picture(href) if Some(href) == own.as_ref());
                let (body, starts, ends) = match (part, page) {
                    (Part::Text(line), _) => (format!("<p>{}</p>\n", text(line)), false, false),
                    (Part::Picture(href), Some(page)) => {
                        let page = page
                            .ok_or_else(|| internal(format!("{href} is not a readable picture")))?;
                        let body = add_page(&mut book, at, &page)?;
                        (body, page.starts_low, page.ends_high)
                    }
                    (Part::Picture(_), None) => (figure(COVER, 90), true, true),
                };
                if body.is_empty() {
                    continue;
                }
                if starts || chapters.contains(&at) || docs.last().is_none_or(|doc| doc.ends) {
                    docs.push(Doc::default());
                }
                places[at] = Some(docs.len() - 1);
                if is_cover {
                    cover_doc.get_or_insert(docs.len() - 1);
                }
                if let Some(doc) = docs.last_mut() {
                    doc.body.extend_from_slice(
                        format!("<div class=\"page\" id=\"p{}\">\n{body}</div>\n", at + 1)
                            .as_bytes(),
                    );
                    doc.ends = ends;
                }
            }
        }
        for (n, doc) in docs.iter().enumerate() {
            let body = String::from_utf8_lossy(&doc.body);
            let page = wrap(&meta.title, &format!("<main>\n{body}</main>"));
            book.add(&doc_name(n), page.as_bytes())?;
        }

        let toc = self.toc(&self.epub.toc, &places);
        let mut list = String::new();
        nav_list(&toc, &mut list);
        if list.is_empty() {
            list = format!(
                "<ol><li><a href=\"{}\">{}</a></li></ol>",
                doc_name(0),
                text(&meta.title)
            );
        }
        let nav = format!("<nav epub:type=\"toc\" id=\"toc\">{list}</nav>");
        book.add("nav.xhtml", wrap(&meta.title, &nav).as_bytes())?;
        book.add("toc.ncx", ncx(&toc, meta).as_bytes())?;
        let opf = opf(&book.names, docs.len(), meta, cover_doc);
        book.add("content.opf", opf.as_bytes())?;
        book.zip.finish()?.flush()?;
        Ok(())
    }

    fn part_at(&self, (href, id): &(String, String)) -> Option<usize> {
        let anchors = &self.content.anchors;
        anchors
            .get(&(href.clone(), id.clone()))
            .or_else(|| anchors.get(&(href.clone(), String::new())))
            .copied()
    }

    fn chapters(&self, nodes: &[TocNode], out: &mut HashSet<usize>) {
        for node in nodes {
            out.extend(node.target.as_ref().and_then(|t| self.part_at(t)));
            self.chapters(&node.children, out);
        }
    }

    fn toc(&self, nodes: &[TocNode], places: &[Option<usize>]) -> Vec<Entry> {
        let mut out = Vec::new();
        for node in nodes {
            let children = self.toc(&node.children, places);
            let target = node.target.as_ref().and_then(|t| self.part_at(t));
            let found = target.and_then(|from| {
                let place = |at: usize| Some((at, places[at]?));
                (from..places.len()).find_map(place)
            });
            match found {
                Some((at, doc)) if !node.title.is_empty() => out.push(Entry {
                    title: node.title.clone(),
                    href: format!("{}#p{}", doc_name(doc), at + 1),
                    children,
                }),
                _ => out.extend(children),
            }
        }
        out
    }
}

struct Entry {
    title: String,
    href: String,
    children: Vec<Entry>,
}

fn figure(name: &str, percent: u32) -> String {
    format!("<div><img src=\"{name}\" alt=\"\" style=\"width: {percent}%\"/></div>\n")
}

fn add_page(book: &mut Book, at: usize, page: &Page) -> Result<String> {
    let mut body = String::new();
    for (n, piece) in page.pieces.iter().enumerate() {
        let name = format!("images/{:04}-{:02}.{}", at + 1, n + 1, piece.ext);
        book.add(&name, &piece.data)?;
        body.push_str(&figure(&name, piece.percent));
    }
    Ok(body)
}

fn nav_list(entries: &[Entry], out: &mut String) {
    if entries.is_empty() {
        return;
    }
    out.push_str("<ol>");
    for entry in entries {
        out.push_str(&format!(
            "<li><a href=\"{}\">{}</a>",
            entry.href,
            text(&entry.title)
        ));
        nav_list(&entry.children, out);
        out.push_str("</li>");
    }
    out.push_str("</ol>");
}

fn ncx_points(entries: &[Entry], order: &mut usize, out: &mut String) {
    for entry in entries {
        *order += 1;
        out.push_str(&format!(
            "<navPoint id=\"n{order}\" playOrder=\"{order}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>",
            text(&entry.title),
            entry.href
        ));
        ncx_points(&entry.children, order, out);
        out.push_str("</navPoint>");
    }
}

fn ncx(toc: &[Entry], meta: &ExthMeta) -> String {
    let mut points = String::new();
    ncx_points(toc, &mut 0, &mut points);
    if points.is_empty() {
        let start = Entry {
            title: meta.title.clone(),
            href: doc_name(0),
            children: Vec::new(),
        };
        ncx_points(&[start], &mut 0, &mut points);
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"urn:uuid:{}\"/></head><docTitle><text>{}</text></docTitle><navMap>{points}</navMap></ncx>\n",
        attr(&meta.uuid),
        text(&meta.title)
    )
}

fn opf(names: &[String], docs: usize, meta: &ExthMeta, cover: Option<usize>) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"uid\">urn:uuid:{}</dc:identifier>\n<dc:title>{}</dc:title>\n",
        text(&meta.uuid),
        text(&meta.title)
    );
    let mut dc = |name: &str, value: &str| {
        out.push_str(&format!("<dc:{name}>{}</dc:{name}>\n", text(value)));
    };
    dc("language", meta.language.as_deref().unwrap_or("und"));
    dc("date", &meta.pubdate);
    meta.authors.iter().for_each(|a| dc("creator", a));
    meta.subjects.iter().for_each(|s| dc("subject", s));
    meta.publisher.iter().for_each(|p| dc("publisher", p));
    meta.description.iter().for_each(|d| dc("description", d));
    meta.isbn
        .iter()
        .for_each(|i| dc("identifier", &format!("urn:isbn:{i}")));
    if let Some((series, index)) = &meta.series {
        out.push_str(&format!(
            "<meta name=\"calibre:series\" content=\"{}\"/>\n<meta name=\"calibre:series_index\" content=\"{index}\"/>\n",
            attr(series)
        ));
    }
    let has_cover = names.iter().any(|n| n == COVER);
    if has_cover {
        out.push_str("<meta name=\"cover\" content=\"cover\"/>\n");
    }
    out.push_str(&format!(
        "<meta property=\"dcterms:modified\">{}</meta>\n</metadata>\n<manifest>\n",
        now_utc()
    ));
    for (n, name) in names.iter().enumerate() {
        let (id, kind, properties) = match name.as_str() {
            "mimetype" | "META-INF/container.xml" => continue,
            COVER => (
                "cover".to_string(),
                "image/jpeg",
                " properties=\"cover-image\"",
            ),
            "nav.xhtml" => (
                "nav".to_string(),
                "application/xhtml+xml",
                " properties=\"nav\"",
            ),
            "toc.ncx" => ("ncx".to_string(), "application/x-dtbncx+xml", ""),
            "style.css" => ("css".to_string(), "text/css", ""),
            _ if name.ends_with(".xhtml") => (
                name.trim_end_matches(".xhtml").to_string(),
                "application/xhtml+xml",
                "",
            ),
            _ if name.ends_with(".png") => (format!("i{n}"), "image/png", ""),
            _ => (format!("i{n}"), "image/jpeg", ""),
        };
        out.push_str(&format!(
            "<item id=\"{id}\" href=\"{name}\" media-type=\"{kind}\"{properties}/>\n"
        ));
    }
    out.push_str("</manifest>\n<spine toc=\"ncx\">\n");
    for n in 0..docs {
        out.push_str(&format!(
            "<itemref idref=\"{}\"/>\n",
            doc_name(n).trim_end_matches(".xhtml")
        ));
    }
    out.push_str("</spine>\n");
    if let Some(doc) = cover {
        out.push_str(&format!(
            "<guide><reference type=\"cover\" title=\"Cover\" href=\"{}\"/></guide>\n",
            doc_name(doc)
        ));
    }
    out.push_str("</package>\n");
    out
}
