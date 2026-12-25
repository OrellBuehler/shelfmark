use shelfmark_reader::Link;

use crate::Case;
use crate::view::*;

fn book(nav: &str) -> std::sync::Arc<shelfmark_reader::Book> {
    Epub::single(r#"<p>one</p><p id="x">part</p>"#)
        .chapter("b", &html("<p>two</p>"))
        .nav(nav)
        .book()
}

fn links(links: &[Link]) -> Vec<(&str, Option<usize>)> {
    links.iter().map(|link| (link.title.as_str(), link.section)).collect()
}

pub const CASES: &[Case] = &[
    ("nav/headings-without-link", |_| {
        let book = book(
            r#"<nav epub:type="toc"><h1>Contents</h1><ol><li><span>Part <i>one</i></span><ol><li><a href="a.xhtml#x">Chapter</a></li></ol></li><li><a href="b.xhtml">End</a></li></ol></nav>"#,
        );
        let found: Vec<_> = book
            .contents()
            .iter()
            .map(|(depth, link)| (*depth, link.title.clone(), link.href.clone()))
            .collect();
        let expected = [
            (0, "Part one".into(), None),
            (1, "Chapter".into(), Some("OPS/a.xhtml#x".into())),
            (0, "End".into(), Some("OPS/b.xhtml".into())),
        ];
        assert_eq!(found, expected);
    }),
    ("nav/many-levels", |_| {
        let mut list = String::new();
        for depth in (0..12).rev() {
            list = format!(r#"<ol><li><a href="a.xhtml">Level {depth}</a>{list}</li></ol>"#);
        }
        let book = book(&format!(r#"<nav epub:type="toc">{list}</nav>"#));
        let depths: Vec<usize> = book.contents().iter().map(|(depth, _)| *depth).collect();
        assert_eq!(depths, (0..12).collect::<Vec<_>>());
    }),
    ("nav/page-list", |_| {
        let book = book(
            r#"<nav epub:type="toc"><ol><li><a href="a.xhtml">One</a></li></ol></nav><nav epub:type="page-list" hidden="hidden"><ol><li><a href="a.xhtml">i</a></li><li><a href="b.xhtml">2</a></li></ol></nav>"#,
        );
        assert_eq!(links(&book.package.pages), [("i", Some(0)), ("2", Some(1))]);
    }),
    ("nav/landmarks", |_| {
        let book = book(
            r#"<nav epub:type="toc"><ol><li><a href="a.xhtml">One</a></li></ol></nav><nav epub:type="landmarks"><ol><li><a epub:type="toc" href="nav.xhtml">Contents</a></li><li><a epub:type="bodymatter" href="b.xhtml">Start</a></li></ol></nav>"#,
        );
        let roles: Vec<_> = book.package.landmarks.iter().map(|link| link.role.as_deref()).collect();
        assert_eq!(roles, [Some("toc"), Some("bodymatter")]);
        assert_eq!(book.package.landmarks[1].section, Some(1));
    }),
    ("nav/other-lists", |_| {
        let book = book(
            r#"<nav epub:type="toc"><ol><li><a href="a.xhtml">One</a></li></ol></nav><nav epub:type="loi"><h2>Pictures</h2><ol><li><a href="a.xhtml#x">A map</a></li><li><a href="b.xhtml">A tree</a></li></ol></nav><nav epub:type="lot"><ol><li><a href="b.xhtml">A table</a></li></ol></nav>"#,
        );
        let [pictures, tables] = &book.package.lists[..] else {
            panic!("two lists expected");
        };
        assert_eq!((pictures.kind.as_str(), pictures.title.as_str()), ("loi", "Pictures"));
        assert_eq!(links(&pictures.links), [("A map", Some(0)), ("A tree", Some(1))]);
        assert_eq!((tables.kind.as_str(), tables.title.as_str()), ("lot", ""));
        assert_eq!(links(&tables.links), [("A table", Some(1))]);
    }),
    ("nav/hidden-attribute", |_| {
        let book = book(
            r#"<nav epub:type="toc" hidden="" style="display:none"><ol><li hidden="hidden"><a href="a.xhtml">Hidden</a></li></ol></nav>"#,
        );
        assert_eq!(links(&book.package.contents), [("Hidden", Some(0))]);
    }),
    ("nav/in-other-folder", |_| {
        let nav = r#"<nav epub:type="toc"><ol><li><a href="../a.xhtml#x">One</a></li></ol></nav>"#;
        let book = Epub::single(r#"<p id="x">one</p>"#)
            .item(
                "nav",
                &format!(r#"href="nav/toc.xhtml" properties="nav" media-type="{XHTML}""#),
            )
            .file("OPS/nav/toc.xhtml", html(nav))
            .book();
        assert_eq!(book.package.contents[0].href.as_deref(), Some("OPS/a.xhtml#x"));
    }),
    ("nav/shown-in-the-spine", |_| {
        let nav = r#"<nav epub:type="toc"><h1>Contents</h1><ol><li><a href="a.xhtml">One</a><ol><li><a href="a.xhtml#x">Part</a></li></ol></li></ol></nav>"#;
        let view = View::new(Epub::single(r#"<p id="x">text</p>"#).nav(nav).itemref("nav", "").book());
        assert!(view.area("Part").x > view.area("One").x + 10.0);
        assert!(view.area("Part").y > view.area("One").y);
    }),
];
