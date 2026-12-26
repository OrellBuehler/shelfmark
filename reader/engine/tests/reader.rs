use std::io::{Cursor, Write};
use std::sync::Arc;

use shelfmark_reader::{
    Book, Direction, Hit, Locator, Mark, Note, Page, Place, Reader, Screen, Settings, Target, Theme,
};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const SCREEN: Screen = Screen {
    width: 400,
    height: 700,
    density: 1.0,
};

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

fn page(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="en"><head><title>t</title></head><body>{body}</body></html>"#
    )
}

fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn book(manifest: &str, spine: &str, files: &[(&str, Vec<u8>)]) -> Arc<Book> {
    let package = format!(
        r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:x</dc:identifier>
<dc:title>  A   small
book </dc:title><dc:creator>First</dc:creator><dc:creator>Second</dc:creator><dc:language>en</dc:language></metadata>
<manifest>{manifest}</manifest>{spine}</package>"#
    );
    let mut all = vec![
        ("mimetype", b"application/epub+zip".to_vec()),
        ("META-INF/container.xml", CONTAINER.into()),
        ("OPS/book.opf", package.into_bytes()),
    ];
    all.extend(files.iter().cloned());
    Book::from_bytes(zip(&all)).unwrap()
}

fn single(body: &str) -> Reader {
    let book = book(
        r#"<item id="a" href="a.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<spine><itemref idref="a"/></spine>"#,
        &[("OPS/a.xhtml", page(body).into_bytes())],
    );
    Reader::new(book, SCREEN, Settings::default())
}

fn sample() -> Reader {
    let words = "The quick brown fox jumps over the lazy dog and considerably enjoys international understanding. ";
    let long: String = (0..60)
        .map(|n| format!("<p id=\"p{n}\">Number {n}. {}</p>", words.repeat(3)))
        .collect();
    let nav = r#"<nav epub:type="toc"><ol><li><a href="a.xhtml">One</a><ol><li><a href="a.xhtml#p30">Half</a></li></ol></li><li><a href="b.xhtml">Two</a></li></ol></nav>"#;
    let notes = r#"<p id="n">A note that explains the thing.</p>"#;
    let second = r#"<h1>Two</h1><p>See <a epub:type="noteref" href="notes.xhtml#n">[1]</a> and <a href="a.xhtml#p30">back</a>, <a href="https://example.com/">web</a>, <a href="file:///etc/passwd">file</a>.</p>"#;
    let book = book(
        r#"<item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>
<item id="a" href="a.xhtml" media-type="application/xhtml+xml"/>
<item id="n" href="notes.xhtml" media-type="application/xhtml+xml"/>
<item id="b" href="b.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<spine page-progression-direction="rtl"><itemref idref="a"/><itemref idref="n" linear="no"/><itemref idref="b"/></spine>"#,
        &[
            ("OPS/nav.xhtml", page(nav).into_bytes()),
            ("OPS/a.xhtml", page(&long).into_bytes()),
            ("OPS/notes.xhtml", page(notes).into_bytes()),
            ("OPS/b.xhtml", page(second).into_bytes()),
        ],
    );
    Reader::new(book, SCREEN, Settings::default())
}

fn all_pages(reader: &Reader) -> Vec<Page> {
    let mut pages = vec![reader.first_page().unwrap()];
    while let Some(page) = reader.next(pages[pages.len() - 1]).unwrap() {
        pages.push(page);
    }
    pages
}

fn center(reader: &Reader, section: usize, word: &str) -> (Page, f32, f32) {
    let found = reader.search(section, word).unwrap().remove(0);
    let page = reader
        .page_of(Place {
            section,
            offset: found.range.start,
        })
        .unwrap();
    let area = reader.areas(page, found.range).unwrap()[0];
    (page, area.x + area.width / 2.0, area.y + area.height / 2.0)
}

#[test]
fn reads_the_package() {
    let reader = sample();
    let package = &reader.book().package;
    assert_eq!(package.metadata.title, "A small book");
    assert_eq!(package.metadata.creators, ["First", "Second"]);
    assert_eq!(package.direction, Direction::RightToLeft);
    let contents: Vec<_> = reader
        .book()
        .contents()
        .iter()
        .map(|(depth, link)| (*depth, link.title.clone()))
        .collect();
    assert_eq!(contents, [(0, "One".into()), (1, "Half".into()), (0, "Two".into())]);
}

#[test]
fn knows_where_the_contents_start() {
    let reader = sample();
    let links = reader.book().contents();
    let starts: Vec<_> = links.iter().map(|(_, link)| reader.book().start_of(link)).collect();
    assert_eq!(starts[..2], [Some(0.0); 2]);
    assert!(starts[2] > Some(0.5) && starts[2] < Some(1.0));
    let measured = reader.measure_contents();
    assert_eq!([measured[0], measured[2]], [starts[0], starts[2]]);
    let half = Locator {
        href: links[1].1.href.clone(),
        ..Default::default()
    };
    let (section, range) = reader.locate_range(&half).unwrap();
    assert!(range.start > 0);
    assert_eq!(
        measured[1],
        Some(reader.position(section, range).unwrap().total_progress)
    );
}

#[test]
fn turns_through_the_whole_book_and_back() {
    let reader = sample();
    let pages = all_pages(&reader);
    assert!(pages.len() > 10);
    assert!(pages.iter().all(|page| page.section != 1));
    for pair in pages.windows(2) {
        assert_eq!(reader.previous(pair[1]).unwrap(), Some(pair[0]));
        if pair[0].section == pair[1].section {
            assert_eq!(pair[0].end, pair[1].start);
        }
    }
}

#[test]
fn keeps_the_place_when_the_layout_changes() {
    let reader = sample();
    let pages = all_pages(&reader);
    let page = pages[pages.len() / 2];
    let position = reader.position(page.section, page.start..page.start).unwrap();
    assert!(position.cfi.starts_with("epubcfi(/6/2!/4/"));
    assert!(position.total_progress > 0.3 && position.total_progress < 0.7);
    reader.set_settings(Settings {
        font_size: 27.0,
        ..Default::default()
    });
    reader.set_screen(Screen {
        width: 700,
        height: 400,
        density: 1.0,
    });
    let locators = [
        Locator {
            cfi: Some(position.cfi.clone()),
            ..Default::default()
        },
        Locator {
            href: Some(position.href.clone()),
            progress: Some(position.progress),
            text: Some(position.text.clone()),
            text_before: Some(position.text_before.clone()),
            ..Default::default()
        },
    ];
    for locator in locators {
        assert_eq!(reader.locate(&locator), Some(page.place()));
    }
    let moved = reader.page_of(page.place()).unwrap();
    assert!(moved.start <= page.start && page.start < moved.end);
}

#[test]
fn finds_a_page_by_its_progress() {
    let reader = sample();
    for page in all_pages(&reader) {
        let position = reader.position(page.section, page.start..page.start).unwrap();
        let locator = Locator {
            href: Some(position.href),
            progress: Some(position.progress),
            ..Default::default()
        };
        assert_eq!(reader.locate(&locator), Some(page.place()));
    }
}

#[test]
fn follows_links_only_inside_the_book_or_to_the_web() {
    let reader = sample();
    let (page, x, y) = center(&reader, 2, "[1]");
    let Some(Hit::Link {
        href,
        note: true,
        offset,
    }) = reader.hit(page, x, y).unwrap()
    else {
        panic!("no note");
    };
    assert_eq!(
        reader.note(2, &href, offset).unwrap().text,
        "A note that explains the thing."
    );
    let links = reader.links(page).unwrap();
    assert_eq!(links.len(), 4);
    assert!(
        links
            .iter()
            .any(|l| x > l.x && x < l.x + l.width && y > l.y && y < l.y + l.height)
    );
    let half = reader.open("OPS/a.xhtml#p30").unwrap();
    assert_eq!(reader.text(0, half.offset..half.offset + 10).unwrap(), "Number 30.");
    assert_eq!(reader.follow(2, "a.xhtml#p30"), Some(Target::Place(half)));
    assert_eq!(
        reader.follow(2, "https://example.com/"),
        Some(Target::External("https://example.com/".into()))
    );
    assert_eq!(reader.follow(2, "file:///etc/passwd"), None);
    assert_eq!(reader.follow(2, "javascript:alert(1)"), None);
}

fn noted(first: &str, second: &str) -> Reader {
    let book = book(
        r#"<item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<spine><itemref idref="a"/><itemref idref="b"/></spine>"#,
        &[
            ("OPS/a.xhtml", page(first).into_bytes()),
            ("OPS/b.xhtml", page(second).into_bytes()),
        ],
    );
    Reader::new(book, SCREEN, Settings::default())
}

fn note_at(reader: &Reader, section: usize, word: &str) -> Option<Note> {
    let (page, x, y) = center(reader, section, word);
    match reader.hit(page, x, y).unwrap() {
        Some(Hit::Link { href, offset, .. }) => reader.note(section, &href, offset),
        hit => panic!("{word} isn't a link but {hit:?}"),
    }
}

#[test]
fn finds_notes_that_are_not_marked() {
    let same = [
        (
            r##"<p>Text<a id="r1"></a><a href="#f1">[1]</a> goes<a id="r2"></a><a href="#f2">[2]</a> on.</p>
<div class="footnote"><p><a id="f1"></a><a href="#r1"><span>[1]</span></a> First note.</p><p>More of it.</p></div>
<div class="footnote"><p><a id="f2"></a><a href="#r2"><span>[2]</span></a> Second note.</p></div>"##,
            "[1] First note.\nMore of it.",
        ),
        (
            r##"<p>Text<sup><a href="#f1">[1]</a></sup> goes on.</p><p id="f1">1. First note.</p>
<p>The text goes on after the note<sup><a href="#f2">2</a></sup>.</p><p id="f2">2. Second note.</p>"##,
            "1. First note.",
        ),
        (
            r##"<p>Text <a id="r1" href="#f1">[1]</a> goes on.</p><p class="note" id="f1"><a href="#r1">1</a> First note.</p>
<p>The text goes on after the note.</p><h2>Next</h2><p>More<a href="#f2">2</a>.</p><p class="note" id="f2">2 Second note.</p>"##,
            "1 First note.",
        ),
        (
            r##"<p>Text <a id="r1" href="#f1">[1]</a>.</p><p><a id="f1"></a></p><p>1 (<a href="#r1">return</a>)<br/>First note.</p>"##,
            "1 (return)\nFirst note.",
        ),
        (
            r##"<p id="p">Text<a id="r1" href="#f1">[1]</a>.</p><ol><li>Other</li><li id="f1"><p>A note. <a href="#r1">↩</a></p></li></ol>"##,
            "A note. ↩",
        ),
        (
            r##"<p>Text<a id="r1" href="#f1">[1]</a>.</p><dl><dt id="f1"><a href="#r1">[1]</a></dt><dd>A note.</dd><dt id="f2">[2]</dt><dd>Other.</dd></dl>"##,
            "[1]\nA note.",
        ),
        (
            r##"<p>Text<a id="r1" href="#f1">[1]</a>.</p><table><tr><td><a id="f1" href="#r1">1</a></td><td>A note.</td></tr><tr><td>2</td><td>Other.</td></tr></table>"##,
            "1\nA note.",
        ),
        (
            r##"<p>Text <a href="#f1">[1]</a>.</p><p id="f1">[1] Ib.</p><p id="f2">[2] Other.</p>"##,
            "[1] Ib.",
        ),
        (
            r##"<p>Text<a href="#_f1" name="_r1">[1]</a>.</p><div><div id="f1"><p><a href="#_r1" name="_f1">[1]</a> A note.</p></div></div>"##,
            "[1] A note.",
        ),
    ];
    for (body, expected) in same {
        let note = note_at(&single(body), 0, "[1]").unwrap_or_else(|| panic!("no note in {body}"));
        assert_eq!(note.text, expected);
    }
    let list = r#"<h2>Notes</h2><p id="f1"><a href="a.xhtml#r1">1</a> First note.</p><p>More of it.</p>
<p id="f2"><a href="a.xhtml#r2">2</a> Second note.</p><h2>Two</h2><p id="f3"><a href="a.xhtml#r3">1</a> Other.</p>"#;
    let text = r#"<p>Text<a id="r1" href="b.xhtml#f1">[1]</a> goes<a id="r2" href="b.xhtml#f2">[2]</a> on.</p>"#;
    let reader = noted(text, list);
    assert_eq!(note_at(&reader, 0, "[1]").unwrap().text, "1 First note.\nMore of it.");
    assert_eq!(note_at(&reader, 0, "[2]").unwrap().text, "2 Second note.");
}

#[test]
fn follows_links_that_are_not_notes() {
    let text = r#"<p>Text<a id="r1" href="b.xhtml#f1">[7]</a> goes on.</p>
<p>Chapters: <a href="b.xhtml#c1">8</a> <a href="b.xhtml#c2">9</a></p><p><a href="b.xhtml#f1">10</a></p>"#;
    let other = r#"<h2 id="c1">8</h2><p>The first chapter.</p><p id="c2">9 The second chapter.</p>
<p id="f1"><a href="a.xhtml#r1">6</a> A note.</p>"#;
    let reader = noted(text, other);
    assert_eq!(note_at(&reader, 0, "[7]").unwrap().text, "6 A note.");
    assert_eq!(
        ["8", "9", "10"].map(|word| note_at(&reader, 0, word)),
        [None, None, None]
    );
    assert_eq!(note_at(&reader, 1, "6"), None);
}

#[test]
fn draws_a_note_alone() {
    let filler = "<li><p>Something else that is long enough for a second line.</p></li>".repeat(40);
    let body = format!(
        r##"<p>Text<a id="r1" href="#f1">[1]</a>.</p><h2>Notes</h2><ol>{filler}<li id="f1"><p>A note with
<i>its own</i> look. <a href="#r1">Back</a></p></li>{filler}</ol>"##
    );
    let reader = single(&body);
    let note = note_at(&reader, 0, "[1]").unwrap();
    let screen = Screen { width: 300, ..SCREEN };
    let alone = reader
        .open_note(note.section, note.range.clone(), screen, Settings::default())
        .unwrap();
    let page = alone.first_page().unwrap();
    assert_eq!((page.count, page.width), (1, 300));
    assert!(page.height > 100 && page.height < 170, "{page:?}");
    assert_eq!(alone.next(page).unwrap(), None);
    assert_eq!(alone.previous(page).unwrap(), None);
    let pixels = alone.render(page, &[]).unwrap();
    assert_eq!(pixels.len(), (page.width * page.height * 4) as usize);
    let blocks = alone.page_blocks(page).unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].1, "A note with its own look. Back");
    let (x, y) = (blocks[0].0.x, blocks[0].0.y);
    assert!(x > 40.0 && (40.0..50.0).contains(&y), "{x} {y}");
    let (page, x, y) = center(&alone, 0, "Back");
    let Some(Hit::Link { href, .. }) = alone.hit(page, x, y).unwrap() else {
        panic!("no link");
    };
    let Some(Target::Place(back)) = alone.follow(0, &href) else {
        panic!("no way back");
    };
    let there = alone.page_of(back).unwrap();
    assert_eq!((there.section, there.start), (0, back.offset));
}

#[test]
fn draws_small_previews() {
    let reader = sample();
    let page = all_pages(&reader)[3];
    let whole = reader.render(page, &[]).unwrap();
    let small = reader.preview(page, &[], 100).unwrap();
    assert_eq!(small.len(), 100 * 175 * 4);
    let mean = |pixels: &[u8]| pixels.iter().map(|v| *v as f64).sum::<f64>() / pixels.len() as f64;
    assert!((mean(&whole) - mean(&small)).abs() < 1.0);
    assert_eq!(reader.preview(page, &[], 400).unwrap(), whole);
    let other = reader.another(SCREEN, Settings::default());
    assert_eq!(other.render(page, &[]).unwrap(), whole);
}

#[test]
fn draws_marks_where_the_text_is() {
    let reader = sample();
    let found = reader.search(0, "lazy dog").unwrap().remove(0);
    let page = reader
        .page_of(Place {
            section: 0,
            offset: found.range.start,
        })
        .unwrap();
    let areas = reader.areas(page, found.range.clone()).unwrap();
    let plain = reader.render(page, &[]).unwrap();
    let marked = reader
        .render(
            page,
            &[Mark {
                section: 0,
                range: found.range,
                color: 0xffee00,
            }],
        )
        .unwrap();
    let mut changed = 0;
    for (index, (a, b)) in plain
        .as_chunks::<4>()
        .0
        .iter()
        .zip(marked.as_chunks::<4>().0)
        .enumerate()
    {
        if a != b {
            let (x, y) = ((index % 400) as f32, (index / 400) as f32);
            assert!(areas.iter().any(|area| {
                x >= area.x - 1.0
                    && x <= area.x + area.width + 1.0
                    && y >= area.y - 1.0
                    && y <= area.y + area.height + 1.0
            }));
            changed += 1;
        }
    }
    assert!(changed > 100);
}

#[test]
fn finds_the_touched_word() {
    let reader = sample();
    let (page, x, y) = center(&reader, 0, "jumps");
    let word = reader.word(page, x, y).unwrap().unwrap();
    assert_eq!(reader.text(0, word.clone()).unwrap(), "jumps");
    reader.render(reader.page(0, page.index + 2).unwrap(), &[]).unwrap();
    assert_eq!(reader.word(page, x, y).unwrap(), Some(word));
}

#[test]
fn selects_from_a_word_to_the_finger() {
    let reader = sample();
    let (page, x, y) = center(&reader, 0, "quick");
    let word = reader.word(page, x, y).unwrap().unwrap();
    let text = |range: &std::ops::Range<usize>| reader.text(0, range.clone()).unwrap();
    let to = |range: &std::ops::Range<usize>, word: &str| {
        let found = reader.search(0, word).unwrap().remove(0).range;
        let area = reader.areas(page, found).unwrap()[0];
        let (x, y) = (area.x + area.width - 1.0, area.y + area.height / 2.0);
        reader.extend(page, x, y, 0, range.clone()).unwrap()
    };
    let range = to(&word, "fox");
    assert_eq!(text(&range), "quick brown fox");
    assert_eq!(to(&word, "The"), word.start - 1..word.end);
    assert_eq!(to(&(range.end..range.end), "brown"), range.end - 4..range.end);

    let shade = reader.shade(page, range.clone()).unwrap();
    let (first, last) = (shade.areas[0], shade.areas[shade.areas.len() - 1]);
    let (start, end) = (shade.start.unwrap(), shade.end.unwrap());
    assert_eq!((start.x, start.y, start.width), (first.x, first.y, 0.0));
    assert_eq!((end.x, end.height), (last.x + last.width, last.height));

    let next = reader.next(page).unwrap().unwrap();
    let range = reader.extend(next, 200.0, 300.0, 0, range).unwrap();
    assert!(range.end > next.start);
    let (here, there) = (reader.shade(page, range.clone()), reader.shade(next, range.clone()));
    let (here, there) = (here.unwrap(), there.unwrap());
    assert!(here.start.is_some() && here.end.is_none());
    assert!(there.start.is_none() && there.end.is_some());
    assert!(here.areas.len() > 5 && there.areas.len() > 2);
    let other = reader.page_of(Place { section: 2, offset: 0 }).unwrap();
    let whole = reader.extend(other, 200.0, 300.0, 0, range).unwrap();
    assert!(text(&whole).ends_with("understanding."));
}

#[test]
fn lines_of_a_selection_have_no_gaps() {
    let text = "The harbour lay quiet that morning. ".repeat(8);
    let reader = single(&format!(
        "<style>p{{margin:0;text-indent:0}}</style>{}",
        format!("<p>{text}</p>").repeat(3)
    ));
    for size in 14..30 {
        reader.set_settings(Settings {
            font_size: size as f32,
            ..Default::default()
        });
        let page = reader.first_page().unwrap();
        let areas = reader.shade(page, page.start..page.end).unwrap().areas;
        assert!(areas.len() > 2);
        for lines in areas.windows(2) {
            assert_eq!(lines[1].y, lines[0].y + lines[0].height, "{size}: {lines:?}");
        }
    }
}

#[test]
fn a_selection_has_no_gaps_between_the_pages_of_a_strip() {
    let text = "The harbour lay quiet that morning. ".repeat(100);
    let reader = single(&format!("<style>p{{margin:0}}</style><p>{text}</p>"));
    for size in 14..30 {
        reader.set_settings(Settings {
            font_size: size as f32,
            scroll: Some(true),
            ..Default::default()
        });
        let first = reader.first_page().unwrap();
        let second = reader.next(first).unwrap().unwrap();
        let areas = |page: Page| reader.shade(page, page.start..page.end).unwrap().areas;
        let last = *areas(first).last().unwrap();
        assert_eq!(last.y + last.height, first.height as f32, "{size}");
        assert_eq!(areas(second)[0].y, 0.0, "{size}");
    }
}

#[test]
fn edges_of_a_selection_follow_the_direction_of_the_text() {
    let edges = |body: &str, word: &str| {
        let reader = single(body);
        let (page, x, y) = center(&reader, 0, word);
        let word = reader.word(page, x, y).unwrap().unwrap();
        let shade = reader.shade(page, word).unwrap();
        (shade.areas[0], shade.start.unwrap(), shade.end.unwrap())
    };
    let (area, start, end) = edges(r#"<p dir="rtl">שלום עולם טוב</p>"#, "עולם");
    assert_eq!((start.x, end.x), (area.x + area.width, area.x));
    assert_eq!((start.width, end.width), (0.0, 0.0));
    let (area, start, end) = edges(
        r#"<div style="writing-mode: vertical-rl"><p>海は静かだった。</p></div>"#,
        "静か",
    );
    assert_eq!((start.y, end.y), (area.y, area.y + area.height));
    assert_eq!((start.height, start.width), (0.0, area.width));
}

#[test]
fn changes_for_drawing_do_not_move_positions() {
    let body = r#"<table><caption>Title</caption><tr><td>cell</td></tr></table>
<p>One <q>two <ruby>漢<rt>kan</rt>字<rt>ji</rt></ruby> three</q> four</p>
<p><math xmlns="http://www.w3.org/1998/Math/MathML"><mfenced><mi>a</mi></mfenced> <mo>=</mo> <mi>b</mi></math> five</p>"#;
    let reader = single(body);
    for word in ["Title", "cell", "three", "five"] {
        let found = reader.search(0, word).unwrap().remove(0);
        let position = reader.position(0, found.range.clone()).unwrap();
        let located = reader.locate_range(&Locator {
            cfi: Some(position.cfi),
            ..Default::default()
        });
        assert_eq!(located, Some((0, found.range.clone())));
        let (page, x, y) = center(&reader, 0, word);
        assert_eq!(reader.word(page, x, y).unwrap(), Some(found.range), "{word}");
    }
}

#[test]
fn rules_for_letters_and_lines_do_not_move_positions() {
    let body = "<p class=\"a\">“When <i>the</i> considerably quick fox jumps over the lazy dog, it understands everything about international responsibilities.</p>\
                <p class=\"b\">Quotes are <q>nice <q>things</q></q> with <b>names</b> and numbers.</p>\
                <pre>one\ttwo\nthree\tfour</pre>";
    let styled = single(&format!(
        "<style>.a::first-letter{{font-size:3em;float:left}}.a::first-line{{font-variant:small-caps;letter-spacing:1px}}\
         .b{{font-variant:small-caps}}b{{padding:0 1em;border:1px solid}}i{{margin:0 5px}}pre{{tab-size:12}}</style>{body}"
    ));
    let plain = single(&format!("<style>p{{margin:0}}</style>{body}"));
    for word in [
        "When",
        "considerably",
        "jumps",
        "responsibilities",
        "things",
        "names",
        "numbers",
        "one",
        "two",
        "four",
    ] {
        let range = styled.search(0, word).unwrap().remove(0).range;
        let (page, x, y) = center(&styled, 0, word);
        assert_eq!(styled.word(page, x, y).unwrap(), Some(range.clone()), "{word}");
        let position = styled.position(0, range.clone()).unwrap();
        assert_eq!(position.cfi, plain.position(0, range.clone()).unwrap().cfi);
        let located = styled.locate_range(&Locator {
            cfi: Some(position.cfi),
            ..Default::default()
        });
        assert_eq!(located, Some((0, range)), "{word}");
    }
}

#[test]
fn shows_pictures_and_describes_missing_ones() {
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(100, 60, image::Rgba([200, 10, 20, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let book = book(
        r#"<item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="p" href="p.png" media-type="image/png"/>"#,
        r#"<spine><itemref idref="a"/></spine>"#,
        &[
            (
                "OPS/a.xhtml",
                page(r#"<img src="p.png" alt="red"/><p>text</p><p><img src="no.png" alt="lost"/></p>"#).into_bytes(),
            ),
            ("OPS/p.png", png.into_inner()),
        ],
    );
    let reader = Reader::new(book, SCREEN, Settings::default());
    let page = reader.first_page().unwrap();
    for _ in 0..2 {
        let pixels = reader.render(page, &[]).unwrap();
        let red = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 150 && p[1] < 60)
            .count();
        assert!((7_300..=7_900).contains(&red), "{red}");
    }
    let hit = reader.hit(page, 60.0, 60.0).unwrap();
    assert_eq!(
        hit,
        Some(Hit::Image {
            path: "OPS/p.png".into(),
            alt: "red".into()
        })
    );
}

#[test]
fn uses_fallbacks_for_unknown_and_scripted_content() {
    let book = book(
        r#"<item id="x" href="x.json" media-type="application/json" fallback="y"/>
<item id="y" href="y.xhtml" properties="scripted" media-type="application/xhtml+xml" fallback="z"/>
<item id="z" href="z.xhtml" media-type="application/xhtml+xml"/>
<item id="l" href="l.json" media-type="application/json" fallback="l"/>"#,
        r#"<spine><itemref idref="x"/><itemref idref="l"/></spine>"#,
        &[
            ("OPS/x.json", b"{}".to_vec()),
            ("OPS/y.xhtml", page("<p>script</p>").into_bytes()),
            ("OPS/z.xhtml", page("<p>plain</p>").into_bytes()),
            ("OPS/l.json", b"{}".to_vec()),
        ],
    );
    let reader = Reader::new(book, SCREEN, Settings::default());
    assert_eq!(reader.search(0, "plain").unwrap().len(), 1);
    assert_eq!(reader.open("OPS/x.json"), Some(Place { section: 0, offset: 0 }));
    assert_eq!(reader.open("OPS/y.xhtml"), Some(Place { section: 0, offset: 0 }));
    assert_eq!(reader.search(1, "can't be shown").unwrap().len(), 1);
}

#[test]
fn survives_broken_markup() {
    for body in [
        "<p>open <b>never closed & <i>x",
        "<table><td>x<tr></table></p></div>",
        &"<div>".repeat(5000),
        "",
        "<style>p{font-size:1e30px;margin:-1e30px}</style><p>x</p>",
    ] {
        let reader = single(body);
        let page = reader.first_page().unwrap();
        assert_eq!(reader.render(page, &[]).unwrap().len(), 400 * 700 * 4);
    }
}

#[test]
fn headings_and_captions_follow_a_centered_parent() {
    let reader = single(
        r#"<h2>Plain</h2><div style="text-align:center"><h2>Styled</h2><figure><figcaption>Caption</figcaption></figure></div>
<div align="center"><h3>Old</h3></div><div style="text-align:justify"><h3>Justified heading that needs more than one line of text on a small screen</h3></div>"#,
    );
    let middle = |word: &str| center(&reader, 0, word).1.round();
    for word in ["Styled", "Caption", "Old"] {
        assert!((middle(word) - 200.0).abs() <= 1.0, "{word} at {}", middle(word));
    }
    assert!(middle("Plain") < 100.0);
    let ends: Vec<f32> = reader
        .search(0, "Justified heading that needs")
        .unwrap()
        .into_iter()
        .flat_map(|found| reader.areas(reader.first_page().unwrap(), found.range).unwrap())
        .map(|area| area.x + area.width)
        .collect();
    assert!(!ends.is_empty() && ends.iter().all(|end| *end < 375.0));
}

#[test]
fn dark_theme_has_light_text_on_dark_ground() {
    let reader = sample();
    let theme = Theme {
        background: 0x101010,
        text: 0xe0e0e0,
        link: 0x80b0ff,
        book_colors: false,
    };
    reader.set_settings(Settings {
        theme,
        ..Default::default()
    });
    let pixels = reader.render(reader.first_page().unwrap(), &[]).unwrap();
    assert_eq!(&pixels[..3], &[0x10, 0x10, 0x10]);
    assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[0] > 200));
}

const WIDE: Screen = Screen {
    width: 1201,
    height: 700,
    density: 1.0,
};

#[test]
fn shows_text_in_two_columns_on_wide_screens() {
    let reader = sample();
    reader.set_screen(WIDE);
    let first = reader.first_page().unwrap();
    let spread = reader.spread(first).unwrap();
    assert_eq!(spread.iter().map(|page| page.index).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(reader.next(first).unwrap().unwrap().index, 2);
    assert_eq!(reader.previous(reader.page(0, 3).unwrap()).unwrap(), Some(first));
    assert_eq!(reader.render(first, &[]).unwrap().len(), 1201 * 700 * 4);

    let range = spread[1].start..spread[1].start + 3;
    let area = reader.areas(spread[1], range.clone()).unwrap()[0];
    let (x, y) = (area.x + area.width / 2.0, area.y + area.height / 2.0);
    assert!(
        x < 600.0,
        "the second page of a book that runs to the left is on the left"
    );
    assert_eq!(reader.page_under(first, x).unwrap(), spread[1]);
    let word = reader.word(spread[1], x, y).unwrap().unwrap();
    assert!(word.contains(&range.start));

    let last = reader.page(0, usize::MAX).unwrap();
    let shown = reader.spread(last).unwrap();
    assert_eq!(shown.len(), 2 - last.count % 2);
    assert_eq!(reader.previous(reader.page(2, 0).unwrap()).unwrap(), Some(shown[0]));

    let (page, x, y) = center(&reader, 2, "back");
    assert!(x > 600.0);
    assert!(matches!(reader.hit(page, x, y).unwrap(), Some(Hit::Link { .. })));
    assert!(reader.links(page).unwrap().iter().all(|link| link.x > 600.0));
    assert_eq!(
        reader.offset_near(page, x, y).unwrap().map(|offset| offset < page.end),
        Some(true)
    );

    let marks = [Mark {
        section: 2,
        range: 0..page.end,
        color: 0xffee00,
    }];
    let (plain, marked) = (reader.render(page, &[]).unwrap(), reader.render(page, &marks).unwrap());
    assert!(plain != marked);
    let other = [Mark {
        section: 0,
        ..marks[0].clone()
    }];
    assert!(plain == reader.render(page, &other).unwrap());
}

#[test]
fn large_text_stays_in_one_column() {
    let reader = sample();
    reader.set_screen(WIDE);
    reader.set_settings(Settings {
        font_size: 32.0,
        ..Default::default()
    });
    let first = reader.first_page().unwrap();
    assert_eq!(reader.spread(first).unwrap(), [first]);
}

#[test]
fn reads_a_sentence_with_ruby_as_one() {
    let reader = single("<p lang=\"ja\"><ruby>灯台<rt>とうだい</rt></ruby>の明かりが、海を照らしていた。</p>");
    let parts: Vec<String> = reader.speech(0).unwrap().iter().map(|part| part.text.clone()).collect();
    assert_eq!(parts, ["灯台の明かりが、海を照らしていた。"]);
    let blocks = reader.page_blocks(reader.first_page().unwrap()).unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].1, parts[0]);
}

#[test]
fn spacing_changes_with_the_settings() {
    let body = "<h1>Heading</h1><p>one two</p><p>three</p><p>four</p><p style=\"margin-top:5em\">five</p>\
        <ul><li><p>six</p></li><li><p>seven</p></li></ul>";
    let reader = single(body);
    let area = |word: &str| {
        let found = reader.search(0, word).unwrap().remove(0);
        reader.areas(reader.first_page().unwrap(), found.range).unwrap()[0]
    };
    let step = |from: &str, to: &str| area(to).y - area(from).y;
    let measure = || {
        (
            area("one").width,
            area("two").x - area("one").x - area("one").width,
            step("three", "four"),
            [step("Heading", "one"), step("four", "five"), step("six", "seven")],
        )
    };
    let (letters, words, paragraphs, others) = measure();
    let size = Settings::default().font_size;
    let change = |settings: Settings| reader.set_settings(settings);
    change(Settings {
        letter_spacing: 0.1,
        ..Settings::default()
    });
    assert!((measure().0 - letters - 0.2 * size).abs() < 0.15 * size);
    change(Settings {
        word_spacing: 0.5,
        ..Settings::default()
    });
    assert!((measure().1 - words - 0.5 * size).abs() < 1.0);
    change(Settings {
        paragraph_spacing: Some(0.0),
        ..Settings::default()
    });
    let (_, _, closer, unchanged) = measure();
    assert!((paragraphs - closer - size).abs() < 2.0, "{paragraphs} {closer}");
    assert_eq!(others[2], unchanged[2]);
    assert!(others[1] - unchanged[1] < 2.0);
    change(Settings {
        paragraph_spacing: Some(2.0),
        ..Settings::default()
    });
    assert!((measure().2 - closer - 2.0 * size).abs() < 2.0);
}
