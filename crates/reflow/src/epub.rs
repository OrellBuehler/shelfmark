use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use chrono::{SecondsFormat, Utc};
use shelfmark_model::Metadata;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::Result;
use crate::text::Page;

const PART: usize = 60_000;

const CONTAINER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

const STYLE: &str = "body { margin: 0 5%; }
h2 { font-size: 1.2em; line-height: 1.3; margin: 1.4em 0 0.6em; }
p { margin: 0 0 0.8em; }
nav ol { list-style: none; padding: 0; }
";

struct Part {
    first: usize,
    last: usize,
    body: String,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(' '),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn parts(pages: &[Page]) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        if parts.last().is_none_or(|part| part.body.len() > PART) {
            parts.push(Part {
                first: index,
                last: index,
                body: String::new(),
            });
        }
        let part = parts.last_mut().expect("a part was just added");
        part.last = index;
        if let Some(number) = page.number {
            let _ = writeln!(
                part.body,
                r#"<div epub:type="pagebreak" role="doc-pagebreak" id="p{number}" aria-label="{number}"></div>"#
            );
        }
        for block in &page.blocks {
            let tag = if block.heading { "h2" } else { "p" };
            let _ = writeln!(part.body, "<{tag}>{}</{tag}>", escape(&block.text));
        }
    }
    parts
}

fn document(title: &str, lang: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="{lang}" xml:lang="{lang}">
<head>
<title>{title}</title>
<link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
{body}</body>
</html>
"#
    )
}

fn navigation(pages: &[Page], parts: &[Part]) -> String {
    let mut body = String::from("<nav epub:type=\"toc\">\n<ol>\n");
    for (index, part) in parts.iter().enumerate() {
        let (first, last) = (part.first + 1, part.last + 1);
        let label = match first == last {
            true => format!("PDF page {first}"),
            false => format!("PDF pages {first}–{last}"),
        };
        let _ = writeln!(
            body,
            "<li><a href=\"part{}.xhtml\">{label}</a></li>",
            index + 1
        );
    }
    body.push_str("</ol>\n</nav>\n");
    if pages.iter().any(|page| page.number.is_some()) {
        body.push_str("<nav epub:type=\"page-list\" hidden=\"hidden\">\n<ol>\n");
        for (index, part) in parts.iter().enumerate() {
            for number in pages[part.first..=part.last]
                .iter()
                .filter_map(|p| p.number)
            {
                let _ = writeln!(
                    body,
                    "<li><a href=\"part{}.xhtml#p{number}\">{number}</a></li>",
                    index + 1
                );
            }
        }
        body.push_str("</ol>\n</nav>\n");
    }
    body
}

fn package(meta: &Metadata, title: &str, lang: &str, parts: usize, cover: bool) -> String {
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let id = match &meta.uuid {
        Some(uuid) => format!("urn:uuid:{}", escape(uuid)),
        None => format!("shelfmark:{}", Utc::now().timestamp_micros()),
    };
    let mut out = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id" xml:lang="{lang}">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">{id}</dc:identifier>
    <dc:title>{title}</dc:title>
    <dc:language>{lang}</dc:language>
    <meta property="dcterms:modified">{now}</meta>
"#
    );
    for author in &meta.authors {
        let _ = writeln!(out, "    <dc:creator>{}</dc:creator>", escape(author));
    }
    out.push_str(
        r#"  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="style" href="style.css" media-type="text/css"/>
"#,
    );
    if cover {
        out.push_str("    <item id=\"cover\" href=\"cover.jpg\" media-type=\"image/jpeg\" properties=\"cover-image\"/>\n");
    }
    for n in 1..=parts {
        let _ = writeln!(
            out,
            "    <item id=\"part{n}\" href=\"part{n}.xhtml\" media-type=\"application/xhtml+xml\"/>"
        );
    }
    out.push_str("  </manifest>\n  <spine>\n");
    for n in 1..=parts {
        let _ = writeln!(out, "    <itemref idref=\"part{n}\"/>");
    }
    out.push_str("  </spine>\n</package>\n");
    out
}

pub(crate) fn write(
    dst: &Path,
    meta: &Metadata,
    pages: &[Page],
    cover: Option<&[u8]>,
) -> Result<()> {
    let title = escape(meta.title.as_deref().unwrap_or("Untitled"));
    let lang = escape(meta.languages.first().map_or("und", String::as_str));
    let parts = parts(pages);

    let mut zip = ZipWriter::new(BufWriter::new(File::create(dst)?));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    let package = package(meta, &title, &lang, parts.len(), cover.is_some());
    let navigation = document(&title, &lang, &navigation(pages, &parts));
    for (name, text) in [
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", package.as_str()),
        ("OEBPS/nav.xhtml", navigation.as_str()),
        ("OEBPS/style.css", STYLE),
    ] {
        zip.start_file(name, deflated)?;
        zip.write_all(text.as_bytes())?;
    }
    if let Some(cover) = cover {
        zip.start_file("OEBPS/cover.jpg", stored)?;
        zip.write_all(cover)?;
    }
    for (index, part) in parts.iter().enumerate() {
        zip.start_file(format!("OEBPS/part{}.xhtml", index + 1), deflated)?;
        zip.write_all(document(&title, &lang, &part.body).as_bytes())?;
    }
    zip.finish()?.flush()?;
    Ok(())
}
