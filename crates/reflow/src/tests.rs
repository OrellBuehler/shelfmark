use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use roxmltree::{Document, ParsingOptions};
use sha2::{Digest, Sha256};
use shelfmark_model::Metadata;
use zip::ZipArchive;

use crate::book::{Block, Book, Figure, Inline, Shape, line_text};
use crate::digital::Text;
use crate::engine::settle;
use crate::look::{Look, Word, look};
use crate::outline::Mark;
use crate::review::{closeups, review, revise};
use crate::style::{Script, Style};
use crate::text::{Area, Kind, Line, Place, Rect, Scan, stitched};
use crate::unread::unread;
use crate::{Error, epub, files, pdf, pictures};

const WHITE: [u8; 3] = [250, 250, 250];
const ORANGE: [u8; 3] = [240, 140, 20];
const BLACK: [u8; 3] = [20, 20, 20];
const RED: [u8; 3] = [210, 30, 40];

#[derive(Clone, Copy)]
struct Ink {
    size: f32,
    weight: f32,
    slant: f32,
    color: [u8; 3],
}

const PLAIN: Ink = Ink {
    size: 10.0,
    weight: 0.1,
    slant: 0.0,
    color: BLACK,
};
const BOLD: Ink = Ink {
    weight: 0.2,
    ..PLAIN
};
const ITALIC: Ink = Ink {
    slant: 0.2,
    ..PLAIN
};
const UNCLEAR: Ink = Ink {
    slant: 0.08,
    ..PLAIN
};
const LARGE: Ink = Ink {
    size: 20.0,
    ..PLAIN
};
const TITLE: Ink = Ink { size: 30.0, ..BOLD };

const NORMAL: Style = Style {
    bold: false,
    italic: false,
    color: None,
    script: Script::Line,
    code: false,
};
const STRONG: Style = Style {
    bold: true,
    ..NORMAL
};

fn book(scans: Vec<Scan>) -> Book {
    crate::book::book(scans, &[])
}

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

fn styled(parts: &[(&str, Ink)], x: f32, y: f32) -> Line {
    let mut words = Vec::new();
    let mut at = x;
    for (text, ink) in parts {
        for text in text.split_whitespace() {
            let width = text.chars().count() as f32 * ink.size * 0.5;
            words.push(Word {
                text: text.into(),
                x0: at,
                x1: at + width,
                size: ink.size,
                weight: ink.weight,
                slant: ink.slant,
                base: y + ink.size,
                color: ink.color,
                ..Word::default()
            });
            at += width + ink.size * 0.3;
        }
    }
    let size = parts[0].1.size;
    Line {
        rect: rect(x, y, at - size * 0.3, y + size),
        words,
        paper: WHITE,
        confidence: 0.99,
        place: Place::Text,
    }
}

fn line(text: &str, x: f32, y: f32) -> Line {
    styled(&[(text, PLAIN)], x, y)
}

fn sure(text: &str, x: f32, y: f32, confidence: f32) -> Line {
    Line {
        confidence,
        ..line(text, x, y)
    }
}

fn scan(areas: Vec<Area>, lines: Vec<Line>) -> Scan {
    Scan {
        areas,
        lines,
        paper: WHITE,
        width: 400.0,
        height: 600.0,
        ..Scan::default()
    }
}

fn sheet(lines: Vec<Line>) -> Scan {
    scan(
        vec![area(Kind::Text, true, rect(0.0, 0.0, 400.0, 600.0))],
        lines,
    )
}

fn prose() -> Scan {
    let rows = (0..12).map(|row| {
        line(
            "Some boats are old and some boats are new.",
            0.0,
            100.0 + row as f32 * 13.0,
        )
    });
    sheet(rows.collect())
}

fn plain(text: &[Inline]) -> String {
    text.iter()
        .map(|inline| match inline {
            Inline::Text(text, _) => text.clone(),
            Inline::Break => " / ".into(),
            Inline::Page(number) => format!("[{number}]"),
        })
        .collect()
}

fn texts(book: &Book) -> Vec<String> {
    let blocks = book.blocks.iter();
    blocks
        .map(|block| match block.shape {
            Shape::Page(number) => format!("[{number}]"),
            Shape::Heading(level) => format!("{} {}", "#".repeat(level.into()), plain(&block.text)),
            Shape::Bullet => format!("* {}", plain(&block.text)),
            Shape::Numbered(number) => format!("{number}. {}", plain(&block.text)),
            _ => plain(&block.text),
        })
        .collect()
}

#[test]
fn lines_become_paragraphs_in_reading_order() {
    let book = book(vec![scan(
        vec![
            area(Kind::Heading, true, rect(0.0, 0.0, 300.0, 20.0)),
            area(Kind::Text, true, rect(0.0, 30.0, 140.0, 100.0)),
            area(Kind::Text, true, rect(150.0, 30.0, 300.0, 100.0)),
        ],
        vec![
            line("Right column.", 160.0, 40.0),
            line("ond line with a well-", 5.0, 52.0),
            line("The first line has a sec-", 5.0, 40.0),
            line("Known over-", 5.0, 64.0),
            line("the-top name.", 5.0, 76.0),
            line("Title", 5.0, 5.0),
        ],
    )]);
    assert_eq!(
        texts(&book),
        [
            "# Title",
            "The first line has a second line with a well-Known over-the-top name.",
            "Right column."
        ]
    );
}

#[test]
fn short_lines_of_speech_stay_apart() {
    let rows = [
        (20.0, "Ada looked out at the sea again, and then at"),
        (0.0, "the lamp that her father had lit for her."),
        (20.0, "“Now?”"),
        (20.0, "“Later.”"),
        (20.0, "“You said that yesterday, and you said it on"),
        (0.0, "Monday.”"),
        (20.0, "“Did I?”"),
        (20.0, "She put on her coat and went down the path"),
        (0.0, "to the harbor."),
    ];
    let rows = rows.iter().enumerate();
    let lines = rows.map(|(row, (x, text))| line(text, *x, 100.0 + row as f32 * 13.0));
    assert_eq!(
        texts(&book(vec![prose(), sheet(lines.collect())]))[1..],
        [
            "Ada looked out at the sea again, and then at the lamp that her father had lit for her.",
            "“Now?”",
            "“Later.”",
            "“You said that yesterday, and you said it on Monday.”",
            "“Did I?”",
            "She put on her coat and went down the path to the harbor.",
        ]
    );
}

#[test]
fn text_beside_a_picture_stays_one_paragraph() {
    let rows = (0..12).map(|row| {
        let x = if (3..8).contains(&row) { 30.0 } else { 0.0 };
        line(
            "Some boats are old and some boats are new.",
            x,
            100.0 + row as f32 * 13.0,
        )
    });
    assert_eq!(book(vec![sheet(rows.collect())]).blocks.len(), 1);
}

#[test]
fn pieces_of_one_row_are_joined_from_left_to_right() {
    let book = book(vec![sheet(vec![
        line("name", 210.0, 11.0),
        line("the", 105.0, 13.0),
        line("Of", 0.0, 12.0),
        line("rose", 0.0, 26.0),
    ])]);
    assert_eq!(texts(&book), ["Of the name rose"]);
}

#[test]
fn a_line_that_was_cut_in_two_is_put_together() {
    let part = |text: &str, x0: f32, x1: f32, y: f32| (rect(x0, y, x1, y + 20.0), text.into(), 0.9);
    let lines = stitched(vec![
        part("and cila", 0.0, 80.0, 0.0),
        part("next line", 50.0, 200.0, 30.0),
        part("cilantro are", 45.0, 170.0, 2.0),
        part("Row one", 0.0, 70.0, 60.0),
        part("52", 65.0, 90.0, 60.0),
    ]);
    let texts: Vec<&str> = lines.iter().map(|line| line.1.as_str()).collect();
    assert_eq!(texts, ["and cilantro are", "next line", "Row one", "52"]);
    assert_eq!(lines[0].0, rect(0.0, 0.0, 170.0, 22.0));
}

#[test]
fn text_without_a_place_in_the_order_goes_below_what_is_above_it() {
    let book = book(vec![scan(
        vec![
            area(Kind::Text, true, rect(0.0, 20.0, 120.0, 40.0)),
            area(Kind::Text, true, rect(150.0, 20.0, 300.0, 40.0)),
            area(Kind::Text, false, rect(0.0, 60.0, 120.0, 80.0)),
        ],
        vec![
            line("Left.", 0.0, 25.0),
            line("Right.", 160.0, 25.0),
            line("Note.", 0.0, 65.0),
            line("Outside.", 160.0, 100.0),
            line("Top.", 0.0, 0.0),
        ],
    )]);
    assert_eq!(
        texts(&book),
        ["Top.", "Left.", "Note.", "Right.", "Outside."]
    );
}

#[test]
fn noise_and_unsure_words_in_pictures_are_left_out() {
    let found = book(vec![scan(
        vec![
            area(Kind::Picture, true, rect(0.0, 0.0, 300.0, 100.0)),
            area(Kind::Text, true, rect(0.0, 0.0, 300.0, 200.0)),
        ],
        vec![sure("caption", 0.0, 150.0, 0.5), sure("~", 0.0, 170.0, 0.1)],
    )]);
    assert_eq!(texts(&found), ["caption"]);
    let found = book(vec![scan(
        vec![area(Kind::Picture, true, rect(0.0, 0.0, 300.0, 100.0))],
        vec![sure("SIGN", 0.0, 10.0, 0.98), sure("nn", 0.0, 30.0, 0.7)],
    )]);
    assert_eq!(texts(&found), ["SIGN"]);
}

fn numbered(text: &str, number: &str, foot: &str) -> Scan {
    let mut lines = vec![line(text, 0.0, 100.0)];
    for (text, x) in [(foot, 0.0), (number, 160.0)] {
        if !text.is_empty() {
            lines.push(line(text, x, 585.0));
        }
    }
    scan(
        vec![
            area(Kind::Text, true, rect(0.0, 0.0, 400.0, 550.0)),
            area(Kind::Running, false, rect(0.0, 580.0, 150.0, 600.0)),
            area(Kind::Number, false, rect(155.0, 580.0, 400.0, 600.0)),
        ],
        lines,
    )
}

#[test]
fn page_numbers_and_running_heads_leave_the_text() {
    let book = book(vec![
        numbered("Before.", "", "A line of its own"),
        numbered("One.", "1", "THE BOOK"),
        numbered("Two.", "2", "The  Book"),
        numbered("Three.", "8", "THE BO OK"),
        numbered("Four.", "4", "Winter"),
    ]);
    assert_eq!(
        texts(&book),
        [
            "Before.",
            "A line of its own",
            "[1]",
            "One.",
            "[2]",
            "Two.",
            "[3]",
            "Three.",
            "[4]",
            "Four."
        ]
    );
}

#[test]
fn an_article_keeps_the_page_numbers_of_its_journal() {
    let book = book(vec![
        numbered("One.", "107", ""),
        numbered("Two.", "1O8", ""),
        numbered("Three.", "109", ""),
    ]);
    assert_eq!(
        texts(&book),
        ["[107]", "One.", "[108]", "Two.", "[109]", "Three."]
    );
}

#[test]
fn page_numbers_that_do_not_agree_are_ignored() {
    let book = book(vec![
        numbered("One.", "7", ""),
        numbered("Two.", "1", ""),
        numbered("Three.", "1", ""),
    ]);
    assert_eq!(texts(&book), ["One.", "Two.", "Three."]);
}

#[test]
fn a_paragraph_continues_on_the_next_page() {
    let book = book(vec![
        numbered("The ship sailed past the light-", "7", ""),
        numbered("house before dawn.", "8", ""),
        numbered("Nobody saw it.", "9", ""),
    ]);
    assert_eq!(
        texts(&book),
        [
            "[7]",
            "The ship sailed past the[8] lighthouse before dawn.",
            "[9]",
            "Nobody saw it."
        ]
    );
}

#[test]
fn bold_italic_and_colored_words_keep_their_look() {
    let red = Ink { color: RED, ..BOLD };
    let pale = Ink {
        color: RED,
        ..PLAIN
    };
    let mut lines: Vec<Line> = (0..6)
        .map(|row| {
            line(
                "Ordinary words fill the other rows of this page.",
                0.0,
                100.0 + row as f32 * 12.0,
            )
        })
        .collect();
    lines.push(styled(
        &[
            ("The", PLAIN),
            ("strong word", BOLD),
            ("and the", PLAIN),
            ("Another", UNCLEAR),
            ("Slanted Title", ITALIC),
            ("end here.", PLAIN),
        ],
        0.0,
        200.0,
    ));
    lines.push(styled(
        &[
            ("Never do that again!", red),
            ("Or perhaps only once a year.", pale),
        ],
        0.0,
        240.0,
    ));
    let book = book(vec![sheet(lines)]);
    let text = |text: &str, style: Style| Inline::Text(text.into(), style);
    let italic = Style {
        italic: true,
        ..NORMAL
    };
    let color = Some(0);
    assert_eq!(
        book.blocks[1].text,
        [
            text("The ", NORMAL),
            text("strong word", STRONG),
            text(" and the ", NORMAL),
            text("Another Slanted Title", italic),
            text(" end here.", NORMAL),
        ]
    );
    assert_eq!(
        book.blocks[2].text,
        [
            text("Never do that again!", Style { color, ..STRONG }),
            text(" Or perhaps only once a year.", Style { color, ..NORMAL }),
        ]
    );
    assert_eq!(book.colors.len(), 1);
    assert!(book.colors[0][0] > 190 && book.colors[0][1] < 60);
}

#[test]
fn numbered_items_are_found_and_sorted() {
    let left = [
        "Tip No. 1: Whales sing.",
        "Tip No. 2: Seals bark. Tip No. 3: Crabs click.",
        "Tip No. 7: Eels hum.",
    ];
    let right = [
        "Tip No. 4: Gulls cry.",
        "Tio No. 5: Rays glide.",
        "Tips No. 6-7: What fish say",
        "Nothing at all.",
        "Tip No. 8: Dogs talk.",
    ];
    let column = |texts: &[&str], x: f32| -> Vec<Line> {
        let rows = texts.iter().enumerate();
        rows.map(|(row, text)| {
            let label = text
                .split_once(": ")
                .map_or(0, |(label, _)| label.len() + 1);
            let parts = [(&text[..label], BOLD), (&text[label..], PLAIN)];
            styled(&parts, x, 50.0 + row as f32 * 30.0)
        })
        .collect()
    };
    let mut lines = column(&left[..2], 0.0);
    lines.extend(column(&right, 260.0));
    let book = book(vec![
        scan(
            vec![
                area(Kind::Text, true, rect(250.0, 40.0, 500.0, 200.0)),
                area(Kind::Text, true, rect(0.0, 40.0, 245.0, 200.0)),
            ],
            lines,
        ),
        sheet(vec![line("Tip No. 9: Listen.", 0.0, 50.0)]),
        prose(),
    ]);
    assert_eq!(
        texts(&book)[..9],
        [
            "Tip No. 1: Whales sing.",
            "Tip No. 2: Seals bark.",
            "Tip No. 3: Crabs click.",
            "Tip No. 4: Gulls cry.",
            "Tip No. 5: Rays glide.",
            "Tips No. 6–7: What fish say",
            "Nothing at all.",
            "Tip No. 8: Dogs talk.",
            "Tip No. 9: Listen."
        ]
    );
    let ids: Vec<Option<&str>> = book.blocks.iter().map(|b| b.id.as_deref()).collect();
    assert_eq!(ids[0], Some("tip-1"));
    assert_eq!(ids[4], Some("tip-5"));
    assert_eq!(ids[6], None);
    assert_eq!(
        book.blocks[0].text[0],
        Inline::Text("Tip No. 1:".into(), STRONG)
    );
}

#[test]
fn a_reference_inside_a_sentence_is_not_an_item() {
    let mut lines: Vec<Line> = (1..8)
        .map(|n| line(&format!("Figure {n}. A boat."), 0.0, n as f32 * 40.0))
        .collect();
    lines.push(line(
        "It has oars, as in Figure 3. They are long.",
        0.0,
        400.0,
    ));
    let book = book(vec![prose(), sheet(lines)]);
    let texts = texts(&book);
    assert_eq!(texts[1], "Figure 1. A boat.");
    assert_eq!(texts[8], "It has oars, as in Figure 3. They are long.");
    assert_eq!(book.blocks[1].id.as_deref(), Some("figure-1"));
    assert_eq!(
        book.blocks[1].text,
        [
            Inline::Text("Figure 1.".into(), NORMAL),
            Inline::Text(" A boat.".into(), NORMAL)
        ]
    );
}

#[test]
fn lists_keep_their_items() {
    let book = book(vec![
        prose(),
        sheet(vec![
            line("Pack these things for the trip:", 0.0, 20.0),
            line("• A warm coat and a hat that", 0.0, 50.0),
            line("covers both ears", 10.0, 62.0),
            line("• Two maps", 0.0, 74.0),
            line("Then do this:", 0.0, 110.0),
            line("1. Lock the door.", 0.0, 140.0),
            line("2. Leave the key.", 0.0, 152.0),
            line("Good signs: Clear sky • Calm sea • A fresh", 0.0, 190.0),
            line("wind • Full tanks", 0.0, 202.0),
            line("1984 was a good year.", 0.0, 240.0),
        ]),
    ]);
    assert_eq!(
        texts(&book)[1..],
        [
            "Pack these things for the trip:",
            "* A warm coat and a hat that covers both ears",
            "* Two maps",
            "Then do this:",
            "1. Lock the door.",
            "2. Leave the key.",
            "* Good signs: Clear sky",
            "* Calm sea",
            "* A fresh wind",
            "* Full tanks",
            "1984 was a good year."
        ]
    );
}

#[test]
fn text_on_a_colored_panel_becomes_a_box() {
    let tinted = |text: &str, y: f32| Line {
        paper: ORANGE,
        ..line(text, 0.0, y)
    };
    let book = book(vec![scan(
        vec![
            area(Kind::Text, true, rect(0.0, 0.0, 400.0, 45.0)),
            area(Kind::Text, true, rect(0.0, 50.0, 400.0, 100.0)),
            area(Kind::Text, true, rect(0.0, 110.0, 400.0, 160.0)),
            area(Kind::Text, true, rect(0.0, 170.0, 400.0, 200.0)),
        ],
        vec![
            line("Text before the panel.", 0.0, 20.0),
            tinted("Text on the panel.", 60.0),
            line("Text after the panel.", 0.0, 120.0),
            tinted("BY SEA", 175.0),
        ],
    )]);
    let boxed: Vec<bool> = book.blocks.iter().map(|block| block.boxed).collect();
    assert_eq!(boxed, [false, true, false, false]);
    assert_eq!(book.blocks[3].shape, Shape::Heading(1));
}

#[test]
fn a_table_keeps_its_rows_and_columns() {
    let table = area(Kind::Table, true, rect(0.0, 0.0, 400.0, 200.0));
    let book = book(vec![scan(
        vec![table],
        vec![
            line("Summer", 120.0, 10.0),
            line("Winter", 260.0, 10.0),
            line("Clothes", 0.0, 40.0),
            line("Light shirts", 120.0, 40.0),
            line("Coat, gloves", 260.0, 40.0),
            line("and shorts", 120.0, 52.0),
            line("Food", 0.0, 80.0),
            line("Salad", 120.0, 80.0),
            line("Soup", 260.0, 80.0),
        ],
    )]);
    let Shape::Table { rows, header } = &book.blocks[0].shape else {
        panic!("{:?}", book.blocks);
    };
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| row.iter().map(|cell| plain(cell)).collect())
        .collect();
    assert!(header);
    assert_eq!(
        rows,
        [
            ["", "Summer", "Winter"],
            ["Clothes", "Light shirts and shorts", "Coat, gloves"],
            ["Food", "Salad", "Soup"]
        ]
    );
}

#[test]
fn headings_get_their_level_from_their_size() {
    let mut areas = Vec::new();
    let mut lines = Vec::new();
    let mut add = |text: &str, ink: Ink, y: f32| {
        let kind = match ink.size > PLAIN.size {
            true => Kind::Heading,
            false => Kind::Text,
        };
        areas.push(area(kind, true, rect(0.0, y, 400.0, y + ink.size * 1.5)));
        lines.push(styled(&[(text, ink)], 0.0, y));
    };
    for (index, name) in ["Chapter 1: Boats", "Chapter 2"].into_iter().enumerate() {
        let y = index as f32 * 280.0;
        add(name, TITLE, y);
        if index == 1 {
            add("Oars", TITLE, y + 60.0);
        }
        add("Wood", LARGE, y + 120.0);
        add("It floats on water and it burns well.", PLAIN, y + 160.0);
        add("Everything there is to know.", LARGE, y + 200.0);
    }
    let book = book(vec![scan(areas, lines)]);
    assert_eq!(
        texts(&book),
        [
            "# Chapter 1 / Boats",
            "## Wood",
            "It floats on water and it burns well.",
            "Everything there is to know.",
            "# Chapter 2 / Oars",
            "## Wood",
            "It floats on water and it burns well.",
            "Everything there is to know."
        ]
    );
}

#[test]
fn the_printed_contents_page_names_the_chapters() {
    let contents = sheet(vec![
        styled(&[("Contents", LARGE)], 0.0, 20.0),
        line("Before We Start ... 2", 0.0, 60.0),
        line("Chapter 1: Boats and Ships 3", 0.0, 80.0),
        line("Chapter 2: Harbors 5", 0.0, 100.0),
    ]);
    let opener = |lines: Vec<Line>, number: &str| {
        let mut scan = numbered("", number, "");
        scan.lines.remove(0);
        scan.lines.extend(lines);
        scan
    };
    let garbled = Line {
        confidence: 0.6,
        ..styled(&[("B0ATS AMD", TITLE)], 0.0, 200.0)
    };
    let book = book(vec![
        contents,
        opener(
            vec![
                styled(&[("Before We Start", LARGE)], 0.0, 50.0),
                line("Read this first.", 0.0, 100.0),
            ],
            "2",
        ),
        opener(vec![line("CHAPTER 1", 0.0, 50.0), garbled], "3"),
        opener(vec![line("Ships are large boats.", 0.0, 100.0)], "4"),
        opener(vec![line("The harbor is quiet.", 0.0, 100.0)], "5"),
    ]);
    assert!(book.listed);
    assert_eq!(
        texts(&book),
        [
            "[1]",
            "[2]",
            "# Before We Start",
            "Read this first.",
            "[3]",
            "# Chapter 1 / Boats and Ships",
            "[4]",
            "Ships are large boats.",
            "[5]",
            "# Chapter 2 / Harbors",
            "The harbor is quiet."
        ]
    );
}

fn mark(title: &str, level: u8, sheet: usize) -> Mark {
    Mark {
        title: title.into(),
        level,
        sheet,
        height: None,
    }
}

#[test]
fn bookmarks_name_the_chapters_and_their_level() {
    let text = "The keeper climbed the stairs and lit the lamp before the first ship came.";
    let page = |rows: &[(&str, f32)]| {
        let areas = rows
            .iter()
            .map(|&(_, y)| area(Kind::Text, true, rect(0.0, y - 5.0, 400.0, y + 15.0)));
        let lines = rows.iter().map(|&(text, y)| line(text, 0.0, y));
        scan(areas.collect(), lines.collect())
    };
    let sheets = || {
        vec![
            page(&[("CHAPTER ONE", 40.0), ("The Stairs", 70.0), (text, 200.0)]),
            page(&[
                ("The Lamp", 40.0),
                (text, 100.0),
                ("The Lamp", 300.0),
                (text, 360.0),
            ]),
            page(&[(text, 100.0), ("2 The Harbour", 200.0), (text, 300.0)]),
        ]
    };
    let marks = [
        mark("The Stairs", 2, 0),
        Mark {
            height: Some(0.49),
            ..mark("The Lamp", 4, 1)
        },
        mark("The Harbour", 2, 2),
        mark("Not in the book", 4, 2),
    ];
    let shapes = |book: &Book| -> Vec<(u8, String)> {
        let named = book.blocks.iter().filter_map(|block| match block.shape {
            Shape::Heading(level) => Some((level, plain(&block.text))),
            _ => None,
        });
        named.collect()
    };
    let found = crate::book::book(sheets(), &marks);
    assert_eq!(
        shapes(&found),
        [
            (1, "CHAPTER ONE / The Stairs".to_string()),
            (2, "The Lamp".to_string()),
            (1, "2 The Harbour".to_string()),
        ]
    );
    let strange = [
        mark("Page 1", 1, 0),
        mark("Page 2", 1, 1),
        mark("Page 3", 1, 2),
    ];
    let found = crate::book::book(sheets(), &strange);
    assert!(
        !shapes(&found)
            .iter()
            .any(|(_, title)| title.contains("Page"))
    );
}

#[test]
fn words_without_a_space_are_split_where_the_page_shows_a_gap() {
    let mut glued = line("Oldboats leak and houseboats creak.", 0.0, 50.0);
    glued.words[0].seams = vec![(0.36, 3.0)];
    let book = book(vec![prose(), sheet(vec![glued])]);
    assert_eq!(texts(&book)[1], "Old boats leak and houseboats creak.");
}

struct Canvas(image::RgbImage);

impl Canvas {
    fn new(paper: [u8; 3]) -> Self {
        Canvas(image::RgbImage::from_pixel(900, 120, image::Rgb(paper)))
    }

    fn letter(&mut self, x: f32, stem: f32, tall: f32, slant: f32, color: [u8; 3]) {
        for y in 0..tall as u32 {
            let left = x + slant * y as f32;
            for x in 0..stem as u32 {
                let at = (left as u32 + x, 80 - y);
                self.0.put_pixel(at.0, at.1, image::Rgb(color));
            }
        }
    }

    fn word(&mut self, x: &mut f32, letters: usize, ink: Ink) {
        for index in 0..letters {
            let tall = if index == 0 { 0.7 } else { 0.48 };
            let stem = ink.weight * ink.size;
            self.letter(*x, stem, tall * ink.size, ink.slant, ink.color);
            *x += stem + ink.size * 0.08;
        }
        *x += ink.size * 0.3;
    }

    fn mark(&mut self, x: &mut f32, size: f32, color: [u8; 3]) {
        for column in 0..(size * 0.3) as u32 {
            for y in 0..(size * 0.3) as u32 {
                let at = (*x as u32 + column, 80 - (size * 0.1) as u32 - y);
                self.0.put_pixel(at.0, at.1, image::Rgb(color));
            }
        }
        *x += size * 0.7;
    }

    fn look(&self, from: f32, to: f32, text: &str) -> Look {
        look(&self.0, &rect(from, 30.0, to, 95.0), text)
    }
}

#[test]
fn the_look_of_each_word_is_measured() {
    let size = 60.0;
    let mut canvas = Canvas::new(WHITE);
    let mut x = 20.0;
    for ink in [
        Ink { size, ..PLAIN },
        Ink { size, ..BOLD },
        Ink { size, ..ITALIC },
        Ink {
            size,
            color: RED,
            ..PLAIN
        },
    ] {
        canvas.word(&mut x, 5, ink);
    }
    let look = canvas.look(18.0, x, "Hnnnn Hnnnn Hnnnn Hnnnn");
    assert_eq!(look.paper, WHITE);
    let words = &look.words;
    assert_eq!(words.len(), 4);
    for word in words {
        assert!((word.size - size).abs() < 4.0, "{word:?}");
        assert!((word.base - 81.0).abs() < 2.0, "{word:?}");
    }
    assert!(words[1].weight > words[0].weight * 1.7);
    assert_eq!(words[0].slant, 0.0);
    assert!((0.15..=0.25).contains(&words[2].slant), "{:?}", words[2]);
    assert_eq!(words[0].color, BLACK);
    assert_eq!(words[3].color, RED);
}

#[test]
fn small_marks_between_the_words_become_bullets() {
    for color in [BLACK, [255, 170, 60]] {
        let ink = Ink {
            size: 60.0,
            ..PLAIN
        };
        let mut canvas = Canvas::new(ORANGE);
        let mut x = 40.0;
        canvas.mark(&mut x, ink.size, color);
        let start = x;
        canvas.word(&mut x, 5, ink);
        canvas.word(&mut x, 5, ink);
        x += ink.size * 0.2;
        canvas.mark(&mut x, ink.size, color);
        canvas.word(&mut x, 5, ink);
        let look = canvas.look(start, x, "Hnnnn Hnnn! Hnnnn");
        let texts: Vec<&str> = look.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["•", "Hnnnn", "Hnnn!", "•", "Hnnnn"], "{color:?}");
    }
}

fn long_book(count: usize) -> Book {
    let text = |text: String| vec![Inline::Text(text, NORMAL)];
    let block = |shape: Shape, text: Vec<Inline>| Block {
        shape,
        text,
        large: false,
        boxed: false,
        id: None,
        origins: Vec::new(),
    };
    let mut blocks = Vec::new();
    for n in 0..count {
        if n > 1 {
            blocks.push(block(Shape::Page(n - 1), Vec::new()));
        }
        let say = "Say \u{1}\"thank you\". ".repeat(300);
        blocks.push(block(Shape::Paragraph, text(say)));
    }
    Book {
        blocks,
        ..Book::default()
    }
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

fn write(path: &Path, book: &Book, cover: Option<&[u8]>) {
    let picture = &mut |at: usize| book.pictures[at].finished();
    epub::write(path, &metadata(), book, cover, picture).unwrap();
}

fn metadata() -> Metadata {
    Metadata {
        title: Some("Cats & Dogs".into()),
        authors: vec!["A < B".into()],
        languages: vec!["eng".into()],
        uuid: Some("00000000-0000-4000-8000-000000000001".into()),
        ..Metadata::default()
    }
}

fn check_links(files: &HashMap<String, Vec<u8>>) -> Vec<String> {
    let text = |name: &str| String::from_utf8(files[name].clone()).unwrap();
    let navigation = text("OEBPS/nav.xhtml");
    let navigation = parse(&navigation);
    let links = navigation
        .descendants()
        .filter(|n| n.tag_name().name() == "a");
    links
        .map(|link| {
            let target = link.attribute("href").unwrap();
            let (file, id) = target.split_once('#').unwrap_or((target, ""));
            let part = text(&format!("OEBPS/{file}"));
            let part = parse(&part);
            assert!(id.is_empty() || part.descendants().any(|n| n.attribute("id") == Some(id)));
            link.text().unwrap().to_string()
        })
        .collect()
}

#[test]
fn the_epub_lists_its_parts_and_pages_and_converts_to_azw3() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    let cover = pdf::cover(&image::RgbImage::from_pixel(
        60,
        90,
        image::Rgb([200, 30, 30]),
    ))
    .unwrap();
    write(&path, &long_book(60), Some(&cover));

    let raw = fs::read(&path).unwrap();
    assert_eq!(&raw[30..58], b"mimetypeapplication/epub+zip");
    let files = read(&path);
    let package = String::from_utf8(files["OEBPS/content.opf"].clone()).unwrap();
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
    assert_eq!(files.len(), items.len() + 4);
    let links = check_links(&files);
    assert_eq!(links.len(), 4 + 58);
    assert!(links[0].starts_with("Pages 1–"), "{links:?}");

    let azw3 = dir.path().join("book.azw3");
    shelfmark_convert::epub_to_azw3(&path, &azw3, &metadata(), None).unwrap();
    assert!(fs::metadata(azw3).unwrap().len() > 10_000);
}

#[test]
fn the_epub_keeps_headings_lists_boxes_and_tables() {
    let text = |text: &str| vec![Inline::Text(text.into(), NORMAL)];
    let block = |shape: Shape, text: Vec<Inline>| Block {
        shape,
        text,
        large: false,
        boxed: false,
        id: None,
        origins: Vec::new(),
    };
    let mut title = text("Chapter 1");
    title.push(Inline::Break);
    title.extend(text("Cats & <more>"));
    let red = Style {
        color: Some(0),
        ..STRONG
    };
    let book = Book {
        blocks: vec![
            block(Shape::Paragraph, text("Before")),
            block(Shape::Page(1), Vec::new()),
            block(Shape::Heading(1), title),
            block(Shape::Heading(3), text("Paws")),
            Block {
                id: Some("tip-1".into()),
                large: true,
                ..block(
                    Shape::Paragraph,
                    vec![
                        Inline::Text("Tip No. 1:".into(), red),
                        Inline::Text(" Feed ".into(), NORMAL),
                        Inline::Page(2),
                        Inline::Text("it.".into(), NORMAL),
                    ],
                )
            },
            Block {
                boxed: true,
                ..block(Shape::Paragraph, text("In a box:"))
            },
            Block {
                boxed: true,
                ..block(Shape::Bullet, text("one"))
            },
            block(Shape::Numbered(4), text("four")),
            block(Shape::Heading(2), text("Tails")),
            block(
                Shape::Table {
                    rows: vec![vec![Vec::new(), text("Cat")], vec![text("Legs"), text("4")]],
                    header: true,
                },
                Vec::new(),
            ),
            block(Shape::Heading(1), text("Dogs")),
        ],
        colors: vec![[210, 30, 40]],
        listed: true,
        ..Book::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    write(&path, &book, None);
    let files = read(&path);
    assert_eq!(
        check_links(&files),
        [
            "Chapter 1: Cats & <more>",
            "Paws",
            "Tails",
            "Dogs",
            "1",
            "2"
        ]
    );
    let part = String::from_utf8(files["OEBPS/part2.xhtml"].clone()).unwrap();
    let body = part.split_once("<body>\n").unwrap().1;
    let body = body.split_once("</body>").unwrap().0;
    assert_eq!(
        body,
        r#"<div epub:type="pagebreak" role="doc-pagebreak" id="p1" aria-label="1"></div>
<h1 id="h1"><span class="label">Chapter 1</span><br/>Cats &amp; &lt;more&gt;</h1>
<h3 id="h2">Paws</h3>
<p id="tip-1" class="large"><b class="c0">Tip No. 1:</b> Feed <span epub:type="pagebreak" role="doc-pagebreak" id="p2" aria-label="2"></span>it.</p>
<aside>
<p>In a box:</p>
<ul>
<li>one</li>
</ul>
</aside>
<ol>
<li value="4">four</li>
</ol>
<h2 id="h3">Tails</h2>
<table>
<tr><th></th><th>Cat</th></tr>
<tr><td>Legs</td><td>4</td></tr>
</table>
"#
    );
    let style = String::from_utf8(files["OEBPS/style.css"].clone()).unwrap();
    assert!(style.contains(".c0 { color: #d21e28; }"));
    let nav = String::from_utf8(files["OEBPS/nav.xhtml"].clone()).unwrap();
    let nav = parse(&nav);
    let mut items = nav.descendants().filter(|node| node.has_tag_name("li"));
    assert!(items.all(|item| item.children().filter(|c| c.has_tag_name("ol")).count() < 2));
    let azw3 = dir.path().join("book.azw3");
    shelfmark_convert::epub_to_azw3(&path, &azw3, &metadata(), None).unwrap();
}

struct Sheet {
    image: image::RgbImage,
    areas: Vec<Area>,
    lines: Vec<Line>,
}

impl Sheet {
    fn new(paper: [u8; 3]) -> Self {
        Sheet {
            image: image::RgbImage::from_pixel(600, 900, image::Rgb(paper)),
            areas: Vec::new(),
            lines: Vec::new(),
        }
    }

    fn fill(mut self, rect: Rect, color: impl Fn(u32, u32) -> Option<[u8; 3]>) -> Self {
        for y in rect.y0 as u32..rect.y1 as u32 {
            for x in rect.x0 as u32..rect.x1 as u32 {
                if let Some(color) = color(x, y) {
                    self.image.put_pixel(x, y, image::Rgb(color));
                }
            }
        }
        self
    }

    fn panel(self, rect: Rect, color: [u8; 3]) -> Self {
        self.fill(rect, |_, _| Some(color))
    }

    fn photo(self, rect: Rect, seed: u32) -> Self {
        self.fill(rect, |x, y| Some(grain(x, y, seed)))
    }

    fn line(self, line: Line) -> Self {
        let mut inked = self.ink(&line, BLACK);
        inked.lines.push(line);
        inked
    }

    fn ink(self, line: &Line, color: [u8; 3]) -> Self {
        line.words.iter().fold(self, |sheet, word| {
            let word = rect(word.x0, line.rect.y0, word.x1, line.rect.y1);
            sheet.fill(word, |x, _| (x % 5 < 2).then_some(color))
        })
    }

    fn text(self, text: &str, x: f32, y: f32) -> Self {
        self.line(line(text, x, y))
    }

    fn area(mut self, kind: Kind, rect: Rect) -> Self {
        self.areas.push(area(kind, kind != Kind::Picture, rect));
        self
    }

    fn scan(mut self) -> Scan {
        let paper = crate::look::paper(&self.image);
        let pictures = pictures::find(&self.image, paper, &mut self.lines, &self.areas).unwrap();
        Scan {
            unread: unread(&self.image, &self.lines, &self.areas, &pictures),
            pictures,
            areas: self.areas,
            lines: self.lines,
            paper,
            skew: 0.0,
            width: 600.0,
            height: 900.0,
        }
    }
}

fn grain(x: u32, y: u32, seed: u32) -> [u8; 3] {
    let shade = ((x / 6 * 7 + y / 6 * 13 + seed * 5) * 37 % 180) as u8;
    [shade, shade / 2 + 40, 200 - shade]
}

fn is_near(found: &Rect, want: Rect) -> bool {
    let pairs = [
        (found.x0, want.x0),
        (found.y0, want.y0),
        (found.x1, want.x1),
        (found.y1, want.y1),
    ];
    pairs.iter().all(|(a, b)| (a - b).abs() <= 6.0)
}

fn figures(book: &Book) -> Vec<&[Figure]> {
    let shown = book.blocks.iter().filter_map(|block| match &block.shape {
        Shape::Pictures(figures) => Some(figures.as_slice()),
        _ => None,
    });
    shown.collect()
}

fn cover() -> Scan {
    Sheet::new(WHITE).scan()
}

#[test]
fn a_photo_is_cut_out_and_page_furniture_is_not() {
    let photo = rect(100.0, 300.0, 400.0, 500.0);
    let scan = Sheet::new(WHITE)
        .panel(rect(30.0, 40.0, 570.0, 52.0), BLACK)
        .panel(rect(30.0, 260.0, 570.0, 262.0), BLACK)
        .panel(rect(299.0, 560.0, 301.0, 800.0), BLACK)
        .panel(rect(40.0, 100.0, 560.0, 220.0), ORANGE)
        .text("Words on a plain orange panel.", 60.0, 140.0)
        .text("Words below the photo.", 100.0, 520.0)
        .photo(photo, 1)
        .scan();
    let [picture] = &scan.pictures[..] else {
        panic!("{:?}", scan.pictures.len());
    };
    assert!(is_near(&picture.rect, photo), "{:?}", picture.rect);
    assert!(!picture.whole);
    assert!(scan.lines.iter().all(|line| line.place == Place::Text));
}

#[test]
fn a_cut_out_shape_stands_on_white() {
    let gray = [200, 196, 190];
    let disc = |x: u32, y: u32| (x as i32 - 300).pow(2) + (y as i32 - 450).pow(2) < 150 * 150;
    let scan = Sheet::new(gray)
        .fill(rect(150.0, 300.0, 450.0, 600.0), |x, y| {
            disc(x, y).then(|| grain(x, y, 1))
        })
        .text("Words in the corner", 150.0, 302.0)
        .scan();
    let picture = &scan.pictures[0];
    let shape = rect(150.0, 300.0, 450.0, 600.0);
    assert!(is_near(&picture.rect, shape), "{:?}", picture.rect);
    let image = image::load_from_memory(&picture.finished().unwrap()).unwrap();
    let image = image.into_rgb8();
    let (width, height) = image.dimensions();
    for (x, y) in [(4, 4), (width - 5, 4), (4, height - 5), (60, 12)] {
        let corner = image.get_pixel(x, y).0;
        assert!(corner.iter().all(|&c| c > 245), "{corner:?} at {x},{y}");
    }
    let middle = image.get_pixel(width / 2, height / 2).0;
    assert!(middle.iter().any(|&c| c < 200), "{middle:?}");
}

#[test]
fn a_row_of_pictures_becomes_a_strip_with_captions() {
    let strip = |captions: [&str; 3]| {
        let sheet = Sheet::new(WHITE).text("What to wear on a boat", 40.0, 100.0);
        let places = [40.0, 220.0, 400.0].into_iter().zip(captions);
        places
            .enumerate()
            .fold(sheet, |sheet, (index, (x, caption))| {
                sheet
                    .photo(rect(x, 200.0, x + 150.0, 320.0), index as u32)
                    .text(caption, x + 50.0, 326.0)
            })
    };
    let words = ["ALWAYS", "SOMETIMES", "NEVER"];
    let mut scans = vec![cover()];
    scans.extend((0..5).map(|_| strip(words).scan()));
    scans.push(strip(["ALWAVS", "SOMETIMES", "1984"]).scan());
    for (index, scan) in scans.iter_mut().enumerate() {
        for picture in &mut scan.pictures {
            picture.rect.y0 += index as f32 * 40.0;
            picture.rect.y1 += index as f32 * 40.0;
        }
    }
    let book = book(scans);
    let strips = figures(&book);
    assert_eq!(strips.len(), 6);
    let captions = |strip: &[Figure]| {
        let captions = strip.iter().map(|figure| plain(&figure.caption));
        captions.collect::<Vec<_>>()
    };
    assert_eq!(captions(strips[0]), words);
    assert_eq!(captions(strips[5]), ["ALWAYS", "SOMETIMES", "1984"]);
    assert!((strips[0][0].width - 0.25).abs() < 0.02);
    assert!(texts(&book).iter().all(|text| !text.contains("NEVER")));
}

#[test]
fn words_in_a_picture_describe_it_and_text_flows_past() {
    let chart = rect(100.0, 300.0, 500.0, 600.0);
    let sheet = Sheet::new(WHITE)
        .photo(chart, 1)
        .panel(rect(180.0, 380.0, 300.0, 410.0), RED)
        .area(Kind::Text, rect(40.0, 90.0, 560.0, 130.0))
        .area(Kind::Picture, chart)
        .area(Kind::Text, rect(40.0, 640.0, 560.0, 680.0))
        .text("The old boat went out to the", 40.0, 100.0)
        .text("harbor and came back.", 40.0, 650.0)
        .text("Fresh fish", 200.0, 390.0);
    let book = book(vec![cover(), sheet.scan()]);
    assert_eq!(
        texts(&book),
        ["The old boat went out to the harbor and came back.", ""]
    );
    let shown = figures(&book);
    assert_eq!(shown[0][0].alt, "Fresh fish");
    assert!(shown[0][0].caption.is_empty());
}

#[test]
fn a_chart_stays_in_one_piece_with_its_labels() {
    let place = rect(120.0, 200.0, 500.0, 420.0);
    let mut sheet = Sheet::new(WHITE)
        .area(Kind::Chart, place)
        .area(Kind::Caption, rect(150.0, 440.0, 450.0, 456.0))
        .panel(rect(140.0, 200.0, 142.0, 400.0), BLACK)
        .panel(rect(140.0, 398.0, 500.0, 400.0), BLACK)
        .text("Boats", 105.0, 202.0)
        .text("Figure 2. Boats in each year", 150.0, 442.0);
    for (index, year) in ["1900", "1920", "1940"].into_iter().enumerate() {
        let x = 180.0 + index as f32 * 100.0;
        let bar = rect(x, 250.0 + index as f32 * 30.0, x + 50.0, 398.0);
        sheet = sheet.panel(bar, [RED, ORANGE, [40, 110, 150]][index]);
        sheet = sheet.text(year, x + 10.0, 406.0);
    }
    let book = book(vec![cover(), sheet.scan()]);
    assert_eq!(texts(&book), [""]);
    let [[chart]] = figures(&book)[..] else {
        panic!("{:?}", figures(&book));
    };
    let mut words: Vec<&str> = chart.alt.split(", ").collect();
    words.sort_unstable();
    assert_eq!(words, ["1900", "1920", "1940", "Boats"]);
    assert_eq!(plain(&chart.caption), "Figure 2. Boats in each year");
    let rect = &book.pictures[chart.picture].rect;
    assert!(rect.x0 < 106.0 && rect.x1 > 498.0, "{rect:?}");
}

#[test]
fn a_drawing_keeps_its_straight_lines() {
    let place = rect(100.0, 300.0, 400.0, 500.0);
    let drawing = |sheet: Sheet| {
        sheet
            .panel(rect(110.0, 310.0, 390.0, 312.0), BLACK)
            .panel(rect(110.0, 488.0, 390.0, 490.0), BLACK)
            .panel(rect(110.0, 310.0, 112.0, 490.0), BLACK)
            .panel(rect(388.0, 310.0, 390.0, 490.0), BLACK)
            .fill(rect(180.0, 350.0, 320.0, 450.0), |x, y| {
                (x.abs_diff(y) % 16 < 3).then_some(BLACK)
            })
    };
    let rule = rect(30.0, 200.0, 570.0, 202.0);
    let sheet = drawing(Sheet::new(WHITE).panel(rule, BLACK)).area(Kind::Picture, place);
    let scan = sheet.scan();
    let [picture] = &scan.pictures[..] else {
        panic!("{:?}", scan.pictures.len());
    };
    assert!(is_near(&picture.rect, rect(110.0, 310.0, 390.0, 490.0)));
}

#[test]
fn a_photo_is_taken_out_of_a_colored_box() {
    let photo = rect(60.0, 320.0, 200.0, 440.0);
    let mut sheet = Sheet::new(WHITE)
        .panel(rect(40.0, 300.0, 560.0, 500.0), ORANGE)
        .photo(photo, 1)
        .area(Kind::Text, rect(215.0, 320.0, 540.0, 380.0));
    for row in 0..4 {
        sheet = sheet.line(Line {
            paper: ORANGE,
            ..line(
                "The tide decides when boats leave.",
                220.0,
                325.0 + row as f32 * 13.0,
            )
        });
    }
    let scan = sheet.scan();
    let [picture] = &scan.pictures[..] else {
        panic!("{:?}", scan.pictures.len());
    };
    assert!(is_near(&picture.rect, photo), "{:?}", picture.rect);
    assert!(scan.lines.iter().all(|line| line.place == Place::Text));
}

#[test]
fn a_title_below_a_picture_is_its_caption() {
    let photo = rect(100.0, 300.0, 500.0, 600.0);
    let caption = rect(100.0, 606.0, 400.0, 622.0);
    let sheet = Sheet::new(WHITE)
        .photo(photo, 1)
        .area(Kind::Picture, photo)
        .area(Kind::Caption, caption)
        .area(Kind::Text, rect(40.0, 700.0, 560.0, 730.0))
        .text("The harbor in the winter of 1984", 100.0, 608.0)
        .text("Nobody was there.", 40.0, 710.0);
    let book = book(vec![cover(), sheet.scan()]);
    assert_eq!(texts(&book), ["", "Nobody was there."]);
    let shown = figures(&book);
    assert_eq!(
        plain(&shown[0][0].caption),
        "The harbor in the winter of 1984"
    );
}

#[test]
fn a_page_that_is_one_photo_is_kept_whole() {
    let page = rect(0.0, 0.0, 600.0, 900.0);
    let photo = || Sheet::new(WHITE).photo(page, 1).scan();
    let scan = photo();
    assert!(scan.pictures[0].whole);
    assert_eq!(scan.pictures[0].rect, page);
    let after = sheet(vec![line("The boats are back.", 0.0, 50.0)]);
    let book = book(vec![photo(), photo(), after]);
    assert_eq!(texts(&book), ["", "The boats are back."]);
    assert_eq!(figures(&book)[0][0].picture, 1);
}

#[test]
fn a_logo_on_every_page_is_left_out() {
    let page = |seed: u32| {
        let photo = rect(100.0, 200.0 + seed as f32 * 50.0, 400.0, 500.0);
        Sheet::new(WHITE)
            .photo(rect(500.0, 820.0, 550.0, 870.0), 0)
            .photo(photo, seed)
            .scan()
    };
    let scans: Vec<Scan> = (0..4).map(page).collect();
    assert!(scans.iter().all(|scan| scan.pictures.len() == 2));
    let book = book(scans);
    let shown: Vec<usize> = figures(&book).iter().map(|row| row[0].picture).collect();
    assert_eq!(shown, [2, 4, 6]);
}

#[test]
fn the_epub_shows_pictures_with_their_words() {
    let photo = |x: f32, seed: u32| (rect(x, 200.0, x + 150.0, 320.0), seed);
    let strip = [photo(40.0, 1), photo(220.0, 2)]
        .into_iter()
        .fold(Sheet::new(WHITE), |sheet, (rect, seed)| {
            sheet.photo(rect, seed)
        })
        .text("Cats", 80.0, 326.0)
        .text("Dogs", 260.0, 326.0);
    let chart = rect(100.0, 300.0, 400.0, 600.0);
    let chart = Sheet::new(WHITE)
        .photo(chart, 3)
        .area(Kind::Picture, chart)
        .text("Fish & <more>", 200.0, 390.0);
    let book = book(vec![cover(), strip.scan(), chart.scan()]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    write(&path, &book, None);
    let files = read(&path);
    let part = String::from_utf8(files["OEBPS/part1.xhtml"].clone()).unwrap();
    parse(&part);
    let body = part.split_once("<body>\n").unwrap().1;
    assert_eq!(
        body.split_once("</body>").unwrap().0,
        r#"<table class="strip" role="presentation">
<tr><td style="width: 50%"><img src="images/1.jpg" alt=""/></td><td style="width: 50%"><img src="images/2.jpg" alt=""/></td></tr>
<tr><td style="width: 50%">Cats</td><td style="width: 50%">Dogs</td></tr>
</table>
<figure><img src="images/3.jpg" alt="Fish &amp; &lt;more&gt;" style="width: 65%"/></figure>
"#
    );
    let package = String::from_utf8(files["OEBPS/content.opf"].clone()).unwrap();
    for name in ["images/1.jpg", "images/2.jpg", "images/3.jpg"] {
        assert!(package.contains(&format!("href=\"{name}\"")));
        assert!(image::load_from_memory(&files[&format!("OEBPS/{name}")]).is_ok());
    }
    let azw3 = dir.path().join("book.azw3");
    shelfmark_convert::epub_to_azw3(&path, &azw3, &metadata(), None).unwrap();
}

fn blurred() -> Line {
    line("Nobody could read this caption", 60.0, 130.0)
}

fn unclear() -> Scan {
    let red = rect(40.0, 100.0, 560.0, 170.0);
    Sheet::new(WHITE)
        .panel(rect(40.0, 40.0, 560.0, 52.0), BLACK)
        .panel(red, RED)
        .ink(&blurred(), WHITE)
        .area(Kind::Text, red)
        .photo(rect(100.0, 500.0, 500.0, 800.0), 1)
        .line(sure("The first line was hard to raed", 60.0, 300.0, 0.7))
        .line(sure("and so was the secomd line.", 60.0, 314.0, 0.8))
        .text("This one was easy to read.", 60.0, 328.0)
        .scan()
}

#[test]
fn unsure_lines_and_text_that_was_not_read_are_marked() {
    let book = book(vec![cover(), unclear()]);
    let spots: Vec<&str> = book.spots.iter().map(|spot| spot.text.as_str()).collect();
    let unsure = "The first line was hard to raed and so was the secomd line.";
    assert_eq!(spots, ["", unsure]);
    assert!(book.spots.iter().all(|spot| spot.page == 1 && !spot.done));
    let [x0, y0, x1, y1] = book.spots[0].rect;
    let found = rect(x0 * 600.0, y0 * 900.0, x1 * 600.0, y1 * 900.0);
    assert!(is_near(&found, blurred().rect));
    let read = book.blocks.iter().find(|block| !block.text.is_empty());
    let [origin] = read.unwrap().origins.as_slice() else {
        panic!("the text stands on one page");
    };
    assert_eq!(origin.page, 1);
    assert_eq!(origin.rect[1], 0.3333);
}

#[test]
fn a_corrected_book_is_written_without_reading_the_pdf_again() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (
        dir.path().join("first.epub"),
        dir.path().join("second.epub"),
    );
    write(
        &first,
        &book(vec![cover(), unclear(), prose()]),
        Some(b"cover"),
    );
    let saved = serde_json::to_value(review(&first).unwrap().unwrap()).unwrap();
    let blocks = saved["blocks"].as_array().unwrap();
    let place = |wanted: &str| {
        let texts = blocks.iter().map(|block| block["text"].to_string());
        texts
            .into_iter()
            .position(|text| text.contains(wanted))
            .unwrap()
    };
    let shown = blocks
        .iter()
        .position(|block| block["shape"]["pictures"].is_array());
    let picture = shown.unwrap();
    let mut fixed = blocks[place("raed")].clone();
    fixed["text"] = serde_json::json!([
        { "text": ["The first line was ", {}] },
        { "text": ["easy", { "bold": true, "color": 7 }] },
        { "page": 5 },
        { "text": [" & short.", {}] },
    ]);
    let added = serde_json::json!({
        "shape": { "heading": 9 },
        "text": [{ "text": ["A new title", {}] }],
        "large": false,
        "boxed": false,
        "id": "\" onload=\"",
        "origins": [{ "page": 99, "rect": [0.0, 0.0, 1.0, 1.0] }],
    });
    let empty = serde_json::json!({
        "shape": "bullet",
        "text": [{ "text": ["  ", {}] }, { "page": 5 }, { "page": 6 }],
        "large": false, "boxed": false, "id": null, "origins": [],
    });
    let changes = |version: &serde_json::Value| {
        let blocks = serde_json::json!([added, fixed, empty, picture, picture, 9999]);
        let changes = serde_json::json!({ "version": version, "blocks": blocks, "done": [1], "read": { "0": "easy" } });
        serde_json::from_value(changes).unwrap()
    };
    revise(&first, &second, &metadata(), changes(&saved["version"])).unwrap();

    let (before, files) = (read(&first), read(&second));
    let body = std::str::from_utf8(&files["OEBPS/part1.xhtml"]).unwrap();
    parse(body);
    assert!(body.contains("<h4 id=\"h1\">A new title</h4>"));
    assert!(body.contains("The first line was <b>easy</b><span epub:type=\"pagebreak\""));
    assert!(body.contains("</span> &amp; short.</p>"));
    assert!(body.contains("id=\"p6\""));
    assert_eq!(body.matches("<img").count(), 1);
    assert_eq!(files["OEBPS/images/1.jpg"], before["OEBPS/images/1.jpg"]);
    assert_eq!(files["OEBPS/cover.jpg"], b"cover");
    check_links(&files);

    let again = review(&second).unwrap().unwrap();
    assert_eq!(again.open_spots(), 1);
    let again = serde_json::to_value(again).unwrap();
    assert_ne!(again["version"], saved["version"]);
    assert_eq!(again["spots"][0]["text"], "easy");
    assert_eq!(again["blocks"].as_array().unwrap().len(), 4);
    let late = revise(&second, &first, &metadata(), changes(&saved["version"]));
    assert!(matches!(late, Err(Error::Changed)));
}

#[test]
fn closeups_show_the_page_and_its_spots() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.pdf");
    let picture = image::RgbImage::from_pixel(8, 8, image::Rgb([90, 120, 150]));
    let draw = "BT /F 10 Tf 20 200 Td (The lamp) Tj ET";
    fs::write(&path, file(draw, &pdf::cover(&picture).unwrap(), 8, 8)).unwrap();
    let rects = [[0.4, 0.3, 0.6, 0.4], [0.9, 0.95, 1.0, 1.0], [0.0; 4]];
    let shown = closeups(&path, 0, 1000, &rects).unwrap().unwrap();
    let size = |jpeg: &[u8]| {
        let image = image::load_from_memory(jpeg).unwrap();
        (image.width(), image.height())
    };
    assert_eq!(size(&shown.page), (666, 1000));
    let spots: Vec<_> = shown.spots.iter().map(|jpeg| size(jpeg)).collect();
    assert_eq!(spots, [(500, 350), (250, 176), (82, 50)]);
    assert!(closeups(&path, 1, 1000, &rects).unwrap().is_none());
}

#[test]
fn an_epub_that_was_edited_elsewhere_is_not_reviewed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    write(&path, &long_book(2), None);
    assert!(review(&path).unwrap().is_some());
    let mut files = read(&path);
    files.get_mut("OEBPS/part1.xhtml").unwrap().push(b' ');
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    for (name, data) in &files {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
    assert!(review(&path).unwrap().is_none());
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

fn file(draw: &str, jpeg: &[u8], width: u32, height: u32) -> Vec<u8> {
    let image = format!(
        "<</Type/XObject/Subtype/Image/Width {width}/Height {height}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>\nstream\n",
        jpeg.len()
    );
    let map = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /X def /CMapType 2 def\n1 begincodespacerange <00> <FF> endcodespacerange\n1 beginbfrange <41> <7A> <E000> endbfrange\nendcmap end end";
    let stream = |text: &str| format!("<</Length {}>>\nstream\n{text}\nendstream", text.len());
    let font = |name: &str| format!("<</Type/Font/Subtype/Type1/BaseFont/{name}>>");
    let objects: [Vec<u8>; 11] = [
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 300]/Contents 4 0 R/Resources<</XObject<</Im 5 0 R>>/Font<</F 6 0 R/B 7 0 R/I 8 0 R/U 9 0 R/C 11 0 R>>>>>>".to_vec(),
        stream(draw).into_bytes(),
        [image.as_bytes(), jpeg, b"\nendstream"].concat(),
        font("Helvetica").into_bytes(),
        font("Helvetica-Bold").into_bytes(),
        font("Helvetica-Oblique").into_bytes(),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/ToUnicode 10 0 R>>".to_vec(),
        stream(map).into_bytes(),
        font("Courier").into_bytes(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    for (index, object) in objects.iter().enumerate() {
        out.extend(format!("{} 0 obj\n", index + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    out.extend(b"trailer\n<</Size 12/Root 1 0 R>>\n%%EOF\n");
    out
}

fn scanned(jpeg: &[u8], width: u32, height: u32) -> Vec<u8> {
    file("q 200 0 0 300 0 0 cm /Im Do Q", jpeg, width, height)
}

fn digital(draw: &str) -> Text {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("digital.pdf");
    let picture = image::RgbImage::from_pixel(8, 8, image::Rgb([90, 120, 150]));
    fs::write(&path, file(draw, &pdf::cover(&picture).unwrap(), 8, 8)).unwrap();
    let pdf = pdf::Pdf::open(&path).unwrap();
    pdf.text(0, &pdf.fonts(), &pdf.render(0))
}

fn rows(text: &Text) -> Vec<String> {
    text.lines
        .iter()
        .map(|line| line_text(&line.words))
        .collect()
}

#[test]
fn letters_are_read_from_a_digital_pdf_with_their_look() {
    let text = digital(
        "BT /F 10 Tf 20 200 Td (The ) Tj /B 10 Tf (strong) Tj /F 10 Tf ( and ) Tj /I 10 Tf (slanted) Tj /F 10 Tf (, then ) Tj 0.8 0.1 0.1 rg (red) Tj ET
         BT 0 g /F 10 Tf 20 180 Td (Water is H) Tj /F 6 Tf -2 Ts (2) Tj 0 Ts /F 10 Tf (O and a note) Tj /F 6 Tf 4 Ts (12) Tj ET",
    );
    assert_eq!(
        rows(&text),
        [
            "The strong and slanted, then red",
            "Water is H2O and a note12"
        ]
    );
    assert!(!text.missing);
    let words: Vec<&Word> = text.lines.iter().flat_map(|line| &line.words).collect();
    let find = |wanted: &str| {
        let word = words.iter().find(|word| word.text == wanted).unwrap();
        (word.face.unwrap(), word.color, word.glued)
    };
    assert!(find("strong").0.bold && !find("strong").0.italic);
    assert!(find("slanted").0.italic && !find("slanted").0.bold);
    assert_eq!(find("red").1, [204, 26, 26]);
    assert!(!find(",").0.italic && find(",").2);
    assert_eq!(find("2").0.script, Script::Lowered);
    assert_eq!(find("12").0.script, Script::Raised);
    assert!(find("12").2 && !find("note").2);
}

#[test]
fn spaced_letters_columns_and_large_initials_are_put_together() {
    let text = digital(
        "BT /F 10 Tf 20 280 Td 4 Tc (CHAPTER ONE) Tj ET
         BT 0 Tc /F 8 Tf 20 250 Td (Left column) Tj ET BT /F 8 Tf 110 250 Td (Right column) Tj ET
         BT /F 40 Tf 20 180 Td (T) Tj ET
         BT /F 10 Tf 45 200 Td (he lamp was lit) Tj 0 -12 Td (by the keeper) Tj ET
         BT /F 10 Tf 20 100 Td [(No)-250(space)-250(sign)] TJ ET",
    );
    let mut found = rows(&text);
    found.sort();
    assert_eq!(
        found,
        [
            "CHAPTER ONE",
            "Left column",
            "No space sign",
            "Right column",
            "The lamp was lit",
            "by the keeper",
        ]
    );
    let first = text.lines.iter().find(|line| line.words[0].text == "by");
    assert!(first.unwrap().rect.x0 < 100.0);
}

fn digital_page(draw: &str) -> Scan {
    let mut scan = sheet(digital(draw).lines);
    (scan.width, scan.height) = (833.0, 1250.0);
    scan.areas[0].rect = rect(0.0, 0.0, 833.0, 1100.0);
    scan
}

#[test]
fn code_keeps_its_lines_and_indents() {
    let first = digital_page(
        "BT /F 10 Tf 20 280 Td (The shed runs ) Tj /C 10 Tf (water\\(20\\)) Tj /F 10 Tf ( daily, as) Tj 0 -12 Td (shown in this listing:) Tj ET
         BT /C 8 Tf 20 240 Td 10 TL (fn water\\(minutes\\) {) Tj T* (    open\\(valve\\);) Tj T* T* (    if dry {) Tj T* (        wait\\(1\\);) Tj ET",
    );
    let second = digital_page(
        "BT /C 8 Tf 20 280 Td 10 TL (    }) Tj T* (}) Tj ET
         BT /F 10 Tf 20 240 Td (Then the valve is shut again.) Tj ET",
    );
    let made = book(vec![first, second]);
    let code = |text: &str| {
        Inline::Text(
            text.into(),
            Style {
                code: true,
                ..NORMAL
            },
        )
    };
    assert_eq!(made.blocks[0].text[1], code("water(20)"));
    assert!(matches!(made.blocks[1].shape, Shape::Code));
    assert_eq!(made.blocks.len(), 3);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("code.epub");
    write(&path, &made, None);
    let files = read(&path);
    let text = String::from_utf8(files["OEBPS/part1.xhtml"].clone()).unwrap();
    assert!(text.contains("runs <code>water(20)</code> daily"), "{text}");
    let listing = "<pre><code>fn water(minutes) {\n    open(valve);\n\n    if dry {\n        wait(1);\n    }\n}</code></pre>";
    assert!(text.contains(listing), "{text}");
    let saved = serde_json::to_value(review(&path).unwrap().unwrap()).unwrap();
    assert_eq!(saved["blocks"][1]["shape"], "code");
    assert_eq!(saved["blocks"][0]["text"][1]["text"][1]["code"], true);
}

#[test]
fn a_book_set_in_typewriter_letters_is_no_listing() {
    let made = book(vec![digital_page(
        "BT /C 8 Tf 20 280 Td 10 TL (It was late when the) Tj T* (keeper lit the lamp) Tj T* (and went to bed.) Tj ET",
    )]);
    assert_eq!(
        texts(&made),
        ["It was late when the keeper lit the lamp and went to bed."]
    );
    assert!(matches!(made.blocks[0].shape, Shape::Paragraph));
    assert_eq!(made.blocks[0].text.len(), 1);
}

#[test]
fn a_footnote_does_not_cut_a_paragraph_in_two() {
    let mut first = digital_page(
        "BT /F 10 Tf 20 280 Td 12 TL (The keeper lit the lamp and) Tj T* (went up to look at the sea) Tj ET
         BT /F 7 Tf 20 40 Td (1 Lamps were lit by hand then.) Tj ET",
    );
    first.areas[0].rect = rect(0.0, 0.0, 833.0, 900.0);
    first
        .areas
        .push(area(Kind::Note, true, rect(0.0, 1000.0, 833.0, 1120.0)));
    let second = digital_page("BT /F 10 Tf 20 280 Td (until the storm was over.) Tj ET");
    assert_eq!(
        texts(&book(vec![first, second])),
        [
            "The keeper lit the lamp and went up to look at the sea until the storm was over.",
            "1 Lamps were lit by hand then.",
        ]
    );
}

#[test]
fn a_drawing_with_turned_labels_is_not_read_as_a_table() {
    let text = digital(
        "BT /F 10 Tf 0 1 -1 0 40 100 Tm (Turned words) Tj ET BT /F 10 Tf 0 1 -1 0 80 100 Tm (Turned words) Tj ET
         BT /F 10 Tf 20 60 Td (No) Tj ET BT /F 10 Tf 20 20 Td (Words below the drawing) Tj ET",
    );
    let mut areas = [
        area(Kind::Table, true, rect(0.0, 0.0, 833.0, 1040.0)),
        area(Kind::Table, true, rect(0.0, 1100.0, 833.0, 1250.0)),
    ];
    settle(&mut areas, &text);
    assert_eq!(areas.map(|area| area.kind), [Kind::Chart, Kind::Table]);
}

#[test]
fn words_from_a_digital_pdf_stay_as_they_are() {
    let page = digital_page;
    let first = page(
        "BT /F 10 Tf 20 200 Td (The newBook of H) Tj /F 6 Tf -2 Ts (2) Tj 0 Ts /F 10 Tf (O was his,) Tj 0 -12 Td (\"it's 5 > 4\", and he read) Tj /F 6 Tf 4 Ts (7) Tj /I 10 Tf 0 Ts 0 -12 Td (Rain) Tj /F 10 Tf (.) Tj ET
         BT /F 8 Tf 95 10 Td (4) Tj ET",
    );
    let second =
        page("BT /F 10 Tf 20 200 Td (Then it was late.) Tj ET BT /F 8 Tf 95 10 Td (5) Tj ET");
    let book = book(vec![first, second]);
    let text = |text: &str| Inline::Text(text.into(), NORMAL);
    let script = |text: &str, script: Script| Inline::Text(text.into(), Style { script, ..NORMAL });
    assert_eq!(
        book.blocks[1].text,
        [
            text("The newBook of H"),
            script("2", Script::Lowered),
            text("O was his, \"it’s 5 > 4\", and he read"),
            script("7", Script::Raised),
            Inline::Text(
                " Rain".into(),
                Style {
                    italic: true,
                    ..NORMAL
                }
            ),
            text("."),
        ]
    );
    assert_eq!(texts(&book)[2..], ["[5]", "Then it was late."]);
}

#[test]
fn text_that_a_page_does_not_show_is_left_out() {
    let text = digital(
        "BT /F 10 Tf 20 250 Td 3 Tr (Hidden words) Tj ET
         BT 0 Tr 1 g /F 10 Tf 20 220 Td (White words) Tj ET
         q 0 0 100 100 re W n BT 0 g /F 10 Tf 20 170 Td (Clipped words) Tj ET Q
         BT 0 g /F 10 Tf 20 190 Td (Painted words) Tj ET
         BT 0 g /F 10 Tf 100 150 Td (Framed words) Tj ET 0 0 300 200 re 2 2 296 196 re f*
         BT 0 g /F 10 Tf 0 1 -1 0 280 20 Tm (Turned words) Tj ET
         1 1 0 rg 10 180 100 30 re f 0 g BT /F 10 Tf 22 191 Td (Later words) Tj ET
         BT 0 g /F 10 Tf 20 100 Td (Covered words) Tj ET
         q 200 0 0 60 0 80 cm /Im Do Q
         BT /F 10 Tf 20 20 Td (Shown words) Tj ET",
    );
    assert_eq!(rows(&text), ["Shown words", "Later words", "Framed words"]);
    assert_eq!(text.turned.len(), 11);
    assert!(!text.missing);
}

#[test]
fn a_line_with_letters_that_have_no_meaning_is_left_to_the_text_recognition() {
    let text = digital(
        "BT /F 10 Tf 20 250 Td (Known words) Tj ET BT /U 10 Tf 20 220 Td (Other words) Tj ET",
    );
    assert_eq!(rows(&text), ["Known words"]);
    assert!(text.missing);
}

#[test]
fn the_plain_text_of_a_page_is_read_as_it_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.pdf");
    let picture = image::RgbImage::from_pixel(8, 8, image::Rgb([90, 120, 150]));
    let draw = "BT /F 10 Tf 20 280 Td 12 TL (The keeper lit the old lan-) Tj T* (tern and [went]) Tj 60 0 Td (up.) Tj ET
         BT /F 10 Tf 20 240 Td (Twice) Tj ET BT /F 10 Tf 20.3 240 Td (Twice) Tj ET
         BT 3 Tr /F 10 Tf 110 280 Td (Hidden) Tj 0 Tr ET
         q 200 0 0 60 0 180 cm /Im Do Q
         BT /F 10 Tf 0 1 -1 0 180 20 Tm (Turned words) Tj ET
         BT /F 10 Tf 20 220 Td [(No)-300(space)-300(sign)] TJ ET";
    fs::write(&path, file(draw, &pdf::cover(&picture).unwrap(), 8, 8)).unwrap();
    let text = crate::pdf_text(&path).unwrap();
    assert_eq!(
        text.pages,
        ["The keeper lit the old lantern and [went] up.\nTwice\nHidden\nNo space sign"]
    );
    assert!(text.chapters.is_empty());
}

#[test]
fn a_scanned_page_renders_its_picture() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.pdf");
    let picture = image::RgbImage::from_fn(40, 60, |_, y| match y < 30 {
        true => image::Rgb([220, 20, 20]),
        false => image::Rgb([250, 250, 250]),
    });
    fs::write(&path, scanned(&pdf::cover(&picture).unwrap(), 40, 60)).unwrap();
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
fn bookmarks_are_read_from_the_pdf() {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R/Outlines 5 0 R/Names<</Dests 10 0 R>>>>",
        "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 200 400]>>",
        "<</Type/Page/Parent 2 0 R>>",
        "<</Type/Page/Parent 2 0 R>>",
        "<</First 6 0 R/Last 6 0 R>>",
        "<</Title(The Book)/First 7 0 R/Dest[3 0 R/Fit]>>",
        "<</Title(One \\204 \\215two\\216)/Next 8 0 R/A<</S/GoTo/D[4 0 R/XYZ 0 300 0]>>>>",
        "<</Title<FEFF004200FC00630068000D>/Next 9 0 R/Dest(second)/First 11 0 R>>",
        "<</Title(Web)/A<</S/URI/URI(https://example.org)>>/Next 7 0 R>>",
        "<</Kids[<</Names[(first)[3 0 R/Fit](second)<</D[3 0 R/FitH 400]>>]>>]>>",
        "<</Title(Inner)/Dest[1/Fit]>>",
    ];
    let mut file = "%PDF-1.4\n".to_string();
    for (index, object) in objects.iter().enumerate() {
        file += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
    }
    file += "trailer\n<</Size 12/Root 1 0 R>>\n%%EOF\n";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("marks.pdf");
    fs::write(&path, file).unwrap();
    let marks = pdf::Pdf::open(&path).unwrap().outline();
    let at = |height: f32, mark: Mark| Mark {
        height: Some(height),
        ..mark
    };
    assert_eq!(marks[0], at(0.0, mark("Büch", 1, 0)));
    assert!(marks.contains(&at(0.25, mark("One — “two”", 1, 1))));
    assert!(marks.contains(&mark("Inner", 2, 1)));
    assert!(
        !marks
            .iter()
            .any(|mark| mark.title == "Web" || mark.title == "The Book")
    );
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
