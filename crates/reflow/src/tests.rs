use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use roxmltree::{Document, ParsingOptions};
use sha2::{Digest, Sha256};
use shelfmark_model::Metadata;
use zip::ZipArchive;

use crate::text::{Area, Block, Kind, Line, Page, Rect, Scan, pages};
use crate::{Error, epub, files, pdf};

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect { x0, y0, x1, y1 }
}

fn area(kind: Kind, ordered: bool, rect: Rect) -> Area {
    Area {
        rect,
        kind,
        ordered,
    }
}

fn line(text: &str, x: f32, y: f32) -> Line {
    sure(text, x, y, 0.99)
}

fn sure(text: &str, x: f32, y: f32, confidence: f32) -> Line {
    Line {
        rect: rect(x, y, x + 100.0, y + 10.0),
        text: text.into(),
        confidence,
    }
}

fn texts(page: &Page) -> Vec<&str> {
    page.blocks.iter().map(|b| b.text.as_str()).collect()
}

fn one(areas: Vec<Area>, lines: Vec<Line>) -> Page {
    pages(vec![Scan { areas, lines }]).remove(0)
}

#[test]
fn lines_become_paragraphs_in_reading_order() {
    let page = one(
        vec![
            area(Kind::Heading, true, rect(0.0, 0.0, 300.0, 20.0)),
            area(Kind::Text, true, rect(0.0, 30.0, 120.0, 100.0)),
            area(Kind::Text, true, rect(150.0, 30.0, 300.0, 100.0)),
        ],
        vec![
            line("right column", 160.0, 40.0),
            line("ond line with a well-", 5.0, 52.0),
            line("The first line has a sec-", 5.0, 40.0),
            line("Known over-", 5.0, 64.0),
            line("the-top name", 5.0, 76.0),
            line("Title", 5.0, 5.0),
        ],
    );
    assert_eq!(
        page.blocks,
        [
            Block {
                heading: true,
                text: "Title".into()
            },
            Block {
                heading: false,
                text: "The first line has a second line with a well-Known over-the-top name".into()
            },
            Block {
                heading: false,
                text: "right column".into()
            },
        ]
    );
}

#[test]
fn pieces_of_one_row_are_joined_from_left_to_right() {
    let page = one(
        vec![area(Kind::Text, true, rect(0.0, 0.0, 400.0, 50.0))],
        vec![
            line("name", 210.0, 11.0),
            line("the", 105.0, 13.0),
            line("Of", 0.0, 12.0),
            line("rose", 0.0, 26.0),
        ],
    );
    assert_eq!(texts(&page), ["Of the name rose"]);
}

#[test]
fn text_without_a_place_in_the_order_goes_below_what_is_above_it() {
    let page = one(
        vec![
            area(Kind::Text, true, rect(0.0, 20.0, 120.0, 40.0)),
            area(Kind::Text, true, rect(150.0, 20.0, 300.0, 40.0)),
            area(Kind::Text, false, rect(0.0, 60.0, 120.0, 80.0)),
        ],
        vec![
            line("left", 0.0, 25.0),
            line("right", 160.0, 25.0),
            line("note", 0.0, 65.0),
            line("outside", 160.0, 100.0),
            line("top", 0.0, 0.0),
        ],
    );
    assert_eq!(texts(&page), ["top", "left", "note", "right", "outside"]);
}

#[test]
fn noise_and_unsure_words_in_pictures_are_left_out() {
    let page = one(
        vec![
            area(Kind::Picture, true, rect(0.0, 0.0, 300.0, 100.0)),
            area(Kind::Text, true, rect(0.0, 0.0, 300.0, 200.0)),
        ],
        vec![sure("caption", 0.0, 150.0, 0.5), sure("~", 0.0, 170.0, 0.1)],
    );
    assert_eq!(texts(&page), ["caption"]);
    let page = one(
        vec![area(Kind::Picture, true, rect(0.0, 0.0, 300.0, 100.0))],
        vec![sure("SIGN", 0.0, 10.0, 0.98), sure("nn", 0.0, 30.0, 0.7)],
    );
    assert_eq!(texts(&page), ["SIGN"]);
}

fn numbered(number: &str, foot: &str) -> Scan {
    Scan {
        areas: vec![
            area(Kind::Text, true, rect(0.0, 0.0, 300.0, 50.0)),
            area(Kind::Running, false, rect(0.0, 80.0, 120.0, 100.0)),
            area(Kind::Number, false, rect(150.0, 80.0, 300.0, 100.0)),
        ],
        lines: vec![
            line("body", 0.0, 10.0),
            line(foot, 0.0, 85.0),
            line(number, 160.0, 85.0),
        ],
    }
}

#[test]
fn page_numbers_and_repeated_running_heads_leave_the_text() {
    let pages = pages(vec![
        numbered("", "Chapter 1"),
        numbered("1", "THE BOOK"),
        numbered("2", "The  Book"),
        numbered("8", "THE BO OK"),
        numbered("4", "Chapter 2"),
    ]);
    assert_eq!(
        pages.iter().map(|p| p.number).collect::<Vec<_>>(),
        [None, Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(texts(&pages[0]), ["body", "Chapter 1"]);
    assert_eq!(texts(&pages[1]), ["body"]);
    assert_eq!(texts(&pages[3]), ["body"]);
    assert_eq!(texts(&pages[4]), ["body", "Chapter 2"]);
}

#[test]
fn an_article_keeps_the_page_numbers_of_its_journal() {
    let found = pages(vec![
        numbered("107", "a"),
        numbered("1O8", "b"),
        numbered("109", "c"),
    ]);
    assert_eq!(
        found.iter().map(|p| p.number).collect::<Vec<_>>(),
        [Some(107), Some(108), Some(109)]
    );
}

#[test]
fn page_numbers_that_do_not_agree_are_ignored() {
    let found = pages(vec![
        numbered("7", "a"),
        numbered("1", "b"),
        numbered("1", "c"),
    ]);
    assert!(found.iter().all(|p| p.number.is_none()));
}

fn book(count: usize) -> Vec<Page> {
    (0..count)
        .map(|n| Page {
            number: n.checked_sub(1),
            blocks: vec![
                Block {
                    heading: true,
                    text: format!("Rule {n} & <more>"),
                },
                Block {
                    heading: false,
                    text: "Say \u{1}\"thank you\". ".repeat(300),
                },
            ],
        })
        .map(|page| Page {
            number: page.number.filter(|&n| n > 0),
            ..page
        })
        .collect()
}

fn parse(xml: &str) -> Document<'_> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(xml, options).unwrap()
}

fn read(path: &Path) -> HashMap<String, Vec<u8>> {
    let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|index| {
            let mut file = zip.by_index(index).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            (file.name().unwrap().to_string(), data)
        })
        .collect()
}

#[test]
fn the_epub_lists_its_parts_and_pages_and_converts_to_azw3() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    let meta = Metadata {
        title: Some("Cats & Dogs".into()),
        authors: vec!["A < B".into()],
        languages: vec!["eng".into()],
        uuid: Some("00000000-0000-4000-8000-000000000001".into()),
        ..Metadata::default()
    };
    let cover = pdf::jpeg(&image::RgbImage::from_pixel(
        60,
        90,
        image::Rgb([200, 30, 30]),
    ))
    .unwrap();
    epub::write(&path, &meta, &book(30), Some(&cover)).unwrap();

    let raw = fs::read(&path).unwrap();
    assert_eq!(&raw[30..58], b"mimetypeapplication/epub+zip");
    let files = read(&path);
    let text = |name: &str| String::from_utf8(files[name].clone()).unwrap();
    let package = text("OEBPS/content.opf");
    let package = parse(&package);
    let items: Vec<String> = package
        .descendants()
        .filter(|n| n.has_tag_name(("http://www.idpf.org/2007/opf", "item")))
        .filter_map(|n| n.attribute("href").map(str::to_string))
        .collect();
    assert_eq!(
        items,
        [
            "nav.xhtml",
            "style.css",
            "cover.jpg",
            "part1.xhtml",
            "part2.xhtml",
            "part3.xhtml",
            "part4.xhtml"
        ]
    );
    assert_eq!(files.len(), items.len() + 3);
    let navigation = text("OEBPS/nav.xhtml");
    let navigation = parse(&navigation);
    let mut links = 0;
    for link in navigation
        .descendants()
        .filter(|n| n.tag_name().name() == "a")
        .filter_map(|n| n.attribute("href"))
    {
        let (file, id) = link.split_once('#').unwrap_or((link, ""));
        let part = text(&format!("OEBPS/{file}"));
        let part = parse(&part);
        assert!(id.is_empty() || part.descendants().any(|n| n.attribute("id") == Some(id)));
        links += 1;
    }
    assert_eq!(links, 4 + 28);
    let first = text("OEBPS/part1.xhtml");
    let first = parse(&first);
    let heading = first
        .descendants()
        .find(|n| n.tag_name().name() == "h2")
        .unwrap();
    assert_eq!(heading.text(), Some("Rule 0 & <more>"));

    let azw3 = dir.path().join("book.azw3");
    shelfmark_convert::epub_to_azw3(&path, &azw3, &meta, None).unwrap();
    assert!(fs::metadata(azw3).unwrap().len() > 10_000);
}

#[test]
fn a_download_with_a_wrong_checksum_is_refused_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let missing = files::missing(dir.path());
    assert_eq!(missing.len(), 4 + usize::from(files::supported()));
    let part = dir.path().join("part");
    fs::write(&part, b"something else").unwrap();
    for file in &missing {
        fs::write(&part, b"something else").unwrap();
        assert!(matches!(
            files::install(dir.path(), file, &part),
            Err(Error::Checksum(name)) if name == file.name
        ));
        assert!(!part.exists());
    }
    assert_eq!(files::missing(dir.path()).len(), missing.len());
}

#[test]
fn only_files_that_are_no_longer_needed_are_swept() {
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join(files::LAYOUT);
    let old = dir.path().join("libonnxruntime-1.0.0.so");
    let part = dir.path().join(format!("{}.part", files::RECOGNITION));
    fs::write(&kept, b"x").unwrap();
    fs::write(&part, b"x").unwrap();
    fs::write(&old, b"x").unwrap();
    files::sweep(dir.path());
    assert!(kept.exists());
    assert!(part.exists());
    assert!(!old.exists());
}

#[test]
fn files_that_are_not_a_pdf_are_named_as_such() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.pdf");
    fs::write(&path, b"not a pdf").unwrap();
    assert!(matches!(pdf::Pdf::open(&path), Err(Error::Damaged)));
}

fn scanned(jpeg: &[u8], width: u32, height: u32) -> Vec<u8> {
    let draw = "q 200 0 0 300 0 0 cm /Im Do Q";
    let image = format!(
        "<</Type/XObject/Subtype/Image/Width {width}/Height {height}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>\nstream\n",
        jpeg.len()
    );
    let objects: [Vec<u8>; 5] = [
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 300]/Contents 4 0 R/Resources<</XObject<</Im 5 0 R>>>>>>".to_vec(),
        format!("<</Length {}>>\nstream\n{draw}\nendstream", draw.len()).into_bytes(),
        [image.as_bytes(), jpeg, b"\nendstream"].concat(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    for (index, object) in objects.iter().enumerate() {
        out.extend(format!("{} 0 obj\n", index + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    out.extend(b"trailer\n<</Size 6/Root 1 0 R>>\n%%EOF\n");
    out
}

#[test]
fn a_scanned_page_renders_its_picture() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.pdf");
    let picture = image::RgbImage::from_fn(40, 60, |_, y| match y < 30 {
        true => image::Rgb([220, 20, 20]),
        false => image::Rgb([250, 250, 250]),
    });
    fs::write(&path, scanned(&pdf::jpeg(&picture).unwrap(), 40, 60)).unwrap();
    let pdf = pdf::Pdf::open(&path).unwrap();
    assert_eq!(pdf.len(), 1);
    let page = pdf.render(0);
    assert_eq!(page.dimensions(), (833, 1250));
    let near = |x, y, want: [u8; 3]| {
        let got = page.get_pixel(x, y).0;
        assert!(
            got.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 12),
            "{got:?} at {x},{y}"
        );
    };
    near(400, 300, [220, 20, 20]);
    near(400, 1000, [250, 250, 250]);
}

#[test]
fn a_file_inside_an_archive_is_unpacked_after_the_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("part");
    let mut zip = zip::ZipWriter::new(File::create(&part).unwrap());
    zip.start_file("lib/runtime.so", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"library").unwrap();
    zip.finish().unwrap();
    let data = fs::read(&part).unwrap();
    let hash: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let file = files::Download {
        name: "runtime.so",
        url: "",
        size: data.len() as u64,
        sha256: hash.leak(),
        unpack: Some(("lib/runtime.so", 7)),
    };
    files::install(dir.path(), &file, &part).unwrap();
    assert_eq!(fs::read(dir.path().join("runtime.so")).unwrap(), b"library");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
