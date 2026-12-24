use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use chrono::{SecondsFormat, Utc};
use shelfmark_model::Metadata;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::Result;
use crate::book::{Block, Book, Figure, Inline, Shape};
use crate::review::{SAVED, Saved, digest};
use crate::style::{Script, Style};

const PART: usize = 120_000;
const NAMED_LEVELS: u8 = 3;
const SPREAD: f32 = 130.0;
pub(crate) const COVER: &str = "OEBPS/cover.jpg";

const CONTAINER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

const STYLE: &str = "body { margin: 0 5%; }
h1, h2, h3, h4 { line-height: 1.25; margin: 1.6em 0 0.6em; page-break-after: avoid; break-after: avoid; }
h1 { font-size: 1.8em; margin-top: 2em; }
h1 .label { font-size: 0.6em; }
h2 { font-size: 1.35em; }
h3 { font-size: 1.15em; }
h4 { font-size: 1em; }
p { margin: 0 0 0.8em; }
pre { font-size: 0.85em; line-height: 1.35; margin: 0 0 1em; text-align: left; white-space: pre-wrap; }
code { font-family: monospace; }
.large { font-size: 1.3em; line-height: 1.3; }
ul, ol { margin: 0 0 0.8em; padding-left: 1.4em; }
li { margin: 0 0 0.3em; }
aside { background-color: #f3efe6; border: 1px solid #d8cfbd; margin: 1em 0; padding: 0.8em 1em 0.2em; }
table { border-collapse: collapse; font-size: 0.9em; margin: 0 0 1em; width: 100%; }
th, td { border-bottom: 1px solid #999; padding: 0.4em; text-align: left; vertical-align: top; }
figure { break-inside: avoid; margin: 1em 0; page-break-inside: avoid; text-align: center; }
img { max-height: 95vh; max-width: 100%; object-fit: contain; }
figcaption { font-size: 0.9em; margin-top: 0.4em; }
.strip { break-inside: avoid; page-break-inside: avoid; }
.strip td { border: 0; padding: 0.2em; text-align: center; vertical-align: bottom; }
.strip img { width: 100%; }
nav ol { list-style: none; padding: 0; }
nav ol ol { padding-left: 1.2em; }
";

#[derive(Default)]
struct Part {
    pages: Vec<usize>,
    headings: Vec<(u8, String, String)>,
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

fn marked(text: &str, style: Style) -> String {
    let body = text.trim_start();
    let space = &text[..text.len() - body.len()];
    let mut tags = Vec::new();
    if style.bold {
        tags.push("b");
    }
    if style.italic {
        tags.push("i");
    }
    match style.script {
        Script::Raised => tags.push("sup"),
        Script::Lowered => tags.push("sub"),
        Script::Line => {}
    }
    if style.code {
        tags.push("code");
    }
    if tags.is_empty() && style.color.is_some() {
        tags.push("span");
    }
    let mut out = space.to_string();
    for (index, tag) in tags.iter().enumerate() {
        let _ = match style.color.filter(|_| index == 0) {
            Some(color) => write!(out, "<{tag} class=\"c{color}\">"),
            None => write!(out, "<{tag}>"),
        };
    }
    out.push_str(&escape(body));
    for tag in tags.iter().rev() {
        let _ = write!(out, "</{tag}>");
    }
    out
}

fn page_break(tag: &str, number: usize) -> String {
    format!(
        r#"<{tag} epub:type="pagebreak" role="doc-pagebreak" id="p{number}" aria-label="{number}"></{tag}>"#
    )
}

fn inlines(text: &[Inline]) -> String {
    text.iter()
        .map(|inline| match inline {
            Inline::Text(text, style) => marked(text, *style),
            Inline::Break => "<br/>".to_string(),
            Inline::Page(number) => page_break("span", *number),
        })
        .collect()
}

fn heading(text: &[Inline]) -> String {
    match text {
        [Inline::Text(label, _), Inline::Break, rest @ ..] => {
            format!(
                "<span class=\"label\">{}</span><br/>{}",
                escape(label),
                inlines(rest)
            )
        }
        _ => inlines(text),
    }
}

fn name(text: &[Inline]) -> String {
    text.iter()
        .map(|inline| match inline {
            Inline::Text(text, _) => text.as_str(),
            Inline::Break => ": ",
            Inline::Page(_) => "",
        })
        .collect()
}

fn table(rows: &[Vec<Vec<Inline>>], header: bool) -> String {
    let mut out = String::from("<table>\n");
    for (index, row) in rows.iter().enumerate() {
        let tag = if header && index == 0 { "th" } else { "td" };
        out.push_str("<tr>");
        for cell in row {
            let _ = write!(out, "<{tag}>{}</{tag}>", inlines(cell));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>");
    out
}

fn image(figure: &Figure, width: &str) -> String {
    format!(
        "<img src=\"images/{}.jpg\" alt=\"{}\"{width}/>",
        figure.picture + 1,
        escape(&figure.alt)
    )
}

fn figures(figures: &[Figure]) -> String {
    if let [figure] = figures {
        let width = (figure.width * SPREAD).clamp(25.0, 100.0) as u32 / 5 * 5;
        let width = format!(" style=\"width: {width}%\"");
        let caption = match figure.caption.is_empty() {
            true => String::new(),
            false => format!("<figcaption>{}</figcaption>", inlines(&figure.caption)),
        };
        return format!("<figure>{}{caption}</figure>", image(figure, &width));
    }
    let whole: f32 = figures.iter().map(|figure| figure.width).sum();
    let row = |cell: &dyn Fn(&Figure) -> String| {
        let cells = figures.iter().map(|figure| {
            let width = figure.width / whole * 100.0;
            format!("<td style=\"width: {width:.0}%\">{}</td>", cell(figure))
        });
        format!("<tr>{}</tr>\n", cells.collect::<String>())
    };
    let mut out = String::from("<table class=\"strip\" role=\"presentation\">\n");
    out.push_str(&row(&|figure| image(figure, "")));
    if figures.iter().any(|figure| !figure.caption.is_empty()) {
        out.push_str(&row(&|figure| inlines(&figure.caption)));
    }
    out.push_str("</table>");
    out
}

fn list(shape: &Shape) -> Option<&'static str> {
    match shape {
        Shape::Bullet => Some("ul"),
        Shape::Numbered(_) => Some("ol"),
        _ => None,
    }
}

fn wrap(body: &mut String, open: &mut Vec<&'static str>, block: Option<&Block>) {
    let boxed = block.is_some_and(|block| block.boxed);
    let wanted: Vec<&'static str> = boxed
        .then_some("aside")
        .into_iter()
        .chain(block.and_then(|block| list(&block.shape)))
        .collect();
    let same = open.iter().zip(&wanted).take_while(|(a, b)| a == b).count();
    for tag in open.drain(same..).rev() {
        let _ = writeln!(body, "</{tag}>");
    }
    for tag in wanted.into_iter().skip(same) {
        let _ = writeln!(body, "<{tag}>");
        open.push(tag);
    }
}

fn parts(book: &Book) -> Vec<Part> {
    let mut parts = vec![Part::default()];
    let mut open: Vec<&'static str> = Vec::new();
    let mut headings = 0;
    let mut breaks: Vec<usize> = Vec::new();
    for block in &book.blocks {
        if let Shape::Page(number) = block.shape {
            breaks.push(number);
            continue;
        }
        let part = parts.last_mut().expect("there is always a part");
        let long = part.body.len() > PART && (!breaks.is_empty() || block.id.is_some());
        let opens = matches!(block.shape, Shape::Heading(1));
        if (opens || long) && !part.body.is_empty() {
            wrap(&mut part.body, &mut open, None);
            parts.push(Part::default());
        }
        let part = parts.last_mut().expect("there is always a part");
        let inside = !breaks.is_empty() && !open.is_empty() && open.len() == 1 && block.boxed;
        if !breaks.is_empty() && !inside {
            wrap(&mut part.body, &mut open, None);
        }
        for number in breaks.drain(..) {
            part.pages.push(number);
            let _ = writeln!(part.body, "{}", page_break("div", number));
        }
        wrap(&mut part.body, &mut open, Some(block));
        for inline in &block.text {
            if let Inline::Page(number) = inline {
                part.pages.push(*number);
            }
        }
        let id = block
            .id
            .as_ref()
            .map(|id| format!(" id=\"{id}\""))
            .unwrap_or_default();
        let class = if block.large { " class=\"large\"" } else { "" };
        let text = inlines(&block.text);
        let _ = match &block.shape {
            Shape::Page(_) => Ok(()),
            Shape::Heading(level) => {
                headings += 1;
                let id = format!("h{headings}");
                let text = heading(&block.text);
                part.headings.push((*level, name(&block.text), id.clone()));
                writeln!(part.body, "<h{level} id=\"{id}\">{text}</h{level}>")
            }
            Shape::Paragraph => writeln!(part.body, "<p{id}{class}>{text}</p>"),
            Shape::Code => writeln!(
                part.body,
                "<pre{id}><code>{}</code></pre>",
                text.replace("<br/>", "\n")
            ),
            Shape::Bullet => writeln!(part.body, "<li{class}>{text}</li>"),
            Shape::Numbered(number) => {
                writeln!(part.body, "<li value=\"{number}\"{class}>{text}</li>")
            }
            Shape::Table { rows, header } => writeln!(part.body, "{}", table(rows, *header)),
            Shape::Pictures(shown) => writeln!(part.body, "{}", figures(shown)),
        };
    }
    let part = parts.last_mut().expect("there is always a part");
    wrap(&mut part.body, &mut open, None);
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

fn chapters(parts: &[Part]) -> Vec<(u8, String, String)> {
    let found: Vec<(u8, String, String)> = parts
        .iter()
        .enumerate()
        .flat_map(|(index, part)| {
            part.headings.iter().map(move |(level, name, id)| {
                (
                    *level,
                    name.clone(),
                    format!("part{}.xhtml#{id}", index + 1),
                )
            })
        })
        .filter(|(level, ..)| *level <= NAMED_LEVELS)
        .collect();
    if !found.is_empty() {
        return found;
    }
    parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let name = match (part.pages.first(), part.pages.last()) {
                (Some(first), Some(last)) if first != last => format!("Pages {first}–{last}"),
                (Some(first), _) => format!("Page {first}"),
                _ => format!("Part {}", index + 1),
            };
            (1, name, format!("part{}.xhtml", index + 1))
        })
        .collect()
}

fn navigation(parts: &[Part]) -> String {
    let mut body = String::from("<nav epub:type=\"toc\">\n");
    let mut open: Vec<u8> = Vec::new();
    for (level, name, link) in chapters(parts) {
        while open.len() > 1 && open[open.len() - 2] >= level {
            open.pop();
            body.push_str("</li>\n</ol>");
        }
        match open.last_mut() {
            Some(last) if *last >= level => {
                *last = level;
                body.push_str("</li>\n");
            }
            _ => {
                open.push(level);
                body.push_str("\n<ol>\n");
            }
        }
        let _ = write!(body, "<li><a href=\"{link}\">{}</a>", escape(&name));
    }
    body.push_str(&"</li>\n</ol>".repeat(open.len()));
    body.push_str("\n</nav>\n");
    if parts.iter().any(|part| !part.pages.is_empty()) {
        body.push_str("<nav epub:type=\"page-list\" hidden=\"hidden\">\n<ol>\n");
        for (index, part) in parts.iter().enumerate() {
            for number in &part.pages {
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

fn package(
    meta: &Metadata,
    title: &str,
    lang: &str,
    parts: usize,
    pictures: &[usize],
    cover: bool,
    listed: bool,
) -> String {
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
    for n in pictures.iter().map(|picture| picture + 1) {
        let _ = writeln!(
            out,
            "    <item id=\"image{n}\" href=\"images/{n}.jpg\" media-type=\"image/jpeg\"/>"
        );
    }
    for n in 1..=parts {
        let _ = writeln!(
            out,
            "    <item id=\"part{n}\" href=\"part{n}.xhtml\" media-type=\"application/xhtml+xml\"/>"
        );
    }
    out.push_str("  </manifest>\n  <spine>\n");
    if listed {
        out.push_str("    <itemref idref=\"nav\"/>\n");
    }
    for n in 1..=parts {
        let _ = writeln!(out, "    <itemref idref=\"part{n}\"/>");
    }
    out.push_str("  </spine>\n</package>\n");
    out
}

pub(crate) fn part(index: usize) -> String {
    format!("OEBPS/part{}.xhtml", index + 1)
}

pub(crate) fn picture(index: usize) -> String {
    format!("OEBPS/images/{}.jpg", index + 1)
}

pub(crate) fn write(
    dst: &Path,
    meta: &Metadata,
    book: &Book,
    cover: Option<&[u8]>,
    data: &mut dyn FnMut(usize) -> Result<Vec<u8>>,
) -> Result<()> {
    let title = escape(meta.title.as_deref().unwrap_or("Untitled"));
    let lang = escape(meta.languages.first().map_or("und", String::as_str));
    let parts = parts(book);
    let shown = book.blocks.iter().filter_map(|block| match &block.shape {
        Shape::Pictures(figures) => Some(figures.iter().map(|figure| figure.picture)),
        _ => None,
    });
    let pictures: Vec<usize> = shown.flatten().collect();
    let mut style = STYLE.to_string();
    for (index, [r, g, b]) in book.colors.iter().enumerate() {
        let _ = writeln!(style, ".c{index} {{ color: #{r:02x}{g:02x}{b:02x}; }}");
    }

    let mut zip = ZipWriter::new(BufWriter::new(File::create(dst)?));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    let package = package(
        meta,
        &title,
        &lang,
        parts.len(),
        &pictures,
        cover.is_some(),
        book.listed,
    );
    let navigation = document(&title, &lang, &navigation(&parts));
    for (name, text) in [
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", package.as_str()),
        ("OEBPS/nav.xhtml", navigation.as_str()),
        ("OEBPS/style.css", style.as_str()),
    ] {
        zip.start_file(name, deflated)?;
        zip.write_all(text.as_bytes())?;
    }
    if let Some(cover) = cover {
        zip.start_file(COVER, stored)?;
        zip.write_all(cover)?;
    }
    for &index in &pictures {
        zip.start_file(picture(index), stored)?;
        zip.write_all(&data(index)?)?;
    }
    let parts = parts.iter().map(|part| document(&title, &lang, &part.body));
    let parts: Vec<Vec<u8>> = parts.map(String::into_bytes).collect();
    for (index, data) in parts.iter().enumerate() {
        zip.start_file(part(index), deflated)?;
        zip.write_all(data)?;
    }
    let saved = Saved {
        digest: digest(parts.into_iter()),
        book: book.clone(),
    };
    zip.start_file(SAVED, deflated)?;
    zip.write_all(&serde_json::to_vec(&saved).map_err(std::io::Error::other)?)?;
    zip.finish()?.flush()?;
    Ok(())
}
