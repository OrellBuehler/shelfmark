use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use roxmltree::{Document, ParsingOptions};
use sha2::{Digest, Sha256};
use shelfmark_model::Metadata;
use zip::ZipArchive;

use crate::book::{Block, Book, Inline, Shape, book};
use crate::look::{Look, Word, look};
use crate::style::Style;
use crate::text::{Area, Kind, Line, Rect, Scan, stitched};
use crate::{Error, epub, files, pdf};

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
};
const STRONG: Style = Style {
    bold: true,
    ..NORMAL
};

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
                seams: Vec::new(),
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
        skew: 0.0,
        height: 600.0,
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
        colors: Vec::new(),
        listed: false,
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
    let cover = pdf::jpeg(&image::RgbImage::from_pixel(
        60,
        90,
        image::Rgb([200, 30, 30]),
    ))
    .unwrap();
    epub::write(&path, &metadata(), &long_book(60), Some(&cover)).unwrap();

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
    assert_eq!(files.len(), items.len() + 3);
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
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");
    epub::write(&path, &metadata(), &book, None).unwrap();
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
