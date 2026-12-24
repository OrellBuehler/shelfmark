use shelfmark_reader::{Hit, Target};

use crate::Case;
use crate::view::*;

const SVG: &str = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;

fn view(body: &str) -> View {
    Epub::single(body).view()
}

fn colored(body: &str) -> View {
    let body = body.replace("<svg", &format!("<svg {SVG}"));
    Epub::styled("body{line-height:1.2}svg,img{display:block}", &body).view()
}

fn drawing(content: &str) -> Shot {
    colored(&format!(r#"<svg width="200" height="200">{content}</svg>"#)).first()
}

fn in_drawing(shot: &Shot, x: f32, y: f32) -> Color {
    shot.at(20.0 + x, 20.0 + y)
}

fn math(body: &str) -> View {
    view(&format!(
        r#"<p style="font-size:24px"><math xmlns="http://www.w3.org/1998/Math/MathML">{body}</math></p>"#
    ))
}

fn like_plain(attributes: &str, plain: &str) {
    assert!(view(attributes).first().pixels == view(plain).first().pixels);
}

fn line_through(view: &View, text: &str, at: f32) -> bool {
    let (page, area) = view.place(text);
    let shot = view.shot(page);
    let around = crate::view::area(area.x + 2.0, area.y + area.height * at - 3.0, area.width - 4.0, 7.0);
    (0..7).any(|row| {
        let line = crate::view::area(around.x, around.y + row as f32, around.width, 1.0);
        shot.share(line, |c| !white(c)) > 0.98
    })
}

pub const CASES: &[Case] = &[
    ("html/headings", |_| {
        let body: String = (1..7).map(|n| format!("<h{n}>Heading</h{n}>")).collect();
        let view = view(&format!("{body}<p>Heading</p>"));
        let sizes: Vec<f32> = view.found("Heading").iter().map(|(_, areas)| areas[0].width).collect();
        assert_eq!(sizes.len(), 7);
        assert!(sizes[..6].windows(2).all(|pair| pair[0] > pair[1]), "{sizes:?}");
        assert!(sizes[0] > sizes[6] * 1.8);
    }),
    ("html/paragraphs", |_| {
        let view = view("<p>One</p><p>Two</p><div>Three</div><div>Four</div>");
        let tops: Vec<f32> = ["One", "Two", "Three", "Four"].map(|t| view.area(t).y).to_vec();
        let line = view.area("One").height;
        assert!(close(tops[1] - tops[0], line + 16.0, 3.0), "{tops:?}");
        assert!(close(tops[3] - tops[2], line, 3.0), "{tops:?}");
    }),
    ("html/lists", |_| {
        let view = view("<p>Text</p><ul><li>Outer<ul><li>Inner</li></ul></li></ul>");
        let (outer, inner) = (view.area("Outer"), view.area("Inner"));
        assert!(close(outer.x, 60.0, 1.0) && close(inner.x, 100.0, 1.0));
        let shot = view.first();
        for item in [outer, inner] {
            let marker = area(item.x - 30.0, item.y, 28.0, item.height);
            assert!(shot.count(marker, |c| !white(c)) > 3, "no marker");
        }
    }),
    ("html/numbered-lists", |_| {
        let same = |a: &str, b: &str| view(a).first().pixels == view(b).first().pixels;
        let plain = "<ol><li>item</li></ol>";
        assert!(!same(plain, r#"<ol start="3"><li>item</li></ol>"#), "start is ignored");
        assert!(!same(plain, r#"<ol type="a"><li>item</li></ol>"#), "type is ignored");
    }),
    ("html/roman-numbers", |_| {
        let same = |a: &str, b: &str| view(a).first().pixels == view(b).first().pixels;
        assert!(!same(
            r#"<ol type="I"><li>item</li></ol>"#,
            r#"<ol type="i"><li>item</li></ol>"#
        ));
        assert!(!same(
            r#"<ol type="i"><li>item</li></ol>"#,
            r#"<ol type="i" start="5"><li>item</li></ol>"#
        ));
    }),
    ("html/numbers-of-list-items", |_| {
        let same = |a: &str, b: &str| view(a).first().pixels == view(b).first().pixels;
        let third = r#"<ol start="3"><li>item</li></ol>"#;
        assert!(same(r#"<ol><li value="3">item</li></ol>"#, third), "value is ignored");
        let reversed = r#"<ol reversed=""><li>a</li><li>b</li></ol>"#;
        assert!(!same(reversed, "<ol><li>a</li><li>b</li></ol>"), "reversed is ignored");
    }),
    ("html/definition-lists", |_| {
        let view = view("<dl><dt>Term</dt><dd>Meaning</dd></dl>");
        assert!(close(view.area("Term").x, 20.0, 1.0) && close(view.area("Meaning").x, 60.0, 1.0));
        assert!(view.area("Meaning").y > view.area("Term").y);
    }),
    ("html/tables", |_| {
        let view = view(
            r#"<table><caption>Title</caption><thead><tr><th>Head</th><th>Other</th></tr></thead><tbody><tr><td>one</td><td>two</td></tr><tr><td colspan="2">wide cell with text</td></tr><tr><td rowspan="2">tall</td><td>upper</td></tr><tr><td>lower</td></tr></tbody></table>"#,
        );
        let at = |text: &str| view.area(text);
        assert!(close(at("one").y, at("two").y, 1.0) && at("two").x > at("one").right());
        assert!(at("Title").y < at("Head").y && at("Head").y < at("one").y);
        assert!(at("wide cell with text").right() > at("two").x);
        assert!(close(at("upper").x, at("lower").x, 1.0) && at("lower").y > at("upper").y);
        assert!(close(at("upper").x, at("two").x, 2.0));
    }),
    ("html/ruby", |_| {
        let view = view("<p>One <ruby>漢<rp>(</rp><rt>kan</rt><rp>)</rp></ruby> two</p>");
        let (base, note) = (view.area("漢"), view.area("kan"));
        assert!(note.y < base.y && note.height < base.height);
        assert!(close(note.middle().0, base.middle().0, 3.0));
        view.hides("(");
    }),
    ("html/details", |_| {
        let view = view("<details open=\"\"><summary>Short</summary><p>Long text</p></details>");
        assert!(view.area("Long text").y > view.area("Short").y);
        let shot = view.first();
        assert!(shot.count(view.area("Long text"), dark) > 20);
    }),
    ("html/quotes", |_| {
        let quoted = view("<p lang=\"en\">a <q>word</q> b</p>");
        let plain = view("<p>a word b</p>");
        assert!(quoted.area("b").x > plain.area("b").x + 8.0);
        let french = view("<p lang=\"fr\">a <q>word</q> b</p>");
        assert!(french.first().pixels != quoted.first().pixels);
        let nested = view("<p lang=\"en\"><q>a <q>word</q></q></p>");
        let same = view("<p lang=\"en\">“a ‘word’”</p>");
        assert!(nested.first().pixels == same.first().pixels);
    }),
    ("html/preformatted", |_| {
        let view = view("<pre>one   two\nthree\n\n  four</pre>");
        assert!(view.area("three").y > view.area("one").y + 10.0);
        assert!(view.area("four").y > view.area("three").y + 30.0);
        assert!(close(view.area("one").width, view.area("two").width, 0.5));
        assert!(close(view.area("two").x, 20.0 + 2.0 * view.area("one").width, 1.0));
        assert!(view.area("four").x > 30.0);
    }),
    ("html/sub-and-sup", |_| {
        let view = view("<p>x<sub>low</sub> x<sup>high</sup> mid</p>");
        assert!(view.glyphs("low").bottom() > view.glyphs("mid").bottom() + 1.0);
        assert!(view.glyphs("high").y < view.glyphs("mid").y - 1.0);
        assert!(view.glyphs("low").height < view.glyphs("mid").height);
    }),
    ("html/emphasis", |_| {
        let ink = |tag: &str| {
            let view = view(&format!("<p style=\"font-size:40px\"><{tag}>lilt</{tag}></p>"));
            let (shot, area) = (view.first(), view.area("lilt"));
            let top = shot
                .bounds_in(crate::view::area(area.x, area.y, 40.0, area.height / 2.0), dark)
                .unwrap();
            let bottom = area.y + area.height / 2.0;
            let foot = shot
                .bounds_in(crate::view::area(area.x, bottom, 40.0, area.height / 3.0), dark)
                .unwrap();
            (shot.count(area, dark), top.x - foot.x)
        };
        let plain = ink("span");
        for bold in ["b", "strong"] {
            assert!(ink(bold).0 as f32 > plain.0 as f32 * 1.2, "{bold} isn't bold");
        }
        for italic in ["i", "em", "cite", "dfn", "var"] {
            assert!(ink(italic).1 > plain.1 + 1.0, "{italic} isn't slanted");
        }
    }),
    ("html/lines-in-text", |_| {
        let view = view("<p><u>under</u> <ins>insert</ins> <s>strike</s> <del>delete</del> plain</p>");
        assert!(line_through(&view, "under", 0.85) && line_through(&view, "insert", 0.85));
        assert!(line_through(&view, "strike", 0.6) && line_through(&view, "delete", 0.6));
        assert!(!line_through(&view, "plain", 0.6));
    }),
    ("html/small-and-mark", |_| {
        let view = view("<p><small>word</small> <mark>noted</mark> word</p>");
        assert!(view.area("word").width < view.last("word").width * 0.9);
        let yellow = |[r, g, b, _]: Color| r > 200 && g > 200 && b < 80;
        assert!(view.first().share(view.area("noted"), yellow) > 0.4);
    }),
    ("html/breaks", |_| {
        let view = view("<p>one<br/>two</p><hr/><p>three</p>");
        assert!(view.area("two").y > view.area("one").y + 10.0);
        let (top, bottom) = (view.area("two").bottom(), view.area("three").y);
        let shot = view.first();
        let rule = shot
            .bounds_in(area(0.0, top, 400.0, bottom - top), |c| !white(c))
            .expect("a line");
        assert!(close(rule.width, 360.0, 2.0) && rule.height < 4.0);
        let long = "a".repeat(30);
        let view = Epub::single(&format!("<p>{long}<wbr/>{long}</p>")).view();
        let (_, areas) = view.found(&long).remove(0);
        assert_eq!(areas.len(), 1);
    }),
    ("html/quotations-and-figures", |_| {
        let view =
            view("<blockquote><p>Said</p></blockquote><figure><p>Shown</p><figcaption>Caption</figcaption></figure>");
        assert!(close(view.area("Said").x, 60.0, 1.0));
        assert!(close(view.area("Shown").x, 60.0, 1.0));
        assert!(view.area("Caption").y > view.area("Shown").y);
    }),
    ("html/sections", |_| {
        let view = view(
            "<main><article><header><p>head</p></header><section><p>inside</p></section><aside><p>beside</p></aside><footer><address>foot</address></footer></article></main>",
        );
        let tops = ["head", "inside", "beside", "foot"].map(|text| view.area(text).y);
        assert!(tops.windows(2).all(|pair| pair[1] > pair[0] + 10.0));
    }),
    ("html/pictures", |_| {
        let png = picture(100, 50, [255, 0, 0]);
        let show = |img: &str| {
            let view = Epub::single(&format!("<p>{img}</p>"))
                .resource("p.png", "image/png", png.clone())
                .view();
            view.first().seen(red)
        };
        let area = show(r#"<img src="p.png" alt="x"/>"#);
        assert_eq!((area.width, area.height), (100.0, 50.0));
        let area = show(r#"<img src="p.png" alt="x" width="200"/>"#);
        assert_eq!((area.width, area.height), (200.0, 100.0));
        let area = show(r#"<img src="p.png" alt="x" width="40" height="80"/>"#);
        assert!(close(area.width, 40.0, 1.0));
    }),
    ("html/picture-sources", |_| {
        for (body, width) in [
            (
                r#"<picture><source srcset="p.png" type="image/png"/><img src="no.png" alt="x"/></picture>"#,
                100.0,
            ),
            (r#"<img src="no.png" srcset="p.png 1x" alt="x"/>"#, 100.0),
            (r#"<img src="no.png" srcset="p.png 2x, no.png 1x" alt="x"/>"#, 50.0),
            (
                r#"<img src="no.png" srcset="b.png 100w, p.png 200w" sizes="200px" alt="x"/>"#,
                100.0,
            ),
            (
                r#"<img src="b.png" srcset="p.png 100w, b.png 800w" sizes="(max-width: 500px) 80px, 700px" alt="x"/>"#,
                80.0,
            ),
            (
                r#"<picture><source srcset="b.png" type="image/x-new"/><source srcset="b.png" media="(min-width: 2000px)"/><source srcset="p.png"/><img src="b.png" alt="x"/></picture>"#,
                100.0,
            ),
        ] {
            let view = Epub::single(body)
                .resource("p.png", "image/png", picture(100, 50, [255, 0, 0]))
                .resource("b.png", "image/png", picture(100, 50, [0, 0, 255]))
                .view();
            assert_eq!(view.first().seen(red).width, width, "{body}");
        }
    }),
    ("html/large-pictures-fit", |_| {
        let view = Epub::single(r#"<p><img src="p.png" alt="x"/></p>"#)
            .resource("p.png", "image/png", picture(1000, 500, [255, 0, 0]))
            .view();
        let area = view.first().seen(red);
        assert!(close(area.width, 360.0, 1.0) && close(area.height, 180.0, 1.0));
    }),
    ("html/missing-pictures", |_| {
        let view = view(r#"<p>before <img src="no.png" alt="A red house"/></p>"#);
        let before = view.area("before");
        let after = area(
            before.right() + 2.0,
            before.y,
            380.0 - before.right(),
            before.height + 10.0,
        );
        assert!(view.first().count(after, dark) > 100, "no description");
    }),
    ("html/picture-fallback", |_| {
        let view = Epub::single(r#"<p><img src="p.tif" alt="x"/></p>"#)
            .item("t", r#"href="p.tif" media-type="image/tiff" fallback="p.png""#)
            .file("OPS/p.tif", "nothing")
            .resource("p.png", "image/png", picture(100, 50, [255, 0, 0]))
            .view();
        assert_eq!(view.first().seen(red).width, 100.0);
    }),
    ("html/new-picture-formats", |_| {
        for (name, kind, right_blue) in [
            ("see-through", "avif", false),
            ("ten-bits", "avif", true),
            ("two-colors", "jxl", true),
        ] {
            let bytes = std::fs::read(format!(
                "{}/tests/spec/pictures/{name}.{kind}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let media_type = format!("image/{kind}");
            for body in [
                format!(r#"<p><img src="p.{kind}" alt="x"/></p>"#),
                format!(r#"<div style="width:40px;height:20px;background:url(p.{kind})"></div>"#),
                format!(
                    r#"<picture><source srcset="p.{kind}" type="{media_type}"/><img src="no.png" alt="x"/></picture>"#
                ),
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><image href="p.{kind}" width="40" height="20"/></svg>"#
                ),
            ] {
                let view = Epub::single(&body)
                    .resource(&format!("p.{kind}"), &media_type, bytes.clone())
                    .view();
                let shot = view.first();
                let left = shot.seen(red);
                assert!(
                    close(left.width, 20.0, 1.0) && close(left.height, 20.0, 1.0),
                    "{body}: {left:?}"
                );
                let right = area(left.right() + 2.0, left.y + 2.0, 16.0, 16.0);
                let share = if right_blue {
                    shot.share(right, blue)
                } else {
                    shot.share(right, white)
                };
                assert!(share > 0.95, "{body}: {share}");
            }
            let view = Epub::new()
                .resource("p", &media_type, bytes.clone())
                .itemref("p", "")
                .view();
            assert!(view.first().seen(red).width > 100.0, "{name}");
            let view = Epub::single(&format!(r#"<p>before <img src="p.{kind}" alt="x"/> after</p>"#))
                .resource(&format!("p.{kind}"), &media_type, &bytes[..bytes.len() * 2 / 3])
                .view();
            view.shows("after");
        }
    }),
    ("html/hidden", |_| {
        let view = view("<p hidden=\"\">invisible</p><p>visible</p>");
        view.shows("visible");
        view.hides("invisible");
    }),
    ("html/links", |_| {
        let long = "<p>filler text</p>".repeat(60);
        let view = Epub::single(&format!(
            r##"<p><a href="#end">down</a> <a href="b.xhtml#x">over</a></p>{long}<p id="end">The end</p>"##
        ))
        .chapter("b", &html(&format!("{long}<p><a name=\"x\"/>Named</p>")))
        .view();
        let follow = |text: &str| {
            let (page, area) = view.place(text);
            match view.reader.hit(page, area.middle().0, area.middle().1).unwrap() {
                Some(Hit::Link { href, .. }) => view.reader.follow(0, &href),
                _ => None,
            }
        };
        for (link, goal) in [("down", "The end"), ("over", "Named")] {
            let Some(Target::Place(place)) = follow(link) else {
                panic!("{link} is no link");
            };
            assert_eq!(view.reader.page_of(place).unwrap(), view.place(goal).0);
        }
    }),
    ("html/direction", |_| {
        let view = view("<p dir=\"rtl\">שלום</p><p dir=\"rtl\">abc!</p><p>one <span dir=\"rtl\">שלום 3</span> two</p>");
        assert!(close(view.area("שלום").right(), 380.0, 1.0));
        assert!(view.area("!").x < view.area("abc").x && view.area("abc").x > 300.0);
        assert!(view.last("3").x < view.last("שלום").x);
    }),
    ("html/direction-override", |_| {
        let view = view("<p><bdo dir=\"rtl\">abc</bdo></p>");
        assert!(view.area("a").x > view.area("c").x);
    }),
    ("html/old-attributes", |_| {
        let view = view(
            r##"<p align="center">middle</p><p align="right">right</p><p><font color="#ff0000" size="6">large</font> <tt>mono</tt></p><center>center</center>"##,
        );
        assert!(close(view.area("middle").middle().0, 200.0, 1.0));
        assert!(close(view.area("right").right(), 380.0, 1.0));
        assert!(close(view.area("center").middle().0, 200.0, 1.0));
        assert!(red(view.color("large")) && view.glyphs("large").height > view.glyphs("mono").height * 1.3);
    }),
    ("html/embedded-pages", |_| {
        let view = Epub::single(r#"<p>before</p><iframe src="i.xhtml" width="200" height="100"></iframe><p>after</p>"#)
            .resource("i.xhtml", XHTML, page("<style>p{color:#f00}</style>", "<p>inside</p>"))
            .view();
        let shot = view.first();
        assert!(shot.count(shot.whole(), red) > 50);
        assert!(view.area("after").y > view.area("before").y + 100.0);
    }),
    ("html/embedded-in-itself", |_| {
        let frames = r#"<iframe src="a.xhtml"></iframe>"#.repeat(20);
        view(&format!("<p>text</p>{frames}")).shows("text");
    }),
    ("html/objects", |_| {
        let view = Epub::single(r#"<object data="p.png" type="image/png"><p>not needed</p></object>"#)
            .resource("p.png", "image/png", picture(100, 50, [255, 0, 0]))
            .view();
        assert_eq!(view.first().seen(red).width, 100.0);
        view.hides("not needed");
        let inside = page("<style>p{color:#f00}</style>", "<p>inside</p>");
        let drawing = format!(r#"<svg {SVG} width="100" height="50"><rect width="100" height="50" fill="red"/></svg>"#);
        let view = Epub::single(
            r#"<object data="i.xhtml" type="application/xhtml+xml" width="200" height="100"><p>not needed</p></object><embed src="d.svg" width="80"/>"#,
        )
        .resource("i.xhtml", XHTML, inside)
        .resource("d.svg", "image/svg+xml", drawing)
        .view();
        let shot = view.first();
        assert!(shot.count(area(20.0, 20.0, 200.0, 100.0), red) > 50);
        assert_eq!(shot.at(60.0, 140.0), [255, 0, 0, 255]);
        view.hides("not needed");
    }),
    ("html/object-fallback", |_| {
        Epub::single(r#"<object data="x.foo" type="application/x-foo"><p>shown instead</p></object>"#)
            .resource("x.foo", "application/x-foo", "foo")
            .view()
            .shows("shown instead");
    }),
    ("html/scripts-and-templates", |_| {
        let view = view(
            "<script>var hidden = 'program text';</script><template><p>template text</p></template><noscript><p>without scripts</p></noscript><p>text</p>",
        );
        view.hides("program text");
        view.hides("template text");
        view.shows("without scripts");
    }),
    ("html/media-fallback", |_| {
        let view = view(
            r#"<p>before</p><video src="v.xyz"><p>no film</p></video><audio src="a.xyz"><p>no sound</p></audio><canvas><p>no canvas</p></canvas><p>after</p>"#,
        );
        for text in ["no film", "no sound", "no canvas"] {
            view.shows(text);
        }
    }),
    ("html/forms", |_| {
        let view = view(
            r#"<form action="https://example.org/send" method="post"><p>Name <input type="text" value="x"/> <input type="checkbox"/></p><select><option>first</option></select><textarea>notes</textarea><p><button type="submit">Send</button></p></form><p>after</p>"#,
        );
        assert!(view.area("after").y > view.area("Name").y);
        let page = view.page(0);
        for y in (0..700).step_by(10) {
            for x in (0..400).step_by(20) {
                let hit = view.reader.hit(page, x as f32, y as f32).unwrap();
                assert!(!matches!(hit, Some(Hit::Link { .. })));
            }
        }
    }),
    ("html/unknown-elements", |_| {
        let view = view("<my-box><p>custom</p></my-box><blink>old</blink> <x:y xmlns:x=\"urn:x\">foreign</x:y>");
        for text in ["custom", "old", "foreign"] {
            view.shows(text);
        }
    }),
    ("html/rdfa", |_| {
        like_plain(
            r#"<div vocab="http://schema.org/" typeof="Book" prefix="dc: http://purl.org/dc/terms/"><p property="name" about="x" resource="y" content="z" datatype="t">Moby Dick</p></div>"#,
            "<div><p>Moby Dick</p></div>",
        );
    }),
    ("html/microdata", |_| {
        like_plain(
            r#"<div itemscope="" itemtype="http://schema.org/Book" itemid="x"><p itemprop="name">Moby Dick</p></div>"#,
            "<div><p>Moby Dick</p></div>",
        );
    }),
    ("html/its", |_| {
        like_plain(
            r#"<div xmlns:its="http://www.w3.org/2005/11/its" its:version="2.0"><p its:translate="no" its:dir="rtl" its:term="yes">Moby Dick</p></div>"#,
            "<div><p>Moby Dick</p></div>",
        );
    }),
    ("html/custom-attributes", |_| {
        like_plain(
            r#"<div xmlns:shop="http://example.org/shop" shop:hidden="true" data-x="y"><p shop:style="color:red" ssml:ph="x" xmlns:ssml="http://www.w3.org/2001/10/synthesis">Moby Dick</p></div>"#,
            "<div><p>Moby Dick</p></div>",
        );
    }),
    ("html/epub-switch", |_| {
        let view = view(
            r#"<epub:switch id="s"><epub:case required-namespace="http://www.xml-cml.org/schema"><p>chemistry</p></epub:case><epub:default><p>default text</p></epub:default></epub:switch><epub:trigger action="show" ref="x"/>"#,
        );
        view.shows("default text");
        view.hides("chemistry");
    }),
    ("math/fraction", |_| {
        let view = math("<mfrac><mi>a</mi><mi>b</mi></mfrac>");
        let (top, bottom) = (view.glyphs("a"), view.glyphs("b"));
        assert!(top.bottom() < bottom.y && close(top.middle().0, bottom.middle().0, 3.0));
        let gap = area(top.x - 4.0, top.bottom(), top.width + 8.0, bottom.y - top.bottom());
        let line = view.first().bounds_in(gap, |c| !white(c)).expect("a fraction line");
        assert!(line.width > top.width && line.height < 5.0);
    }),
    ("math/roots", |_| {
        let view = math("<msqrt><mi>a</mi></msqrt><mo>+</mo><mroot><mi>b</mi><mn>3</mn></mroot>");
        let shot = view.first();
        for text in ["a", "b"] {
            let glyph = view.glyphs(text);
            let above = area(glyph.x, glyph.y - 14.0, glyph.width, 13.0);
            assert!(shot.bounds_in(above, |c| !white(c)).is_some(), "no line above {text}");
            let sign = area(glyph.x - 14.0, glyph.y - 8.0, 13.0, 30.0);
            assert!(shot.count(sign, |c| !white(c)) > 20, "no root before {text}");
        }
        let (index, base) = (view.glyphs("3"), view.glyphs("b"));
        assert!(index.x < base.x && index.height < base.height && index.y < base.y);
        let view = math("<msqrt><mfrac><mi>a</mi><mi>b</mi></mfrac></msqrt>");
        let (a, b) = (view.glyphs("a"), view.glyphs("b"));
        let sign = view
            .first()
            .bounds_in(area(20.0, 0.0, a.x - 24.0, 200.0), dark)
            .unwrap();
        assert!(sign.y < b.y && sign.bottom() > b.y, "the root is too small");
        assert!(a.y > sign.y);
    }),
    ("math/scripts", |_| {
        let view = math("<msub><mi>a</mi><mn>1</mn></msub><msup><mi>b</mi><mn>2</mn></msup>");
        let at = |text: &str| view.glyphs(text);
        assert!(at("1").bottom() > at("a").bottom() + 1.0 && at("1").x > at("a").x);
        assert!(at("2").y < at("b").y + 1.0 && at("2").x > at("b").x);
        assert!(at("1").height < at("b").height * 0.9);
    }),
    ("math/scripts-together", |_| {
        let view = math("<msubsup><mi>c</mi><mn>3</mn><mn>4</mn></msubsup>");
        let (base, low, high) = (view.glyphs("c"), view.glyphs("3"), view.glyphs("4"));
        assert!(low.bottom() > base.bottom() + 1.0 && high.y < base.y);
        assert!(close(low.x, high.x, 3.0), "the scripts aren't above each other");
    }),
    ("math/scripts-before", |_| {
        let view =
            math("<mmultiscripts><mi>X</mi><mn>1</mn><mn>2</mn><mprescripts/><mn>3</mn><mn>4</mn></mmultiscripts>");
        let at = |text: &str| view.glyphs(text);
        assert!(at("3").x < at("X").x && at("4").x < at("X").x && at("1").x > at("X").x);
        assert!(at("4").y < at("3").y);
    }),
    ("math/under-and-over", |_| {
        let view = math("<munderover><mo>∑</mo><mi>i</mi><mi>n</mi></munderover><mi>x</mi>");
        let (sum, low, high) = (view.glyphs("∑"), view.glyphs("i"), view.glyphs("n"));
        assert!(high.bottom() <= sum.y + 1.0 && low.y >= sum.bottom() - 1.0);
        assert!(close(high.middle().0, sum.middle().0, 4.0));
        assert!(view.glyphs("x").x > sum.x);
    }),
    ("math/tables", |_| {
        let view = math(
            "<mtable><mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd></mtr><mtr><mtd><mn>3</mn></mtd><mtd><mn>4</mn></mtd></mtr></mtable>",
        );
        let at = |text: &str| view.area(text);
        assert!(close(at("1").y, at("2").y, 1.0) && close(at("1").middle().0, at("3").middle().0, 2.0));
        assert!(at("3").y > at("1").y + 10.0 && at("4").x > at("3").x + 10.0);
    }),
    ("math/fences", |_| {
        let view = math(r#"<mfenced open="[" close="]" separators=";"><mi>a</mi><mi>b</mi></mfenced>"#);
        let shot = view.first();
        let (a, b) = (view.glyphs("a"), view.glyphs("b"));
        for (x, width) in [
            (a.x - 12.0, 11.0),
            (a.right() + 1.0, b.x - a.right() - 2.0),
            (b.right() + 1.0, 14.0),
        ] {
            assert!(
                shot.count(area(x, a.y - 6.0, width, 30.0), dark) > 3,
                "a sign is missing"
            );
        }
    }),
    ("math/growing-brackets", |_| {
        let view = math("<mrow><mo>(</mo><mfrac><mi>a</mi><mi>b</mi></mfrac><mo>)</mo></mrow>");
        let (a, b) = (view.glyphs("a"), view.glyphs("b"));
        let shot = view.first();
        let left = area(20.0, a.y - 10.0, a.x - 24.0, b.bottom() - a.y + 20.0);
        let bracket = shot.bounds_in(left, dark).expect("a bracket");
        assert!(bracket.height > (b.bottom() - a.y) * 0.85, "the bracket is too small");
        let view = math(
            "<msup><mrow><mo>[</mo><mfrac><mi>a</mi><mi>b</mi></mfrac><mo>]</mo></mrow><mn>2</mn></msup><mo>(</mo><mi>x</mi><mo>)</mo>",
        );
        assert!(view.glyphs("2").y < view.glyphs("a").y, "the exponent is too low");
        let small = view.glyphs("x");
        let bracket = area(small.right(), small.y - 30.0, 12.0, 80.0);
        assert!(view.first().bounds_in(bracket, dark).unwrap().height < 35.0);
    }),
    ("math/annotations", |_| {
        let view = math(
            r#"<semantics><mrow><mi>a</mi></mrow><annotation encoding="application/x-tex">secret tex</annotation><annotation-xml encoding="MathML-Content"><ci>content</ci></annotation-xml></semantics>"#,
        );
        view.shows("a");
        view.hides("secret tex");
        view.hides("content");
    }),
    ("math/italic-letters", |_| {
        let view = math("<mi>x</mi><mi>sin</mi><mn>7</mn>");
        let upright = Epub::single(r#"<p style="font-size:24px">sin</p>"#).view();
        assert!(
            close(view.area("sin").width, upright.area("sin").width, 0.5),
            "“sin” should be upright"
        );
    }),
    ("math/spaces-around-signs", |_| {
        let view = math("<mi>a</mi><mo>=</mo><mi>b</mi>");
        let (a, sign) = (view.glyphs("a"), view.glyphs("="));
        assert!(sign.x - a.right() > 4.0, "only {} before the sign", sign.x - a.right());
    }),
    ("math/colors-and-variants", |_| {
        let view = math(r#"<mi mathcolor="red" mathvariant="normal">x</mi><mi mathvariant="bold">v</mi>"#);
        let plain = math("<mi>x</mi><mi>v</mi>");
        assert!(view.first().count(view.area("x"), red) > 5);
        assert!(view.area("v").width > plain.area("v").width);
    }),
    ("math/displayed", |_| {
        let view = view(
            r#"<p>text</p><math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mi>W</mi></math><p>more</p>"#,
        );
        assert!(close(view.area("W").middle().0, 200.0, 2.0));
        assert!(view.area("W").y > view.area("text").y && view.area("more").y > view.area("W").y);
    }),
    ("svg/shapes", |_| {
        let shot = drawing(
            r##"<rect x="10" y="10" width="40" height="40" fill="red"/><circle cx="100" cy="30" r="20" fill="green"/><ellipse cx="160" cy="30" rx="30" ry="10" fill="blue"/>
<path d="M10 80 h40 v40 h-40 z" style="fill:#f00"/><polygon points="80,80 120,80 100,120" fill="green"/><line x1="140" y1="100" x2="190" y2="100" stroke="blue" stroke-width="6"/><polyline points="10,150 100,150 100,190" fill="none" stroke="red" stroke-width="6"/>"##,
        );
        for (x, y, color) in [
            (30.0, 30.0, red as fn(Color) -> bool),
            (100.0, 30.0, green),
            (185.0, 30.0, blue),
            (30.0, 100.0, red),
            (100.0, 90.0, green),
            (165.0, 100.0, blue),
            (50.0, 150.0, red),
            (100.0, 180.0, red),
            (185.0, 15.0, white),
            (82.0, 115.0, white),
            (50.0, 170.0, white),
        ] {
            assert!(color(in_drawing(&shot, x, y)), "wrong color at {x}, {y}");
        }
    }),
    ("svg/scales", |_| {
        let view = colored(r#"<svg viewBox="0 0 10 5"><rect width="10" height="5" fill="red"/></svg>"#);
        let area = view.first().seen(red);
        assert!(close(area.width, 360.0, 1.0) && close(area.height, 180.0, 1.0));
    }),
    ("svg/text", |_| {
        let shot = drawing(r#"<text x="20" y="100" font-size="40" fill="red">Word</text>"#);
        let ink = shot.seen(red);
        assert!(close(ink.x, 40.0, 5.0) && ink.height > 25.0 && ink.bottom() > 110.0 && ink.bottom() < 125.0);
    }),
    ("svg/text-can-be-found", |_| {
        let view = colored(r#"<svg width="200" height="200"><text x="20" y="100">Needle</text></svg>"#);
        view.shows("Needle");
        let view = colored(
            r##"<svg viewBox="0 0 100 100"><g transform="translate(10 0)"><text x="10" y="50" font-size="10" fill="#f00">Thread <tspan fill="#00f" dy="10">Needle</tspan></text></g></svg>"##,
        );
        let shot = view.first();
        for (word, color) in [("Thread", red as fn(Color) -> bool), ("Needle", blue)] {
            let (found, seen) = (view.area(word), shot.seen(color));
            assert!(
                found.x <= seen.x + 1.0 && found.right() >= seen.right() - 1.0,
                "{found:?} {seen:?}"
            );
            assert!(
                found.y <= seen.y && found.bottom() >= seen.bottom(),
                "{found:?} {seen:?}"
            );
            assert!(found.width < seen.width * 1.3 && found.height < seen.height * 2.0);
        }
    }),
    ("svg/pictures", |_| {
        let png = picture(10, 10, [255, 0, 0]);
        for href in ["href", "xlink:href"] {
            let body = format!(
                r#"<svg {SVG} width="200" height="200"><image {href}="p.png" width="100" height="100"/></svg>"#
            );
            let view = Epub::single(&body).resource("p.png", "image/png", png.clone()).view();
            assert!(close(view.first().seen(red).width, 100.0, 1.0), "{href}");
        }
    }),
    ("svg/reuse", |_| {
        let shot = drawing(
            r##"<defs><rect id="r" width="40" height="40" fill="red"/><symbol id="s" viewBox="0 0 10 10"><rect width="10" height="10" fill="blue"/></symbol></defs><use xlink:href="#r" x="10" y="10"/><use href="#r" x="100" y="10"/><use href="#s" x="10" y="100" width="50" height="50"/>"##,
        );
        assert!(red(in_drawing(&shot, 30.0, 30.0)) && red(in_drawing(&shot, 120.0, 30.0)));
        assert!(blue(in_drawing(&shot, 35.0, 125.0)) && white(in_drawing(&shot, 75.0, 30.0)));
    }),
    ("svg/gradients", |_| {
        let shot = drawing(
            r##"<defs><linearGradient id="g"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient><radialGradient id="h"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></radialGradient></defs><rect width="200" height="50" fill="url(#g)"/><rect y="100" width="100" height="100" fill="url(#h)"/>"##,
        );
        assert!(red(in_drawing(&shot, 3.0, 25.0)) && blue(in_drawing(&shot, 197.0, 25.0)));
        assert!(red(in_drawing(&shot, 50.0, 150.0)) && blue(in_drawing(&shot, 3.0, 103.0)));
    }),
    ("svg/clips-and-masks", |_| {
        let shot = drawing(
            r##"<defs><clipPath id="c"><rect width="50" height="50"/></clipPath><mask id="m"><rect x="100" width="50" height="50" fill="white"/></mask></defs><rect width="100" height="100" fill="red" clip-path="url(#c)"/><rect x="100" width="100" height="100" fill="blue" mask="url(#m)"/>"##,
        );
        assert!(red(in_drawing(&shot, 25.0, 25.0)) && white(in_drawing(&shot, 75.0, 25.0)));
        assert!(blue(in_drawing(&shot, 125.0, 25.0)) && white(in_drawing(&shot, 175.0, 25.0)));
    }),
    ("svg/patterns", |_| {
        let shot = drawing(
            r##"<defs><pattern id="p" width="20" height="20" patternUnits="userSpaceOnUse"><rect width="10" height="20" fill="red"/></pattern></defs><rect width="100" height="100" fill="url(#p)"/>"##,
        );
        assert!(red(in_drawing(&shot, 5.0, 50.0)) && white(in_drawing(&shot, 15.0, 50.0)));
    }),
    ("svg/filters", |_| {
        let shot = drawing(
            r##"<defs><filter id="f"><feFlood flood-color="#00f"/></filter></defs><rect width="60" height="60" fill="red" filter="url(#f)"/>"##,
        );
        assert!(blue(in_drawing(&shot, 30.0, 30.0)));
    }),
    ("svg/own-styles", |_| {
        let shot = drawing(
            r#"<style>.a{fill:red}#b{fill:blue;opacity:1}</style><rect class="a" width="50" height="50"/><rect id="b" x="100" width="50" height="50"/>"#,
        );
        assert!(red(in_drawing(&shot, 25.0, 25.0)) && blue(in_drawing(&shot, 125.0, 25.0)));
    }),
    ("svg/transforms", |_| {
        let shot = drawing(
            r#"<g transform="translate(100 100) rotate(45) scale(2)"><rect x="-10" y="-10" width="20" height="20" fill="red"/></g>"#,
        );
        assert!(red(in_drawing(&shot, 100.0, 75.0)) && white(in_drawing(&shot, 82.0, 82.0)));
    }),
    ("svg/links", |_| {
        let chapter = format!(
            r#"<svg {SVG} viewBox="0 0 400 700"><a xlink:href="b.xhtml"><rect width="400" height="300" fill="red"/></a></svg>"#
        );
        let view = Epub::new()
            .resource("a.svg", "image/svg+xml", chapter)
            .itemref("a.svg", "")
            .chapter("b", &html("<p>goal</p>"))
            .view();
        match view.reader.hit(view.page(0), 200.0, 150.0).unwrap() {
            Some(Hit::Link { href, .. }) => {
                assert!(matches!(view.reader.follow(0, &href), Some(Target::Place(place)) if place.section == 1));
            }
            other => panic!("no link but {other:?}"),
        }
        let view = colored(
            r#"<svg viewBox="0 0 100 50"><text x="10" y="30" font-size="10">Go <a href="x">there</a></text></svg>"#,
        );
        let area = view.area("there");
        let hit = |x: f32, y: f32| view.reader.hit(view.page(0), x, y).unwrap();
        let (x, y) = area.middle();
        assert!(matches!(hit(x, y), Some(Hit::Link { href, .. }) if href == "x"));
        assert!(matches!(hit(area.x - 30.0, y), Some(Hit::Text { .. })));
        let links = view.reader.links(view.page(0)).unwrap();
        assert!(links.iter().any(|link| close(link.x, area.x, 1.0)));
    }),
    ("svg/html-inside", |_| {
        let shot = drawing(
            r#"<foreignObject width="100" height="100"><div xmlns="http://www.w3.org/1999/xhtml" style="background:#f00;width:100px;height:100px"></div></foreignObject>"#,
        );
        assert!(red(in_drawing(&shot, 50.0, 50.0)));
        let view = colored(
            r##"<svg viewBox="0 0 100 100"><g transform="translate(20 10)"><foreignObject x="10" y="10" width="50" height="50"><p xmlns="http://www.w3.org/1999/xhtml" style="margin:0;font-size:10px;color:#f00">Needle</p></foreignObject></g></svg>"##,
        );
        let (found, seen) = (view.area("Needle"), view.first().seen(red));
        assert!(close(found.x, 20.0 + 0.3 * 360.0, 1.0) && close(found.x, seen.x, 5.0));
        assert!(close(found.width, seen.width, 6.0) && close(found.middle().1, seen.middle().1, 8.0));
        assert_eq!(view.page(0).count, 1);
    }),
    ("svg/titles-stay-hidden", |_| {
        let view = colored(
            r#"<svg width="100" height="100"><title>tool tip</title><desc>description</desc><metadata>data about it</metadata><rect width="100" height="100" fill="red"/></svg>"#,
        );
        view.hides("tool tip");
        view.hides("data about it");
    }),
];
