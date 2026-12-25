use shelfmark_reader::{Place, Scrolling, Settings, Turn};

use crate::Case;
use crate::view::*;

const FIXED: &str = r#"<meta property="rendition:layout">pre-paginated</meta>"#;
const ROLL: &str = r#"<meta property="rendition:layout">roll</meta>"#;

fn sized(viewport: &str, css: &str, body: &str) -> String {
    page(
        &format!(r#"<meta name="viewport" content="{viewport}"/><style>html,body{{margin:0}}{css}</style>"#),
        body,
    )
}

fn colors(width: u32, height: u32) -> Epub {
    let mut book = Epub::new();
    for (id, color) in [("a", "#f00"), ("b", "#080"), ("c", "#00f")] {
        let css = format!("body{{width:{width}px;height:{height}px;background:{color}}}p{{margin:0}}");
        book = book.chapter(
            id,
            &sized(&format!("width={width}, height={height}"), &css, "<p>text</p>"),
        );
    }
    book
}

fn long() -> String {
    (0..80)
        .map(|n| format!("<p>Paragraph {n} says that the quick brown fox jumps over the lazy dog.</p>"))
        .collect()
}

pub const CASES: &[Case] = &[
    ("layout/fills-the-screen", |_| {
        let shot = colors(200, 350).metadata(FIXED).view().first();
        assert!(shot.share(shot.whole(), red) > 0.98);
    }),
    ("layout/background-fills-the-page", |_| {
        let css = "body{background:#f00}p{margin:50px}";
        let chapter = sized("width=200, height=350", css, "<p>text</p>");
        let shot = Epub::new().metadata(FIXED).chapter("a", &chapter).view().first();
        assert!(shot.share(shot.whole(), red) > 0.98);
    }),
    ("layout/keeps-the-ratio", |_| {
        for (width, height, expected) in [(300, 300, (400.0, 400.0)), (100, 700, (100.0, 700.0))] {
            let shot = colors(width, height).metadata(FIXED).view().first();
            let area = shot.seen(red);
            assert!(close(area.width, expected.0, 2.0) && close(area.height, expected.1, 2.0));
            assert!(close(area.middle().0, 200.0, 2.0) && close(area.middle().1, 350.0, 2.0));
        }
    }),
    ("layout/without-dimensions", |_| {
        for viewport in ["", "width=abc, height=", "width=0, height=0", "user-scalable=no"] {
            let markup = sized(viewport, "p{color:#f00;font-size:40px}", "<p>Shown</p>");
            let view = Epub::new().metadata(FIXED).chapter("a", &markup).view();
            assert_eq!(view.pages().len(), 1);
            view.shows("Shown");
            let shot = view.first();
            assert!(shot.count(shot.whole(), red) > 50, "nothing is drawn with “{viewport}”");
        }
    }),
    ("layout/first-page-alone", |_| {
        let view = View::on(colors(400, 600).metadata(FIXED).book(), 800, 600);
        let (one, two) = (view.shot(view.page(0)), view.shot(view.page(1)));
        assert_eq!(one.count(one.whole(), green), 0);
        assert!(green(two.at(200.0, 500.0)) && blue(two.at(600.0, 500.0)));
    }),
    ("layout/spread-portrait", |_| {
        let spread = r#"<meta property="rendition:spread">portrait</meta>"#;
        let view = View::on(colors(400, 600).metadata(FIXED).metadata(spread).book(), 400, 700);
        let shot = view.shot(view.page(1));
        let colors = [red as fn(Color) -> bool, green, blue].map(|c| (shot.count(shot.whole(), c) > 10_000) as u8);
        assert_eq!(colors.iter().sum::<u8>(), 2);
    }),
    ("layout/spread-right-to-left", |_| {
        let mut book = colors(400, 600).metadata(FIXED);
        book.spine = book
            .spine
            .replace("<spine>", r#"<spine page-progression-direction="rtl">"#);
        let view = View::on(book.book(), 800, 600);
        let shot = view.shot(view.page(1));
        assert!(blue(shot.at(200.0, 500.0)) && green(shot.at(600.0, 500.0)));
        assert_eq!(view.reader.next(view.page(0)).unwrap(), Some(view.page(1)));
        assert_eq!(view.reader.next(view.page(1)).unwrap(), None);
    }),
    ("layout/spread-overrides", |_| {
        let never = r#"<itemref idref="b" properties="rendition:spread-none""#;
        let mut book = colors(400, 600).metadata(FIXED);
        book.spine = book.spine.replace(r#"<itemref idref="b" "#, never);
        let view = View::on(book.book(), 800, 600);
        assert_eq!(view.pages().len(), 3);
        let always = r#"<itemref idref="$1" properties="rendition:spread-both""#;
        let mut book = colors(400, 600).metadata(FIXED);
        for id in ["b", "c"] {
            let from = format!(r#"<itemref idref="{id}" "#);
            book.spine = book.spine.replace(&from, &always.replace("$1", id));
        }
        assert_eq!(View::on(book.book(), 400, 700).pages().len(), 2);
    }),
    ("layout/roll-joins-pages", |_| {
        let view = colors(200, 100).metadata(ROLL).view();
        assert_eq!(view.reader.scrolling(), Scrolling::Book);
        let shot = view.strip();
        assert_eq!(shot.height, 600);
        assert!(red(shot.at(200.0, 199.0)) && green(shot.at(200.0, 200.0)));
        assert!(green(shot.at(200.0, 399.0)) && blue(shot.at(200.0, 400.0)));
        let long = colors(200, 1000).metadata(ROLL).view();
        assert_eq!(long.page(0).count, 3);
        let shot = long.strip();
        assert_eq!(shot.height, 6000);
        assert!(shot.share(area(0.0, 0.0, 400.0, 2000.0), red) > 0.99);
        assert!(shot.share(area(0.0, 2000.0, 400.0, 2000.0), green) > 0.99);
        assert!(shot.share(area(0.0, 690.0, 400.0, 20.0), red) == 1.0);
        let wide = View::on(colors(200, 100).metadata(ROLL).book(), 900, 300);
        let shot = wide.strip();
        assert!(shot.height == 1350 && red(shot.at(890.0, 440.0)));
    }),
    ("layout/roll-without-dimensions", |_| {
        let chapter = html("<div style=\"height:900px;background:#f00\"></div>");
        let view = Epub::new().metadata(ROLL).chapter("a", &chapter).view();
        assert!(view.strip().seen(red).height == 900.0);
    }),
    ("layout/scroll-setting", |_| {
        let show = |scroll: Option<bool>, flow: &str, height: u32| {
            let body = long() + r#"<div style="height:1500px;background:linear-gradient(#f00,#00f)"></div><p>End</p>"#;
            let flow = format!(r#"<meta property="rendition:flow">{flow}</meta>"#);
            let view = View::on(Epub::single(&body).metadata(&flow).book(), 400, height);
            view.reader.set_settings(Settings { scroll, ..settings() });
            view
        };
        for (scroll, flow, expected) in [
            (None, "auto", Scrolling::No),
            (None, "scrolled-doc", Scrolling::Chapter),
            (None, "scrolled-continuous", Scrolling::Book),
            (Some(true), "paginated", Scrolling::Book),
            (Some(true), "scrolled-doc", Scrolling::Chapter),
            (Some(false), "scrolled-continuous", Scrolling::No),
        ] {
            assert_eq!(
                show(scroll, flow, 700).reader.scrolling(),
                expected,
                "{scroll:?} {flow}"
            );
        }
        let view = show(Some(true), "auto", 700);
        let pages = view.pages();
        assert!(pages.len() > 5 && pages.iter().all(|page| page.height > 300 && page.height <= 720));
        assert!(pages.windows(2).all(|pair| pair[0].end == pair[1].start));
        let (strip, whole) = (view.strip(), show(Some(true), "auto", 8000).strip());
        assert_eq!(strip.height, whole.height);
        assert!(strip.is_like(&whole));
    }),
    ("layout/scroll-places", |_| {
        let view = View::on(Epub::single(&long()).book(), 1200, 700);
        view.reader.set_settings(Settings {
            scroll: Some(true),
            ..settings()
        });
        for n in [0, 7, 30, 79] {
            let hit = view.reader.search(0, &format!("Paragraph {n} ")).unwrap().remove(0);
            let place = Place {
                section: 0,
                offset: hit.range.start,
            };
            let page = view.reader.page_of(place).unwrap();
            let area = view.reader.areas(page, hit.range.clone()).unwrap()[0];
            assert!(n == 0 || close(area.y, page.at as f32, 1.0), "{area:?} {page:?}");
            assert!(area.bottom() <= page.height as f32 && area.x > 200.0);
            let (x, y) = area.middle();
            let near = view.reader.offset_near(page, x, y).unwrap().unwrap();
            assert!(hit.range.contains(&near));
        }
    }),
    ("layout/scroll-direction", |_| {
        let chapter = |css: &str, count: usize| {
            let text: String = (0..count).map(|n| format!("<p>Row {n} of the text</p>")).collect();
            page(&format!("<style>{css}</style>"), &text)
        };
        let flow = r#"<meta property="rendition:flow">scrolled-continuous</meta>"#;
        for (mode, turn) in [("vertical-rl", Turn::RightToLeft), ("vertical-lr", Turn::LeftToRight)] {
            let css = format!("html{{writing-mode:{mode}}}");
            let book = Epub::new().metadata(flow);
            let book = book.chapter("a", &chapter(&css, 60)).chapter("b", &chapter("", 30));
            let view = book.view();
            assert_eq!(
                (view.reader.scrolling(), view.reader.axis()),
                (Scrolling::Book, Some(turn))
            );
            let pages = view.pages();
            assert!(
                pages
                    .iter()
                    .all(|page| page.height == 700 && page.width > 0 && page.width <= 420)
            );
            let long: u32 = pages
                .iter()
                .filter(|page| page.section == 0)
                .map(|page| page.width)
                .sum();
            assert!(long > 2000, "{long}");
            assert!(
                pages
                    .iter()
                    .filter(|page| page.section == 1)
                    .all(|page| page.width == 400)
            );
            for n in [0, 7, 30, 59] {
                let (page, area) = view.place(&format!("Row {n} "));
                let start = match turn {
                    Turn::RightToLeft => page.width as f32 - area.right(),
                    Turn::LeftToRight => area.x,
                };
                assert!(n == 0 || close(start, page.at as f32, 1.0), "{area:?} {page:?}");
                assert!(area.height > area.width && area.x >= 0.0 && area.right() <= page.width as f32);
                assert!(view.shot(page).count(area, dark) > 20);
            }
        }
        let mixed = Epub::new().metadata(flow);
        let mixed = mixed.chapter("a", &chapter("html{writing-mode:vertical-rl}", 3));
        let view = mixed.chapter("b", &chapter("", 60)).view();
        assert_eq!(view.reader.axis(), None);
        let pages = view.pages();
        assert!(pages.iter().all(|page| page.width == 400));
        assert!(pages[0].height == 700 && view.area("Row 0").height > 40.0);
    }),
    ("layout/roll-ignores-overrides", |_| {
        let mut book = colors(200, 100).metadata(ROLL);
        book.spine =
            r#"<spine><itemref idref="a"/><itemref idref="b" properties="rendition:layout-reflowable"/>"#.into();
        assert!(book.book().package.sections.iter().all(|section| section.fixed));
    }),
    ("layout/reflowable-by-default", |_| {
        let view = Epub::single(&long()).view();
        assert!(view.page(0).count > 3);
    }),
    ("layout/pages-hold-everything", |_| {
        let view = Epub::single(&long()).view();
        let pages = view.pages();
        for pair in pages.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        for n in 0..80 {
            let area = view.area(&format!("Paragraph {n} "));
            assert!(area.y >= 19.0 && area.bottom() <= 681.0 && area.x >= 19.0 && area.right() <= 381.0);
        }
        for page in pages {
            let shot = view.shot(page);
            assert_eq!(shot.count(area(0.0, 0.0, 400.0, 18.0), dark), 0);
            assert_eq!(shot.count(area(0.0, 683.0, 400.0, 17.0), dark), 0);
        }
    }),
    ("layout/other-screen-sizes", |_| {
        let book = Epub::single(&long()).book();
        for (width, height) in [(200, 300), (320, 480), (700, 400), (1400, 1900)] {
            let view = View::on(book.clone(), width, height);
            for n in [0, 40, 79] {
                let area = view.area(&format!("Paragraph {n} "));
                assert!(area.right() <= width as f32 - 19.0 && area.bottom() <= height as f32 - 19.0);
            }
        }
    }),
];
