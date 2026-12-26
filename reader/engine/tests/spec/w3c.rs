use std::sync::Arc;

use shelfmark_reader::{Area, Book, Direction, Hit, Orientation, Scrolling, Target};

use crate::Case;
use crate::view::*;

fn open(name: &str) -> View {
    View::new(Book::from_bytes(zip(&w3c_files(name))).expect("the book opens"))
}

fn wide(name: &str) -> View {
    View::on(
        Book::from_bytes(zip(&w3c_files(name))).expect("the book opens"),
        900,
        600,
    )
}

fn widths(name: &str) -> impl Iterator<Item = View> {
    let book = Book::from_bytes(zip(&w3c_files(name))).unwrap();
    (220..=420)
        .step_by(20)
        .map(move |width| View::on(book.clone(), width, 700))
}

fn title_goes(name: &str, direction: Direction) {
    assert_eq!(open(name).book().package.metadata.title_direction, direction);
}

fn shows(name: &str, text: &str) {
    open(name).shows(text);
}

fn opens(name: &str) {
    shows(name, "Test passes if the EPUB opens");
}

fn without(name: &str, file: &str) -> View {
    let mut files = w3c_files(name);
    let (_, bytes) = files.iter_mut().find(|(path, _)| path == file).unwrap();
    bytes.clear();
    View::new(Book::from_bytes(zip(&files)).unwrap())
}

fn font_is_used(name: &str, file: &str, text: &str) -> bool {
    let view = open(name);
    let (page, _) = view.place(text);
    view.shot(page).pixels != without(name, file).shot(page).pixels
}

fn uses_font(name: &str, file: &str, text: &str) {
    assert!(font_is_used(name, file, text), "the font of the book isn't used");
}

const LANDSCAPE: (u32, u32) = (1800, 600);
const PORTRAIT: (u32, u32) = (900, 1200);
const HEART: Color = [255, 0, 0, 255];

fn heart(shot: &Shot, color: Color) {
    let area = shot.seen(|c| c == color);
    assert!(area.width > 100.0 && close(area.width / area.height, 46296.0 / 40689.0, 0.15));
    let share = shot.share(area, |c| c == color);
    assert!(share > 0.25 && share < 0.5, "not the heart: {share}");
}

fn stars(shot: &Shot) {
    let pale = |[r, g, b, _]: Color| close(r as f32, 128.0, 12.0) && g > 180 && close(b as f32, 128.0, 12.0);
    let area = shot.seen(pale);
    assert!(area.width > 200.0 && close(area.width / area.height, 46296.0 / 40689.0, 0.15));
    let (stars, solid) = (shot.share(area, pale), shot.share(area, dark));
    assert!(stars > 0.08 && solid < 0.02, "no pattern: {stars} stars, {solid} solid");
}

fn photo(name: &str) {
    let files = w3c_files("pub-cmt-png");
    let (_, png) = files.iter().find(|(path, _)| path.ends_with(".png")).unwrap();
    let expected = image::load_from_memory(png).unwrap().thumbnail_exact(12, 8).to_rgb8();
    let view = open(name);
    let shot = view.first();
    let bottom = view.area("Test passes").bottom();
    let area = shot.seen(|c| !white(c) && c[0].abs_diff(c[2]) > 4);
    assert!(
        area.width > 300.0 && area.bottom() > bottom + 150.0,
        "no picture: {area:?}"
    );
    let area = crate::view::area(20.0, area.bottom() - 240.0, 360.0, 240.0);
    let mut pixels = image::RgbImage::new(360, 240);
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        let [r, g, b, _] = shot.at(area.x + x as f32, area.y + y as f32);
        *pixel = image::Rgb([r, g, b]);
    }
    let seen = image::imageops::thumbnail(&pixels, 12, 8);
    let difference: u32 = expected
        .iter()
        .zip(seen.iter())
        .map(|(a, b)| a.abs_diff(*b) as u32)
        .sum();
    let average = difference / (12 * 8 * 3);
    assert!(average < 12, "the picture looks different by {average}");
}

fn monastery(name: &str) {
    let view = open(name);
    let shot = view.first();
    let area = shot.seen(|[r, g, b, _]| b > r.saturating_add(30) || g > r.saturating_add(30));
    assert!(
        area.width > 150.0 && area.height > 80.0,
        "the photo isn't shown: {area:?}"
    );
}

fn page_colors(name: &str) {
    let view = wide(name);
    assert_eq!(view.pages().len(), 4);
    for (index, page) in view.pages().into_iter().enumerate() {
        assert_eq!((page.section, page.count), (index, 1));
        let color = match index % 2 {
            0 => [152, 251, 152, 255],
            _ => [255, 182, 193, 255],
        };
        let shot = view.shot(page);
        assert_eq!(shot.at(890.0, 590.0), color);
        assert_eq!(shot.at(2.0, 590.0), color);
    }
}

fn grid(shot: &Shot, right: f32, bottom: f32) {
    assert_eq!(shot.at(right - 25.0, bottom - 25.0), [255; 4]);
    assert!(dark(shot.at(right - 25.0, bottom - 50.0)));
    assert!(dark(shot.at(right - 50.0, bottom - 25.0)));
}

fn only_grid(name: &str, sections: usize) {
    let view = wide(name);
    for section in 0..sections {
        let shot = view.shot(view.page(section));
        grid(&shot, 900.0, 600.0);
        assert_eq!(shot.count(shot.whole(), red), 0);
    }
}

fn same_pages(name: &str, height: f32) {
    let view = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), 1000, 600);
    let (one, two) = (view.shot(view.page(0)), view.shot(view.page(1)));
    grid(&one, 500.0, height);
    assert!(red(one.at(900.0, 100.0)));
    assert!(one.pixels == two.pixels, "the pages look different");
}

fn band(name: &str) {
    let view = wide(name);
    let one = view.shot(view.page(0));
    grid(&one, 900.0, 600.0);
    assert_eq!(one.count(one.whole(), red), 0);
    let two = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), 1400, 600);
    let shot = two.shot(two.page(1));
    assert!(red(shot.at(950.0, 100.0)) && red(shot.at(950.0, 590.0)));
    assert_eq!(shot.at(1050.0, 100.0), [255; 4]);
}

fn svg_band(name: &str) {
    let view = wide(name);
    let shot = view.shot(view.page(1));
    assert!(shot.share(shot.whole(), red) > 0.999);
    let view = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), 1200, 600);
    let shot = view.shot(view.page(2));
    assert!(red(shot.at(890.0, 300.0)));
    let stars = shot.share(area(902.0, 0.0, 95.0, 600.0), |c| !white(c) && !red(c));
    assert!(stars > 0.2 && stars < 0.8, "no stars on the right: {stars}");
    assert_eq!(shot.share(area(1005.0, 0.0, 95.0, 600.0), white), 1.0);
}

fn single_pages(name: &str) -> Arc<Book> {
    let mut files = w3c_files(name);
    let (_, opf) = files.iter_mut().find(|(path, _)| path.ends_with(".opf")).unwrap();
    let text = String::from_utf8(opf.clone()).unwrap();
    let single = r#"<meta property="rendition:spread">none</meta>"#;
    let (start, end) = text.split_once("</metadata>").unwrap();
    let start: Vec<&str> = start
        .lines()
        .filter(|line| !line.contains("rendition:spread"))
        .collect();
    *opf = format!("{}{single}</metadata>{end}", start.join("\n")).into_bytes();
    Book::from_bytes(zip(&files)).unwrap()
}

fn spread_error(name: &str, (width, height): (u32, u32), left: Option<usize>, right: Option<usize>) -> Option<String> {
    let book = Book::from_bytes(zip(&w3c_files(name))).unwrap();
    let single = View::on(single_pages(name), width / 2, height);
    let double = View::on(book, width, height);
    let shot = double.shot(double.page(left.or(right).unwrap()));
    let half = width as usize / 2;
    let sides = [("left", 0, left), ("right", half, right)];
    sides.into_iter().find_map(|(side, x, section)| {
        let page = single.shot(single.page(section?));
        let error = format!("page {} isn't on the {side} side", section? + 1);
        (!shot.part(x, half).is_like(&page)).then_some(error)
    })
}

fn spread(name: &str, size: (u32, u32), left: Option<usize>, right: Option<usize>) {
    if let Some(error) = spread_error(name, size, left, right) {
        panic!("{error}");
    }
}

fn spreads(name: &str, size: (u32, u32)) {
    if spread_error(name, size, Some(1), Some(2)).is_some() {
        spread(name, size, Some(0), Some(1));
        spread(name, size, Some(2), Some(3));
    }
}

fn green_on_red(view: &View, section: usize) {
    let page = view.page(section);
    assert_eq!(page.count, 1);
    let shot = view.shot(page);
    let (red, green) = (shot.seen(red), shot.seen(green));
    assert!(close(red.width / red.height, 1000.0 / 600.0, 0.02), "{red:?}");
    assert!(close(green.width / red.width, 0.6, 0.02) && close(green.height / red.height, 0.5, 0.02));
    assert!(close(green.x, red.x, 1.0) && close(green.y, red.y, 1.0));
}

fn flows(view: &View, section: usize) {
    assert!(!view.book().package.sections[section].fixed);
    assert!(view.page(section).count > 2, "the long text should need several pages");
}

fn stays_fixed(view: &View, section: usize) {
    assert!(view.book().package.sections[section].fixed);
    assert_eq!(view.page(section).count, 1);
}

fn mixed_layouts(name: &str, fixed: &[bool]) -> View {
    let view = open(name);
    assert_eq!(view.book().package.sections.len(), fixed.len());
    for (section, fixed) in fixed.iter().enumerate() {
        match fixed {
            true => stays_fixed(&view, section),
            false => flows(&view, section),
        }
    }
    view
}

fn picture_pages(name: &str, count: usize) {
    let view = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), 837, 689);
    let pages = view.pages();
    assert_eq!(pages.len(), count);
    for page in [pages[0], pages[3], pages[count - 1]] {
        let shot = view.shot(page);
        let filled = shot.share(shot.whole(), |c| !white(c));
        assert!(filled > 0.5, "page {} shows only {filled} of its picture", page.section);
    }
}

fn scrolls(name: &str, scrolling: Scrolling) {
    let view = open(name);
    assert_eq!(view.reader.scrolling(), scrolling);
    let pages = view.pages();
    for pair in pages.windows(2) {
        assert!(pair[1].section != pair[0].section || pair[1].start == pair[0].end);
    }
    let heights = |section: usize| {
        pages
            .iter()
            .filter(move |page| page.section == section)
            .map(|page| page.height)
    };
    assert!(heights(1).count() > 5 && pages.iter().all(|page| page.height <= 720));
    let ends = match scrolling {
        Scrolling::Chapter => 700,
        _ => 400,
    };
    assert!(heights(0).sum::<u32>() >= ends);
    for (section, last) in [(0, "to the specified flow"), (1, "a snow hill in the air")] {
        let (page, area) = view.place(last);
        assert!(page.section == section && page.index + 1 == page.count);
        let below = page.height as f32 - area.bottom();
        assert!(
            (20.0..80.0).contains(&below) || scrolling == Scrolling::Chapter,
            "{below}"
        );
    }
}

fn roll(name: &str) {
    let view = open(name);
    assert_eq!(view.reader.scrolling(), Scrolling::Book);
    let pages = view.pages();
    assert_eq!(pages.len(), 9);
    let strip = view.strip();
    assert_eq!(
        strip.height,
        pages.iter().map(|page| page.height as usize).sum::<usize>()
    );
    assert!(
        pages
            .iter()
            .all(|page| close(page.height as f32, 400.0 * 1378.0 / 1674.0, 1.0))
    );
    for row in 0..strip.height {
        let row = crate::view::area(0.0, row as f32, 400.0, 1.0);
        assert!(strip.share(row, white) < 0.3, "a gap at {}", row.y);
    }
}

fn toc(name: &str, titles: &[&str]) {
    let view = open(name);
    let contents = view.book().contents();
    let found: Vec<_> = contents.iter().map(|(_, link)| link.title.as_str()).collect();
    assert_eq!(found, titles);
    for (_, link) in contents {
        assert!(view.reader.open(link.href.as_deref().unwrap()).is_some());
    }
}

fn same_id(name: &str) {
    let other = match name {
        "pkg-unique-id" => "pkg-unique-id_duplicate",
        _ => "pkg-unique-id",
    };
    let (one, two) = (open(name), open(other));
    assert_eq!(
        one.book().package.metadata.identifier,
        two.book().package.metadata.identifier
    );
    assert!(one.first().pixels != two.first().pixels);
}

fn progression(name: &str, direction: Direction) {
    let view = open(name);
    assert_eq!(view.book().package.direction, direction);
    for (page, word) in view.pages().into_iter().zip(["first", "second", "third", "last"]) {
        assert_eq!(view.place(&format!("This page must appear {word}")).0, page);
    }
}

fn runs_down(view: &View, text: &str) -> bool {
    let (_, areas) = view.found(text).into_iter().next().expect("the text is shown");
    let left = areas.iter().map(|a| a.x).fold(f32::MAX, f32::min);
    let top = areas.iter().map(|a| a.y).fold(f32::MAX, f32::min);
    let right = areas.iter().map(|a| a.right()).fold(0.0, f32::max);
    let bottom = areas.iter().map(|a| a.bottom()).fold(0.0, f32::max);
    bottom - top > right - left
}

fn vertical(view: &View, text: &str) {
    assert!(runs_down(view, text), "“{text}” runs horizontally");
}

fn note(view: &View, section: usize) -> Option<String> {
    let page = view.page(section);
    let link = view
        .found("this link")
        .into_iter()
        .find(|(p, _)| p.section == section)?
        .1[0];
    let (x, y) = link.middle();
    match view.reader.hit(page, x, y).unwrap() {
        Some(Hit::Link {
            href,
            note: true,
            offset,
        }) => view.reader.note(section, &href, offset).map(|note| note.text),
        _ => None,
    }
}

fn click(view: &View, text: &str) -> Option<Target> {
    let (page, area) = view.place(text);
    let (x, y) = area.middle();
    match view.reader.hit(page, x, y).unwrap() {
        Some(Hit::Link { href, .. }) => view.reader.follow(page.section, &href),
        hit => panic!("“{text}” isn't a link but {hit:?}"),
    }
}

fn went_to(target: Option<Target>, section: usize) {
    match target {
        Some(Target::Place(place)) => assert_eq!(place.section, section),
        target => panic!("the link leads to {target:?}"),
    }
}

fn framed(name: &str, after: &str) -> Area {
    let view = open(name);
    let shot = view.first();
    let before = view.paragraph("and the test fails.", "and the test fails.");
    let (top, bottom) = (before.last().unwrap().1.bottom(), view.area(after).y);
    let frame = shot
        .bounds_in(area(0.0, top + 2.0, 400.0, bottom - top - 4.0), dark)
        .expect("a frame");
    let inside = area(frame.x + 5.0, frame.y + 5.0, frame.width - 10.0, frame.height - 10.0);
    assert!(shot.count(inside, dark) > 200, "the iframe is empty");
    frame
}

fn underline(view: &View, text: &str) -> (f32, f32) {
    let (page, line) = view.place(text);
    let shot = view.shot(page);
    let row = |y: f32| shot.share(area(line.x, y, line.width, 1.0), dark);
    let start = line.y.floor() as usize;
    let rows: Vec<(f32, f32)> = (start..start + line.height as usize + 1)
        .map(|y| (y as f32, row(y as f32)))
        .collect();
    let stroke = rows.iter().find(|(_, ink)| *ink > 0.6).expect("an underline").0;
    let lowest = rows.iter().rfind(|(_, ink)| *ink > 0.0).unwrap().0;
    (stroke, lowest)
}

fn emphasis(view: &View, text: &str, seen: fn(Color) -> bool) -> (usize, usize) {
    let (page, line) = view.place(text);
    let shot = view.shot(page);
    let above = area(line.x, line.y - 12.0, line.width, 12.0 + line.height * 0.12);
    let below = area(line.x, line.bottom() - 1.0, line.width, 12.0);
    (shot.count(above, seen), shot.count(below, seen))
}

fn wrong_method(name: &str) -> Vec<u8> {
    let mut bytes = zip(&w3c_files(name));
    let last = bytes.windows(4).rposition(|b| b == b"PK\x03\x04").unwrap();
    bytes[last + 8] = 12;
    let last = bytes.windows(4).rposition(|b| b == b"PK\x01\x02").unwrap();
    bytes[last + 10] = 12;
    bytes
}

fn last_segment(name: &str) -> Vec<u8> {
    let mut bytes = zip(&w3c_files(name)).split_off(307_200);
    let end = bytes.windows(4).rposition(|b| b == b"PK\x05\x06").unwrap();
    bytes[end + 4] = 1;
    bytes[end + 6] = 1;
    bytes
}

fn hidden_toc(name: &str) {
    toc(name, &["The first link", "The second link"]);
    let view = open(name);
    let shown = |text: &str| view.found(text).iter().any(|(page, _)| page.section == 0);
    assert!(shown("The first link"));
    assert!(!shown("The second link"));
}

fn two_links(name: &str) {
    toc(
        name,
        &[
            "Test passes if you can see two links (first link)",
            "Test passes if you can see two links (second link)",
        ],
    );
}

pub const CASES: &[Case] = &[
    ("cnt-css-fonts_ot", |name| {
        uses_font(name, "EPUB/fonts/FrankyToys.otf", "This should be an unusual font")
    }),
    ("cnt-css-fonts_tt", |name| {
        uses_font(name, "EPUB/fonts/Lobster.ttf", "This should be an unusual font")
    }),
    ("cnt-css-fonts_woff", |name| {
        uses_font(name, "EPUB/fonts/Pacifico.woff", "This should be an unusual font")
    }),
    ("cnt-css-fonts_woff2", |name| {
        uses_font(name, "EPUB/fonts/Macondo.woff2", "This should be an unusual font")
    }),
    ("cnt-mathml-support", |name| {
        let view = open(name);
        let (equals, power, a, b) = (view.glyphs("="), view.glyphs("2"), view.glyphs("a"), view.glyphs("b"));
        assert!(equals.x < a.x && a.x < b.x && b.x < power.x);
        assert!(
            power.bottom() < b.bottom() - 3.0 && power.height < b.height * 0.9,
            "the power isn't small and high: {power:?}, {b:?}"
        );
        assert!(close(a.bottom(), b.bottom(), 1.0));
        assert!(a.x - equals.right() > a.width * 0.5, "no parenthesis");
    }),
    ("cnt-svg-css-inclusion", |name| stars(&open(name).first())),
    ("cnt-svg-css-reference", |name| {
        heart(&open(name).first(), [0, 128, 0, 255])
    }),
    ("cnt-svg-css", |name| stars(&open(name).first())),
    ("cnt-svg-embedded", |name| heart(&open(name).first(), HEART)),
    ("cnt-svg-support", |name| heart(&open(name).first(), HEART)),
    ("cnt-xhtml-support", |name| shows(name, "Test passes if you see this.")),
    ("css-epub-hyphens", |name| {
        let (mut soft, mut automatic) = (false, false);
        for view in widths(name) {
            let none = view.broken("The nineteenth century dislike", "No artist is ever morbid.");
            assert!(none.is_empty(), "broken without permission: {none:?}");
            soft |= !view.broken("Thought and", "at once").is_empty();
            automatic |= !view.broken("Those who go", "admires it intensely").is_empty();
        }
        assert!(soft, "soft hyphens aren't used");
        assert!(automatic, "no automatic hyphens");
    }),
    ("css-epub-line-break", |name| {
        let mut early = [false; 2];
        for view in widths(name) {
            for (index, kind) in ["loose:", "strict:"].into_iter().enumerate() {
                let (_, text) = view.range(kind, "思わずつぶやいた。");
                for hit in ["々", "ぁ"]
                    .iter()
                    .flat_map(|sign| view.reader.search(0, sign).unwrap())
                {
                    if text.contains(&hit.range.start) {
                        early[index] |= close(view.at(0, hit.range).x, view.area(kind).x, 1.0);
                    }
                }
            }
            for kind in ["auto:", "loose:", "normal:", "strict:"] {
                let lines = view.paragraph(kind, "思わずつぶやいた。");
                let inside = |line: &Area| line.x > 19.0 && line.right() < view.size.0 as f32 - 19.0;
                assert!(lines.iter().all(|(_, line)| inside(line)), "{kind} leaves the page");
            }
        }
        assert!(early[0], "loose never breaks before 々 or ぁ");
        assert!(!early[1], "strict breaks before 々 or ぁ");
    }),
    ("css-epub-text-align-last", |name| {
        let ends = |from: &str, to: &str| {
            widths(name)
                .find_map(|view| {
                    let line = view.paragraph(from, to).pop().unwrap().1;
                    let (left, right) = (36.0, view.size.0 as f32 - 36.0);
                    let sides = (close(line.x, left, 1.5), close(line.right(), right, 1.5));
                    let center = close(line.middle().0, (left + right) / 2.0, 2.0);
                    (line.width < (right - left) * 0.8).then_some((sides.0, sides.1, center))
                })
                .expect("a short last line")
        };
        let (left, right, center) = ((true, false, false), (false, true, false), (false, false, true));
        assert_eq!(ends("Alice was beginning", "or conversations?”"), left, "auto");
        assert_eq!(ends("So she was considering", "ran close by her."), left, "start");
        assert_eq!(
            ends("There was nothing", "hurried on,"),
            left,
            "end in right-to-left text"
        );
        assert_eq!(ends("Alice started", "get out again."), left, "left");
        assert_eq!(ends("The rabbit-hole went", "very deep well."), right, "right");
        assert_eq!(ends("Either the well", "hung upon pegs."), center, "center");
    }),
    ("css-epub-text-combine-horizontal", |name| {
        let view = open(name);
        vertical(&view, "これはテストです");
        let pairs = view.found("10");
        assert!(close(
            pairs[1].1[0].middle().1,
            view.found("11")[1].1[0].middle().1 - 16.0,
            2.0
        ));
    }),
    ("css-epub-text-emphasis", |name| {
        let view = open(name);
        let plain = emphasis(&view, "1. This test passes", dark).0;
        for text in [
            "In the war of Troy",
            "towns, and taken",
            "Briseïs, allotted",
            "Chryses, the father",
            "Grecian camp",
        ] {
            assert!(emphasis(&view, text, dark).0 > plain + 20, "no marks above “{text}”");
        }
        assert!(emphasis(&view, "however, as he had", blue).0 > 20, "no blue marks");
        assert!(emphasis(&view, "Briseïs in revenge", dark).1 > 20, "no marks below");
        vertical(&view, "forces from the rest");
    }),
    ("css-epub-text-orientation", |name| {
        let view = open(name);
        vertical(&view, "1. これはテストです。");
        vertical(&view, "English text appears upright");
    }),
    ("css-epub-text-transform", |name| {
        let view = open(name);
        let digits = view.area("123456");
        assert!(
            digits.width.max(digits.height) > 94.0,
            "not as wide as Japanese signs: {digits:?}"
        );
        vertical(&view, "これはテストです");
    }),
    ("css-epub-text-underline-position", |name| {
        let view = open(name);
        let (line, lowest) = underline(&view, "Spear-Danes' glory");
        assert!(lowest > line, "the underline should cross the descenders");
        let (line, lowest) = underline(&view, "folk-kings' former");
        assert_eq!(lowest, line, "the underline should be below the descenders");
        for (text, at_left) in [("或日の暮方の事である。", true), ("一人の下人が", false)] {
            vertical(&view, text);
            let (page, line) = view.place(text);
            let shot = view.shot(page);
            let columns = (0..line.width as usize).map(|n| line.x + n as f32);
            let stroke = columns
                .filter(|x| shot.share(area(*x, line.y, 1.0, line.height), dark) > 0.9)
                .collect::<Vec<f32>>();
            assert!(!stroke.is_empty(), "“{text}” has no underline");
            assert!(
                stroke.iter().all(|x| (*x < line.middle().0) == at_left),
                "“{text}” has it on the wrong side"
            );
        }
    }),
    ("css-epub-word-break", |name| {
        let view = open(name);
        let kept = view.broken("The late owner", "intended to bequeath it.");
        assert!(kept.is_empty(), "broken without permission: {kept:?}");
        let broken = view.broken("In the society", "a relish to his existence.");
        assert!(broken.len() > 2, "words aren't broken anywhere: {broken:?}");
    }),
    ("css-epub-writing-mode", |name| {
        let view = open(name);
        assert!(!runs_down(&view, "1. これはテストです。"));
        let across = |section: usize, text: &str| {
            let head = view.found("-epub-writing-mode Tests");
            let head = head.iter().find(|(page, _)| page.section == section).unwrap().1[0];
            vertical(&view, text);
            (head.x, view.area(text).x)
        };
        let (head, text) = across(1, "2. これはテストです。");
        assert!(head > text && text > 200.0);
        let (head, text) = across(2, "3. これはテストです。");
        assert!(head < text && text < 200.0);
    }),
    ("fxl-page-spread-break", |name| {
        spread(name, LANDSCAPE, Some(0), Some(1));
        spread(name, LANDSCAPE, Some(2), Some(3));
    }),
    ("fxl-page-spread-center", |name| {
        let view = wide(name);
        let wide = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), 1800, 600);
        let center = wide.shot(wide.page(0)).part(450, 900);
        assert!(
            center.is_like(&view.shot(view.page(0))),
            "the first page isn't in the center"
        );
        spread(name, LANDSCAPE, Some(1), Some(2));
    }),
    ("fxl-spine-overrides_behave-as-global-bis", |name| {
        green_on_red(&mixed_layouts(name, &[false, true, false]), 1)
    }),
    ("fxl-spine-overrides_behave-as-global", |name| {
        green_on_red(&mixed_layouts(name, &[true, false]), 0)
    }),
    ("fxl-spine-overrides_duplicate", |name| {
        mixed_layouts(name, &[true, false]);
    }),
    ("lay-fxl-layout-default", |name| flows(&open(name), 0)),
    ("lay-fxl-layout-pre-paginated-spreads", |name| spreads(name, LANDSCAPE)),
    ("lay-fxl-layout-pre-paginated", page_colors),
    ("lay-fxl-orientation-default", |name| {
        page_colors(name);
        assert_eq!(open(name).book().package.sections[0].orientation, Orientation::Auto);
    }),
    ("lay-fxl-orientation-landscape", |name| {
        let view = open(name);
        let mut sections = view.book().package.sections.iter();
        assert!(sections.all(|section| section.orientation == Orientation::Landscape));
    }),
    ("lay-fxl-spread-auto", page_colors),
    ("lay-fxl-spread-default", page_colors),
    ("lay-fxl-page-spread-combined", |name| {
        spread(name, LANDSCAPE, Some(1), Some(2))
    }),
    ("lay-fxl-page-spread-left", |name| {
        spread(name, LANDSCAPE, Some(1), Some(2))
    }),
    ("lay-fxl-page-spread-right", |name| {
        spread(name, LANDSCAPE, None, Some(0))
    }),
    ("lay-fxl-spread-both", |name| {
        spreads(name, LANDSCAPE);
        spreads(name, PORTRAIT);
    }),
    ("lay-fxl-spread-landscape", |name| {
        spreads(name, LANDSCAPE);
        assert_eq!(open(name).pages().len(), 4);
    }),
    ("lay-fxl-spread-none", page_colors),
    ("lay-fxl-svg-icb_multi", svg_band),
    ("lay-fxl-xhtml-icb", |name| only_grid(name, 1)),
    ("lay-fxl-xhtml-icb_device_sizes", |name| {
        let view = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), 1200, 900);
        let shot = view.first();
        grid(&shot, 900.0, 600.0);
        assert!(red(shot.at(950.0, 300.0)) && red(shot.at(300.0, 750.0)));
    }),
    ("lay-fxl-xhtml-icb_invalid_meta", |name| only_grid(name, 2)),
    ("lay-fxl-xhtml-icb_multi", band),
    ("lay-fxl-xhtml-icb_multi_declarations", |name| same_pages(name, 500.0)),
    ("lay-fxl-xhtml-icb_repeated-in-meta", |name| only_grid(name, 2)),
    ("lay-fxl-xhtml-icb_units", |name| same_pages(name, 300.0)),
    ("lay-page-layout-both", |name| {
        let view = open(name);
        let fixed: Vec<bool> = view.book().package.sections.iter().map(|s| s.fixed).collect();
        assert_eq!(fixed, [true, false, true, true]);
        flows(&view, 1);
        assert_eq!(view.reader.next(view.page(0)).unwrap(), Some(view.page(1)));
    }),
    ("lay-page-layout-both-spread", |name| {
        spread(name, LANDSCAPE, Some(1), None);
        spread(name, LANDSCAPE, Some(4), None);
    }),
    ("lay-reflow-align-x-center", |name| {
        let middle = |shot: &Shot| shot.seen(dark).middle().0;
        for (width, height) in [(400, 700), (1000, 600)] {
            let view = View::on(Book::from_bytes(zip(&w3c_files(name))).unwrap(), width, height);
            let page = view.page(1);
            assert_eq!((view.reader.spread(page).unwrap().len(), page.count), (1, 1));
            let half = width as f32 / 2.0;
            assert!(close(middle(&view.shot(page)), half, 12.0));
        }
        let mut book = Epub::single("<p>word</p>");
        assert!(close(View::on(book.book(), 1000, 600).area("word").x, 20.0, 1.0));
        book.spine = r#"<spine><itemref idref="a" properties="rendition:align-x-center"/>"#.into();
        let view = View::on(book.book(), 1000, 600);
        assert!(close(view.area("word").x, 270.0, 1.0));
    }),
    ("lay-pkg-flow-paginated", |name| {
        let view = open(name);
        for section in 1..4 {
            flows(&view, section);
        }
    }),
    ("lay-pkg-flow-scrolled-continuous", |name| {
        scrolls(name, Scrolling::Book)
    }),
    ("lay-pkg-flow-scrolled-doc", |name| scrolls(name, Scrolling::Chapter)),
    ("lay-roll-embedded-images", roll),
    ("lay-roll-embedded-images-svg", roll),
    ("lay-roll-images-in-spine", roll),
    ("lay-roll-images-mixed", roll),
    ("lay-pp-embedded-images", |name| picture_pages(name, 9)),
    ("lay-pp-embedded-images-svg", |name| picture_pages(name, 9)),
    ("lay-pp-images-in-spine", |name| picture_pages(name, 9)),
    ("lay-pp-images-mixed", |name| picture_pages(name, 9)),
    ("lay-pp-layout-default", |name| flows(&open(name), 0)),
    ("lay-pp-layout-pre-paginated-spreads", |name| spreads(name, LANDSCAPE)),
    ("lay-pp-layout-pre-paginated", page_colors),
    ("lay-pp-page-spread-combined", |name| {
        spread(name, LANDSCAPE, Some(1), Some(2))
    }),
    ("lay-pp-page-spread-left", |name| {
        spread(name, LANDSCAPE, Some(1), Some(2))
    }),
    ("lay-pp-page-spread-right", |name| {
        spread(name, LANDSCAPE, None, Some(0))
    }),
    ("lay-pp-spine-overrides_behave-as-global-bis", |name| {
        green_on_red(&mixed_layouts(name, &[false, true, false]), 1)
    }),
    ("lay-pp-spine-overrides_behave-as-global", |name| {
        green_on_red(&mixed_layouts(name, &[true, false]), 0)
    }),
    ("lay-pp-spine-overrides_image-only-pp", |name| {
        mixed_layouts(name, &[true, false]);
    }),
    ("lay-pp-spine-overrides_image-only-reflow", |name| {
        mixed_layouts(name, &[false, true, false]);
    }),
    ("lay-pp-spine-overrides_image-spine-pp", |name| {
        mixed_layouts(name, &[true, false]);
    }),
    ("lay-pp-spine-overrides_image-spine-reflow", |name| {
        mixed_layouts(name, &[false, true, false]);
    }),
    ("lay-pp-spread-none", page_colors),
    ("lay-pp-svg-icb_multi", svg_band),
    ("lay-pp-xhtml-icb", |name| only_grid(name, 1)),
    ("lay-pp-xhtml-icb_invalid_meta", |name| only_grid(name, 2)),
    ("lay-pp-xhtml-icb_multi", band),
    ("lay-pp-xhtml-icb_multi_declarations", |name| same_pages(name, 500.0)),
    ("lay-pp-xhtml-icb_repeated-in-meta", |name| only_grid(name, 2)),
    ("lay-pp-xhtml-icb_units", |name| same_pages(name, 300.0)),
    ("lay-rendition-flow-pre-pag", |name| {
        let view = open(name);
        stays_fixed(&view, 1);
        stays_fixed(&view, 2);
        assert!(!view.book().package.sections[3].fixed);
    }),
    ("lay-viewport-meta-prop", page_colors),
    ("mol-ignore", |name| {
        let view = open(name);
        assert_eq!(view.color("Ishmael."), view.color("There now is your"));
        assert!(dark(view.color("Ishmael.")));
    }),
    ("nav-access", |name| {
        toc(name, &["Test passes if you can see this link"])
    }),
    ("nav-activation", |name| {
        let view = open(name);
        went_to(click(&view, "Click to access 2nd content document"), 2);
        let place = view
            .reader
            .open(view.book().contents()[1].1.href.as_deref().unwrap())
            .unwrap();
        assert_eq!(
            view.place("Test passes if the navigation link leads here.").0.section,
            place.section
        );
    }),
    ("nav-non-text_img", |name| {
        toc(name, &["Start page", "Description of the Abbey of Sénanque"])
    }),
    ("nav-non-text_img_title", |name| {
        toc(name, &["Start page", "Description of the Abbey of Sénanque"])
    }),
    ("nav-spine_in-spine-hidden-toc-css", hidden_toc),
    ("nav-spine_in-spine-hidden-toc-html", hidden_toc),
    ("nav-spine_in-spine-no-list-style", |name| {
        toc(
            name,
            &[
                "Test passes if you can see two links: the first link",
                "the second link",
            ],
        )
    }),
    ("nav-spine_in-spine", two_links),
    ("nav-spine_not-in-spine", two_links),
    ("ocf-font_obfuscation", |name| {
        uses_font(
            name,
            "EPUB/fonts/Lobster.ttf",
            "This should be an unusual TrueType font.",
        )
    }),
    ("ocf-font_obfuscation_bis", |name| {
        assert!(!font_is_used(
            name,
            "EPUB/fonts/Lobster.ttf",
            "This should be an unusual TrueType font."
        ));
    }),
    ("ocf-metainf-inc", |name| {
        shows(name, "Test passes if this page of the book can be accessed")
    }),
    ("ocf-metainf-manifest", |name| {
        let view = open(name);
        view.shows("Test passes if only this page of the book");
        assert_eq!(view.pages().len(), 1);
    }),
    ("ocf-package_arbitrary", |name| {
        shows(name, "Test passes if you see this.")
    }),
    ("ocf-package_multiple", |name| {
        shows(name, "Test passes if you see this.")
    }),
    ("ocf-url_link-leaking-relative", monastery),
    ("ocf-url_link-path-absolute", monastery),
    ("ocf-url_link-relative", monastery),
    ("ocf-url_manifest", |name| {
        shows(name, "Test passes if this page opens.")
    }),
    ("ocf-url_relative", |name| {
        shows(name, "Test passes if this page opens.")
    }),
    ("ocf-zip-comp", |name| {
        assert!(Book::from_bytes(zip(&w3c_files(name))).is_ok());
        assert!(Book::from_bytes(wrong_method(name)).is_err());
    }),
    ("ocf-zip-mult", |name| {
        assert!(Book::from_bytes(last_segment(name)).is_err())
    }),
    ("pkg-collections-unknown", opens),
    ("pkg-creator-order", |name| {
        let names = ["Dave Cramer", "Wendy Reid", "Dan Lazin", "Ivan Herman", "Brady Duga"];
        assert_eq!(open(name).book().package.metadata.creators, names);
    }),
    ("pkg-dir-auto_root-rtl", |name| title_goes(name, Direction::LeftToRight)),
    ("pkg-dir-auto_root-unset", |name| {
        title_goes(name, Direction::LeftToRight)
    }),
    ("pkg-dir_rtl-root-ltr", |name| title_goes(name, Direction::RightToLeft)),
    ("pkg-dir_rtl-root-unset", |name| {
        title_goes(name, Direction::RightToLeft)
    }),
    ("pkg-dir_unset-root-rtl", |name| {
        title_goes(name, Direction::RightToLeft)
    }),
    ("pkg-dir_unset-root-unset", |name| {
        title_goes(name, Direction::LeftToRight)
    }),
    ("pkg-dir_creator-rtl", |name| {
        title_goes(name, Direction::LeftToRight);
        assert_eq!(
            open(name).book().package.metadata.creator_directions,
            [Direction::RightToLeft]
        );
    }),
    ("pkg-dir_but_not_content", |name| {
        let view = open(name);
        assert!(close(view.area("Test passes").x, 20.0, 1.0));
        for entry in ["List entry no. 1", "List entry no. 3"] {
            assert!(view.area(entry).x < 100.0);
        }
    }),
    ("pkg-lang_but_not_content", |name| {
        let text = |view: &View| view.shot(view.page(0)).pixels;
        let mut files = w3c_files(name);
        let (_, package) = files.iter_mut().find(|(path, _)| path.ends_with(".opf")).unwrap();
        *package = String::from_utf8(package.clone())
            .unwrap()
            .replace("\"fr\"", "\"en\"")
            .into_bytes();
        let english = View::new(Book::from_bytes(zip(&files)).unwrap());
        assert!(text(&open(name)) == text(&english));
        let (_, chapter) = files
            .iter_mut()
            .find(|(path, _)| path.ends_with("content_001.xhtml"))
            .unwrap();
        *chapter = String::from_utf8(chapter.clone())
            .unwrap()
            .replace("<q>", "<q lang=\"fr\">")
            .into_bytes();
        let french = View::new(Book::from_bytes(zip(&files)).unwrap());
        assert!(text(&french) != text(&english), "French quotes should look different");
    }),
    ("pkg-linked-records", |name| {
        let view = open(name);
        assert_eq!(view.book().package.metadata.title, "Package metadata title!");
        assert_eq!(view.book().package.metadata.creators, ["Matthew Chan"]);
    }),
    ("pkg-manifest-unknown", opens),
    ("pkg-manifest-unlisted-resource", |name| {
        let shot = open(name).first();
        assert_eq!(shot.count(shot.whole(), red), 0, "the picture is shown");
    }),
    ("pkg-meta-unknown", opens),
    ("pkg-meta-whitespace", |name| {
        let view = open(name);
        assert_eq!(view.book().package.metadata.title, name);
        assert_eq!(view.book().package.metadata.creators, ["Dave Cramer"]);
    }),
    ("pkg-spine-duplicate-item-hyperlink", |name| {
        went_to(click(&open(name), "this link"), 1)
    }),
    ("pkg-spine-duplicate-item-rendering", |name| {
        let sections: Vec<usize> = open(name).pages().iter().map(|page| page.section).collect();
        assert_eq!(sections, [0, 1, 2, 3]);
    }),
    ("pkg-spine-duplicate-item-ui", |name| {
        let view = open(name);
        let cfis: Vec<String> = (1..4)
            .map(|section| view.reader.position(section, 5..5).unwrap().cfi)
            .collect();
        for (index, cfi) in cfis.iter().enumerate() {
            let place = view.reader.locate(&shelfmark_reader::Locator {
                cfi: Some(cfi.clone()),
                ..Default::default()
            });
            assert_eq!(place.unwrap().section, index + 1);
        }
    }),
    ("pkg-spine-nonlinear-activation", |name| {
        let view = open(name);
        assert_eq!(view.pages().len(), 1);
        went_to(click(&view, "this link"), 1);
        view.shows("Test passes if following the link opens this page.");
    }),
    ("pkg-spine-order-svg", |name| {
        let view = open(name);
        for (page, text) in view.pages().into_iter().zip(["Page 1", "Page 2", "Page 3", "Page 4"]) {
            let shot = view.shot(page);
            assert!(shot.count(shot.whole(), |c| !white(c)) > 50, "{text} is empty");
        }
        let hrefs: Vec<&str> = view.book().package.sections.iter().map(|s| s.href.as_str()).collect();
        assert_eq!(hrefs, ["EPUB/1.svg", "EPUB/2.svg", "EPUB/3.svg", "EPUB/4.svg"]);
    }),
    ("pkg-spine-order", |name| progression(name, Direction::LeftToRight)),
    ("pkg-spine-progression-default", |name| {
        progression(name, Direction::RightToLeft)
    }),
    ("pkg-spine-progression-pre-paginated", |name| {
        assert_eq!(open(name).book().package.direction, Direction::LeftToRight);
        page_colors(name);
    }),
    ("pkg-spine-progression_ltr", |name| {
        progression(name, Direction::LeftToRight)
    }),
    ("pkg-spine-progression_rtl", |name| {
        progression(name, Direction::RightToLeft)
    }),
    ("pkg-spine-unknown", opens),
    ("pkg-title-order", |name| {
        assert_eq!(open(name).book().package.metadata.title, name)
    }),
    ("pkg-unique-id", same_id),
    ("pkg-unique-id_duplicate", same_id),
    ("pkg-version-backward", opens),
    ("pss-support", |name| {
        assert_eq!(
            note(&open(name), 0).as_deref(),
            Some("This text is meant to appear as a footnote.")
        );
    }),
    ("pss-support_ignore-title", |name| {
        let view = open(name);
        assert!(note(&view, 0).is_some());
        assert_eq!(note(&view, 1), None);
    }),
    ("pub-cmt-avif", photo),
    ("pub-cmt-gif", photo),
    ("pub-cmt-jpeg", photo),
    ("pub-cmt-jxl", photo),
    ("pub-cmt-png", photo),
    ("pub-cmt-svg", |name| heart(&open(name).first(), HEART)),
    ("pub-cmt-webp", photo),
    ("pub-data-urls_browsing-context", |name| {
        let view = open(name);
        assert_eq!(view.pages().len(), 1);
        let below = view.area("The test passes if you are able").y;
        let shot = view.first();
        let picture = area(20.0, below + 60.0, 360.0, 200.0);
        assert!(shot.count(picture, |c| !white(c)) > 1000, "the picture isn't shown");
    }),
    ("pub-data-urls_top-level-content", |name| {
        let view = wide(name);
        assert_eq!(view.pages().len(), 2);
        let shot = view.first();
        let picture = area(40.0, 140.0, 200.0, 34.0);
        assert!(shot.count(picture, white) > 3000 && shot.count(picture, |c| c == [101, 45, 89, 255]) > 100);
    }),
    ("pub-file-urls", |name| {
        let view = open(name);
        view.shows("Test passes if none of the local resources are loaded");
        view.shows("MacOS");
    }),
    ("pub-foreign_bad-fallback", |name| {
        shows(name, "This part of the book can't be shown.")
    }),
    ("pub-foreign_image", |name| {
        let shot = open(name).first();
        assert!(
            shot.count(shot.whole(), |c| !white(c)) > 10_000,
            "the snowflake isn't shown"
        );
    }),
    ("pub-foreign_json-spine", |name| {
        shows(name, "Test passes if you see this text.")
    }),
    ("pub-foreign_xml-spine", |name| {
        shows(name, "Test passes if you see this text.")
    }),
    ("pub-foreign_xml-suffix-spine", |name| {
        shows(name, "Test passes if you see this text.")
    }),
    ("pub-xml-external-id", |name| {
        let view = open(name);
        view.shows("Test passes unless");
        view.hides("The test fails.");
    }),
    ("pub-xml-names", |name| {
        open(name).hides("Test passes if the reading system reports an error")
    }),
    ("pub-xml-non-validating_comment", |name| {
        assert_eq!(open(name).pages().len(), 2);
    }),
    ("pub-xml-non-validating_unclosed", |name| {
        open(name).hides("Test passes if the reading system reports an error")
    }),
    ("scr-not-support_ccscript-modify-host", |name| {
        framed(name, "The script in the iframe");
        shows(name, "If indeed this text is visible, the test passes.");
    }),
    ("scr-not-support_ccscript-modify-size", |name| {
        let frame = framed(name, "If the iframe appears");
        assert!(close(frame.width, 360.0, 1.0) && close(frame.height, 70.0, 7.0));
    }),
    ("scr-readingsystem-support", |name| shows(name, "Test passes.")),
    ("scr-readingsystem-features", |name| open(name).hides("Test fails.")),
    ("scr-storage-delete", |name| shows(name, "hence this test succeeds.")),
    ("scr-support-fallback", |name| shows(name, "Test passes.")),
    ("scr-support", |name| open(name).hides("Test fails.")),
    ("sec-untrusted-consent_network", |name| {
        let view = open(name);
        assert!(!red(view.color("Stylesheet is fetched if this text is red.")));
        view.shows("The remote script is not fetched and executed.");
    }),
    ("sec-untrusted-consent_scripting", |name| {
        shows(name, "No script has been executed.")
    }),
];
