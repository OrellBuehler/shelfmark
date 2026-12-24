use shelfmark_reader::{Locator, SectionKind};

use crate::Case;
use crate::view::*;

const CHAPTER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
	<head>
		<title>…</title>
	</head>

	<body id="body01">
		<p>…</p>
		<p>…</p>
		<p>…</p>
		<p>…</p>
		<p id="para05">xxx<em>yyy</em>0123456789</p>
		<p>…</p>
		<p>…</p>
		<img id="svgimg" src="foo.svg" alt="…"/>
		<p>…</p>
		<p>…</p>
	</body>
</html>"#;

fn sample() -> View {
    let mut files = Epub::new().files();
    let (_, package) = files.iter_mut().find(|(name, _)| name == "OPS/book.opf").unwrap();
    *package = br##"<?xml version="1.0"?>

<package version="2.0"
         unique-identifier="bookid"
         xmlns="http://www.idpf.org/2007/opf"
         xmlns:dc="http://purl.org/dc/elements/1.1/"
         xmlns:opf="http://www.idpf.org/2007/opf">

    <metadata>
    	<dc:title>Title</dc:title>
    	<dc:identifier id="bookid">urn:x</dc:identifier>
    	<dc:creator>Someone</dc:creator>
        <dc:language>en</dc:language>
    </metadata>

    <manifest>
        <item id="toc" properties="nav" href="toc.xhtml" media-type="application/xhtml+xml"/>
        <item id="titlepage" href="titlepage.xhtml" media-type="application/xhtml+xml"/>
        <item id="chapter01" href="chapter01.xhtml" media-type="application/xhtml+xml"/>
        <item id="chapter02" href="chapter02.xhtml" media-type="application/xhtml+xml"/>
    </manifest>

    <spine>
        <itemref id="titleref"  idref="titlepage"/>
        <itemref id="chap01ref" idref="chapter01"/>
        <itemref id="chap02ref" idref="chapter02"/>
    </spine>

</package>"##
        .to_vec();
    files.push(("OPS/titlepage.xhtml".into(), html("<p>Title</p>").into()));
    files.push(("OPS/chapter01.xhtml".into(), CHAPTER.into()));
    files.push(("OPS/chapter02.xhtml".into(), html("<p>Second</p>").into()));
    View::new(shelfmark_reader::Book::from_bytes(zip(&files)).unwrap())
}

fn locate(view: &View, cfi: &str) -> (usize, std::ops::Range<usize>) {
    let locator = Locator {
        cfi: Some(cfi.into()),
        ..Default::default()
    };
    view.reader
        .locate_range(&locator)
        .unwrap_or_else(|| panic!("{cfi} leads nowhere"))
}

fn before(view: &View, cfi: &str) -> String {
    let (section, range) = locate(view, cfi);
    assert_eq!(section, 1, "{cfi}");
    let digits = view.reader.search(1, "0123456789").unwrap()[0].range.clone();
    view.reader.text(1, digits.start - 6..range.start).unwrap()
}

pub const CASES: &[Case] = &[
    ("cfi/spec-examples", |_| {
        let view = sample();
        let points = [
            (
                "epubcfi(/6/4[chap01ref]!/4[body01]/10[para05]/3:10)",
                "xxxyyy0123456789",
            ),
            ("epubcfi(/6/4[chap01ref]!/4[body01]/10[para05]/1:0)", ""),
            ("epubcfi(/6/4[chap01ref]!/4[body01]/10[para05]/2/1:0)", "xxx"),
            ("epubcfi(/6/4[chap01ref]!/4[body01]/10[para05]/2/1:3)", "xxxyyy"),
        ];
        for (cfi, expected) in points {
            assert_eq!(before(&view, cfi), expected, "{cfi}");
        }
    }),
    ("cfi/spec-image", |_| {
        let view = sample();
        let (section, range) = locate(&view, "epubcfi(/6/4[chap01ref]!/4[body01]/16[svgimg])");
        let digits = view.reader.search(1, "0123456789").unwrap()[0].range.clone();
        assert!(section == 1 && range.start > digits.end);
    }),
    ("cfi/spec-range", |_| {
        let view = sample();
        let (section, range) = locate(&view, "epubcfi(/6/4[chap01ref]!/4[body01]/10[para05],/2/1:1,/3:4)");
        assert_eq!(view.reader.text(section, range).unwrap(), "yy0123");
    }),
    ("cfi/without-ids", |_| {
        let view = sample();
        assert_eq!(before(&view, "epubcfi(/6/4!/4/10/3:10)"), "xxxyyy0123456789");
    }),
    ("cfi/ids-correct-the-path", |_| {
        let view = sample();
        assert_eq!(
            before(&view, "epubcfi(/6/2[chap01ref]!/4[body01]/6[para05]/3:4)"),
            "xxxyyy0123"
        );
    }),
    ("cfi/text-assertion", |_| {
        let view = sample();
        assert_eq!(before(&view, "epubcfi(/6/4!/4/10/3:4[0123,4567])"), "xxxyyy0123");
        assert_eq!(before(&view, "epubcfi(/6/4!/4/10/1:3[xx,y])"), "xxx");
    }),
    ("cfi/side-bias", |_| {
        let view = sample();
        assert_eq!(before(&view, "epubcfi(/6/4!/4/10/2/1:3[;s=b])"), "xxxyyy");
        assert_eq!(before(&view, "epubcfi(/6/4!/4/10/3:0[;s=a])"), "xxxyyy");
    }),
    ("cfi/escaped-characters", |_| {
        let body = r#"<p id="a]b,c;d(e)^f=g">odd id</p><p id="z">other</p>"#;
        let view = Epub::single(body).view();
        let hit = view.reader.search(0, "odd").unwrap()[0].range.clone();
        let cfi = view.reader.position(0, hit.clone()).unwrap().cfi;
        assert!(cfi.contains("[a^]b^,c^;d^(e^)^^f^=g]"), "{cfi}");
        assert_eq!(locate(&view, &cfi), (0, hit));
    }),
    ("cfi/written-and-read-back", |_| {
        let view = sample();
        let text = view.reader.search(1, "xy").unwrap()[0].range.clone();
        let cfi = view.reader.position(1, text.start..text.end + 3).unwrap().cfi;
        assert!(
            cfi.starts_with("epubcfi(/6/4[chap01ref]!/4[body01]/10[para05]"),
            "{cfi}"
        );
        assert_eq!(locate(&view, &cfi), (1, text.start..text.end + 3));
    }),
    ("cfi/characters-outside-the-first-plane", |_| {
        let view = Epub::single("<p>😀😀end</p>").view();
        let end = view.reader.search(0, "end").unwrap()[0].range.clone();
        let cfi = view.reader.position(0, end.start..end.start).unwrap().cfi;
        assert!(cfi.ends_with("/1:4)"), "{cfi} doesn't count UTF-16 units");
        assert_eq!(locate(&view, "epubcfi(/6/2!/4/2/1:4)").1.start, end.start);
    }),
    ("cfi/comments-dont-count", |_| {
        let view = Epub::single("<p>one<!-- x -->two<?y z?>three</p>").view();
        let three = view.reader.search(0, "three").unwrap()[0].range.start;
        assert_eq!(locate(&view, "epubcfi(/6/2!/4/2/1:6)").1.start, three);
    }),
    ("cfi/links-with-a-cfi", |_| {
        let view = Epub::single("<p>one</p><p>two</p>")
            .chapter("b", &html("<p>x</p>"))
            .view();
        let two = view.reader.search(0, "two").unwrap()[0].range.start;
        let target = view.reader.follow(1, "book.opf#epubcfi(/6/2!/4/4/1:0)");
        let expected = shelfmark_reader::Place {
            section: 0,
            offset: two,
        };
        assert_eq!(target, Some(shelfmark_reader::Target::Place(expected)));
    }),
    ("cfi/pictures-as-chapters", |_| {
        let view = Epub::new()
            .resource("a.png", "image/png", picture(10, 10, [255, 0, 0]))
            .itemref("a.png", "")
            .view();
        assert_eq!(view.book().package.sections[0].kind, SectionKind::Image);
        assert!(view.reader.position(0, 0..0).unwrap().cfi.starts_with("epubcfi(/6/2!"));
    }),
    ("cfi/broken", |_| {
        let view = sample();
        for cfi in [
            "",
            "epubcfi()",
            "epubcfi(/6",
            "epubcfi(/6/4!/4/99999999999999999999:1)",
            "epubcfi(/6/4[!/4)",
            "/6/4",
        ] {
            let _ = view.reader.locate(&Locator {
                cfi: Some(cfi.into()),
                ..Default::default()
            });
        }
    }),
];
