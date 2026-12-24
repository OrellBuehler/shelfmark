use shelfmark_reader::{Orientation, PageSpread};

use crate::Case;
use crate::view::*;

const MESSAGE: &str = "This part of the book can't be shown.";
const NCX: &str = r##"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>
<navPoint id="n1" playOrder="1"><navLabel><text>Old one</text></navLabel><content src="a.xhtml"/>
<navPoint id="n2" playOrder="2"><navLabel><text>Old part</text></navLabel><content src="a.xhtml#part"/></navPoint></navPoint>
<navPoint id="n3" playOrder="3"><navLabel><text>Old two</text></navLabel><content src="b.xhtml"/></navPoint></navMap></ncx>"##;
const GUIDE: &str = r#"<guide><reference type="cover" title="Cover" href="a.xhtml"/><reference type="text" title="Start" href="b.xhtml"/></guide>"#;

fn old() -> Epub {
    let mut book = Epub::single(r#"<p>one</p><p id="part">part</p>"#)
        .chapter("b", &html("<p>two</p>"))
        .resource("toc.ncx", "application/x-dtbncx+xml", NCX)
        .resource("p.png", "image/png", picture(10, 10, [255, 0, 0]))
        .metadata(r#"<meta name="cover" content="p.png"/>"#)
        .package(r#"version="2.0""#);
    book.spine = book.spine.replace("<spine>", r#"<spine toc="toc.ncx">"#);
    book.after = GUIDE.into();
    book
}

fn titles(book: &shelfmark_reader::Book) -> Vec<(usize, String, Option<usize>)> {
    book.contents()
        .iter()
        .map(|(depth, link)| (*depth, link.title.clone(), link.section))
        .collect()
}

fn fixed(property: &str) -> bool {
    Epub::single("<p>x</p>").metadata(property).book().package.sections[0].fixed
}

pub const CASES: &[Case] = &[
    ("package/whitespace", |_| {
        assert!(fixed(
            "<meta property=\"rendition:layout\">\n\t pre-paginated \r\n</meta>"
        ));
    }),
    ("package/unknown-metadata", |_| {
        let book = Epub::single("<p>text</p>")
            .package(r#"version="3.0" prefix="foo: http://example.org/foo#""#)
            .metadata(
                r##"<meta property="foo:bar">x</meta><meta property="nothing:known">y</meta><meta property="rendition:new">z</meta>
<meta refines="#id" property="identifier-type" scheme="strange:scheme">15</meta><meta name="old"/><other xmlns="urn:x">1</other>"##,
            )
            .book();
        assert_eq!(book.package.metadata.identifier, "urn:x");
        assert!(!book.package.sections[0].fixed);
    }),
    ("package/unknown-layout", |_| {
        assert!(!fixed("<meta property=\"rendition:layout\">something-new</meta>"));
    }),
    ("package/prefix-expanded", |_| {
        let view = Epub::single("<p>x</p>")
            .package(r#"version="3.0" prefix="r: http://www.idpf.org/vocab/rendition/#""#)
            .metadata(r#"<meta property="r:layout">pre-paginated</meta>"#);
        assert!(view.book().package.sections[0].fixed);
        let book = Epub::new()
            .package(r#"version="3.0" prefix="r: http://www.idpf.org/vocab/rendition/#""#)
            .metadata(r#"<meta property="r:orientation">landscape</meta>"#)
            .chapter("a", &html("<p>a</p>"))
            .resource("b.xhtml", "application/xhtml+xml", html("<p>b</p>"))
            .itemref("b.xhtml", r#"properties="r:orientation-portrait""#)
            .book();
        let orientations: Vec<Orientation> = book.package.sections.iter().map(|s| s.orientation).collect();
        assert_eq!(orientations, [Orientation::Landscape, Orientation::Portrait]);
    }),
    ("package/legacy-toc-ignored", |_| {
        let nav = r#"<nav epub:type="toc"><ol><li><a href="b.xhtml">New</a></li></ol></nav>"#;
        let book = old().package(r#"version="3.0""#).nav(nav).book();
        assert_eq!(titles(&book), [(0, "New".into(), Some(1))]);
    }),
    ("package/legacy-ignored", |_| {
        let nav = r#"<nav epub:type="toc"><ol><li><a href="b.xhtml">New</a></li></ol></nav>"#;
        let book = old().package(r#"version="3.0""#).nav(nav).book();
        assert!(book.package.landmarks.is_empty() && book.package.cover.is_none());
    }),
    ("package/version-2", |_| {
        let book = old()
            .metadata(r#"<dc:creator opf:role="aut" xmlns:opf="http://www.idpf.org/2007/opf">Someone</dc:creator>"#)
            .book();
        let expected = [
            (0, "Old one".into(), Some(0)),
            (1, "Old part".into(), Some(0)),
            (0, "Old two".into(), Some(1)),
        ];
        assert_eq!(titles(&book), expected);
        assert_eq!(book.package.metadata.creators, ["Someone"]);
        assert_eq!(book.package.cover.as_deref(), Some("OPS/p.png"));
        let landmarks: Vec<_> = book
            .package
            .landmarks
            .iter()
            .map(|l| (l.role.as_deref(), l.section))
            .collect();
        assert_eq!(landmarks, [(Some("cover"), Some(0)), (Some("text"), Some(1))]);
    }),
    ("package/version-1", |_| {
        let markup = "<html><head><title>t</title></head><body><p>An old chapter</p></body></html>";
        Epub::new()
            .package(r#"version="1.2""#)
            .resource("a.html", "text/x-oeb1-document", markup)
            .itemref("a.html", "")
            .view()
            .shows("An old chapter");
    }),
    ("package/identifier-type", |_| {
        let book = Epub::single("<p>x</p>")
            .metadata(
                r##"<dc:identifier id="a">9783161484100</dc:identifier><meta refines="#a" property="identifier-type" scheme="onix:codelist5">15</meta>
<dc:identifier xmlns:opf="http://www.idpf.org/2007/opf" opf:scheme="ISBN">3161484100</dc:identifier><dc:identifier>urn:doi:10.1000/182</dc:identifier>
<dc:identifier id="b">12345</dc:identifier><meta refines="#b" property="identifier-type">Shop</meta>"##,
            )
            .book();
        let found: Vec<_> = book
            .package
            .metadata
            .identifiers
            .iter()
            .map(|id| (id.value.as_str(), id.kind.as_deref()))
            .collect();
        let expected = [
            ("urn:x", None),
            ("9783161484100", Some("isbn")),
            ("3161484100", Some("isbn")),
            ("urn:doi:10.1000/182", Some("doi")),
            ("12345", Some("shop")),
        ];
        assert_eq!(found, expected);
    }),
    ("package/dtbook", |_| {
        let markup = r#"<dtbook xmlns="http://www.daisy.org/z3986/2005/dtbook/" version="2005-2"><head/><book><bodymatter><level1><h1>A title</h1><p>First text</p><p>Second text</p></level1></bodymatter></book></dtbook>"#;
        let view = Epub::new()
            .package(r#"version="2.0""#)
            .resource("a.xml", "application/x-dtbook+xml", markup)
            .itemref("a.xml", "")
            .view();
        assert!(view.area("First text").y > view.area("A title").y + 10.0);
        assert!(view.area("Second text").y > view.area("First text").y + 10.0);
    }),
    ("package/version-4", |_| {
        Epub::single("<p>From the future</p>")
            .package(r#"version="4.0" new="yes""#)
            .view()
            .shows("From the future");
    }),
    ("package/fallback-first-supported", |_| {
        let item = |id: &str, kind: &str, next: &str| {
            (
                id.to_string(),
                format!(r#"href="{id}" media-type="{kind}" fallback="{next}""#),
            )
        };
        let mut book = Epub::new();
        for (id, attributes) in [
            item("a", "application/json", "b"),
            item("b", "text/plain", "c"),
            item("c", XHTML, "d"),
            item("d", XHTML, ""),
        ] {
            book = book
                .item(&id, &attributes)
                .file(&format!("OPS/{id}"), html(&format!("<p>File {id}.</p>")));
        }
        let view = book.itemref("a", "").view();
        view.shows("File c.");
        view.hides("File d.");
    }),
    ("package/fallback-loop", |_| {
        let view = Epub::new()
            .item("a", r#"href="a" media-type="text/plain" fallback="b""#)
            .item("b", r#"href="b" media-type="text/plain" fallback="a""#)
            .itemref("a", "")
            .file("OPS/a", "a")
            .file("OPS/b", "b")
            .view();
        view.shows(MESSAGE);
    }),
    ("package/fallback-none", |_| {
        let view = Epub::new()
            .resource("a.txt", "text/plain", "plain text")
            .itemref("a.txt", "")
            .chapter("b", &html("<p>after</p>"))
            .view();
        view.shows(MESSAGE);
        view.shows("after");
    }),
    ("package/spread-sides", |_| {
        let sides = [
            ("page-spread-left", PageSpread::Left),
            ("rendition:page-spread-left", PageSpread::Left),
            ("page-spread-right", PageSpread::Right),
            ("rendition:page-spread-right", PageSpread::Right),
            ("rendition:page-spread-center", PageSpread::Center),
            ("something-else", PageSpread::Auto),
        ];
        let mut book = Epub::single("<p>x</p>");
        for (side, _) in sides {
            book = book.itemref("a", &format!(r#"properties="{side}""#));
        }
        let sections = &book.book().package.sections;
        for (section, (side, expected)) in sections[1..].iter().zip(sides) {
            assert_eq!(section.spread, expected, "{side}");
        }
    }),
    ("package/order-of-pages", |_| {
        let view = Epub::single("<p>1</p>")
            .chapter("b", &html("<p>2</p>"))
            .chapter("c", &html("<p>3</p>"))
            .itemref("a", r#"linear="no""#)
            .itemref("b", "")
            .view();
        let sections: Vec<usize> = view.pages().iter().map(|page| page.section).collect();
        assert_eq!(sections, [0, 1, 2, 4]);
        let last = view.page(4);
        assert_eq!(view.reader.previous(last).unwrap().unwrap().section, 2);
    }),
    ("package/cover", |_| {
        let book = Epub::single("<p>x</p>")
            .item("c", r#"href="c.png" media-type="image/png" properties="cover-image""#)
            .file("OPS/c.png", picture(10, 10, [255, 0, 0]))
            .book();
        assert_eq!(book.package.cover.as_deref(), Some("OPS/c.png"));
    }),
];
