use shelfmark_reader::{Area, Hit, Mark, Settings, Theme};

use crate::Case;
use crate::view::*;

const LOREM: &str = "The quick brown fox jumps over the lazy dog and runs through the green forest until the evening comes and every star is shining bright.";

fn view(css: &str, body: &str) -> View {
    Epub::styled(css, body).view()
}

fn shot(css: &str, body: &str) -> Shot {
    view(&format!("p{{margin:0}}{css}"), body).first()
}

fn boxes(css: &str) -> Shot {
    shot(
        &format!("div{{width:100px;height:50px}}{css}"),
        r#"<div id="a" class="one two"></div><div id="b"></div>"#,
    )
}

fn is_red(css: &str, body: &str) {
    let view = view(css, body);
    assert!(red(view.color("target")), "“target” isn't red with {css}");
}

fn not_red(css: &str, body: &str) {
    let view = view(css, body);
    assert!(!red(view.color("target")), "“target” is red with {css}");
}

fn sees_box(css: &str, x: f32, y: f32, width: f32, height: f32) {
    let found = boxes(css).seen(red);
    let expected = area(x, y, width, height);
    let same = [
        (found.x, expected.x),
        (found.y, expected.y),
        (found.width, expected.width),
        (found.height, expected.height),
    ]
    .iter()
    .all(|(a, b)| close(*a, *b, 1.0));
    assert!(same, "{found:?} instead of {expected:?} with {css}");
}

fn differs(css: &str, body: &str) {
    assert!(shot(css, body).pixels != shot("", body).pixels, "{css} does nothing");
}

fn looks_like(css: &str, body: &str, other: &str, text: &str) {
    assert!(shot(css, body).is_like(&shot(other, text)), "{css} looks different");
}

fn word_gap(view: &View, first: &str, second: &str) -> f32 {
    view.area(second).x - view.area(first).right()
}

fn page_of(view: &View, text: &str) -> usize {
    view.place(text).0.index
}

fn with(settings: Settings, css: &str, body: &str) -> View {
    let view = view(css, body);
    view.reader.set_settings(settings);
    view
}

pub const CASES: &[Case] = &[
    ("css/selectors", |_| {
        let body = r#"<div id="i" class="a b" title="some words" lang="de-CH"><p>x</p><p class="t">target</p><span>y</span></div>"#;
        for selector in [
            "div p.t",
            "#i > .t",
            ".a.b .t",
            "p + p",
            "p ~ p",
            "[title] .t",
            "[title~=words] .t",
            "[title^=some] .t",
            "[title$=words] .t",
            "[title*='me wo'] .t",
            "[lang|=de] .t",
            "p:nth-child(2)",
            "p:nth-of-type(2n)",
            "p:nth-last-child(2)",
            "p:last-of-type",
            "p:not(:first-child)",
            ":is(p, li):where(.t)",
            "p.t:not(:empty)",
            "* p.t",
        ] {
            is_red(&format!("{selector}{{color:red}}"), body);
        }
        for selector in [
            "div > div .t",
            "p:first-child",
            ".A .t",
            "[title=some] .t",
            "p:only-child",
            ":root > .t",
        ] {
            not_red(&format!("{selector}{{color:red}}"), body);
        }
    }),
    ("css/selector-has", |_| {
        is_red("div:has(span) p{color:red}", "<div><p>target</p><span>x</span></div>");
    }),
    ("css/selector-lang", |_| {
        is_red(":lang(de) p{color:red}", r#"<div lang="de-CH"><p>target</p></div>"#);
    }),
    ("css/cascade", |_| {
        let body = r#"<div id="i"><p class="t">target</p></div>"#;
        is_red("p{color:blue}.t{color:red}p{color:blue}", body);
        is_red("p{color:red!important}#i .t{color:blue}", body);
        is_red("p{color:blue}p{color:red}", body);
        is_red("p{color:blue}", r#"<p style="color:red">target</p>"#);
        is_red("div{color:red}p{color:inherit}", body);
        is_red("div{color:red}p{color:blue;color:unset}", body);
        is_red("div{color:red}p{color:not-a-color;unknown:1}", body);
        is_red("@layer x{p.t{color:blue}}p{color:red}", body);
    }),
    ("css/nesting", |_| {
        is_red("div{& p{color:red}}", "<div><p>target</p></div>");
    }),
    ("css/imports", |_| {
        let view = Epub::new()
            .chapter(
                "a",
                &page(
                    r#"<link rel="stylesheet" type="text/css" href="css/a.css"/>"#,
                    "<p>target</p>",
                ),
            )
            .resource(
                "css/a.css",
                "text/css",
                "@import 'b.css';@import url(../c.css) print;p{margin:0}",
            )
            .resource("css/b.css", "text/css", "p{color:red}")
            .resource("c.css", "text/css", "p{color:blue}")
            .view();
        assert!(red(view.color("target")));
    }),
    ("css/style-sheet-instruction", |_| {
        let markup =
            html("<p>target</p>").replace("<html ", r#"<?xml-stylesheet type="text/css" href="a.css"?><html "#);
        let view = Epub::new()
            .chapter("a", &markup)
            .resource("a.css", "text/css", "p{color:red}")
            .view();
        assert!(red(view.color("target")));
    }),
    ("css/alternate-style-sheets", |_| {
        let head = r#"<link rel="stylesheet" href="a.css"/><link rel="alternate stylesheet" title="x" href="b.css"/>"#;
        let view = Epub::new()
            .chapter("a", &page(head, "<p>target</p>"))
            .resource("a.css", "text/css", "p{color:red}")
            .resource("b.css", "text/css", "p{color:blue}")
            .view();
        assert!(red(view.color("target")));
    }),
    ("css/charset", |_| {
        let mut css = b"@charset \"iso-8859-1\";.\xe4{color:red}".to_vec();
        css.extend(b"p{margin:0}");
        let head = r#"<link rel="stylesheet" href="a.css"/>"#;
        let view = Epub::new()
            .chapter("a", &page(head, "<p class=\"ä\">target</p>"))
            .resource("a.css", "text/css", css)
            .view();
        assert!(red(view.color("target")));
    }),
    ("css/media", |_| {
        let body = "<p>target</p>";
        is_red("@media screen{p{color:red}}@media print{p{color:blue}}", body);
        is_red(
            "@media (min-width:300px){p{color:red}}@media (min-width:5000px){p{color:blue}}",
            body,
        );
        is_red("@media all and (orientation:portrait){p{color:red}}", body);
        is_red("@media not print{p{color:red}}@media amzn-kf8{p{color:blue}}", body);
    }),
    ("css/supports", |_| {
        is_red(
            "@supports (display:block){p{color:red}}@supports (display:nonsense){p{color:blue}}",
            "<p>target</p>",
        );
    }),
    ("css/namespaces", |_| {
        is_red(
            "@namespace h 'http://www.w3.org/1999/xhtml';@namespace e 'http://www.idpf.org/2007/ops';h|p[e|type~=note]{color:red}",
            r#"<p epub:type="note">target</p>"#,
        );
    }),
    ("css/variables-and-math", |_| {
        is_red(":root{--c:red}p{color:var(--c)}", "<p>target</p>");
        is_red("p{color:var(--none,red)}", "<p>target</p>");
        sees_box("#a{background:red;width:calc(50% - 30px)}", 20.0, 20.0, 150.0, 50.0);
        sees_box("#a{background:red;width:min(80px,50%)}", 20.0, 20.0, 80.0, 50.0);
        sees_box("#a{background:red;width:clamp(10px,90%,60px)}", 20.0, 20.0, 60.0, 50.0);
    }),
    ("css/units", |_| {
        for (width, expected) in [
            ("50%", 180.0),
            ("5em", 80.0),
            ("5rem", 80.0),
            ("1in", 96.0),
            ("2.54cm", 96.0),
            ("25.4mm", 96.0),
            ("72pt", 96.0),
            ("6pc", 96.0),
            ("50vw", 180.0),
            ("10vh", 66.0),
        ] {
            sees_box(
                &format!("#a{{background:red;width:{width}}}"),
                20.0,
                20.0,
                expected,
                50.0,
            );
        }
        let shot = boxes("#a{background:red;width:10ex}");
        let width = shot.seen(red).width;
        assert!((60.0..110.0).contains(&width), "10ex are {width}px");
    }),
    ("css/colors", |_| {
        for color in [
            "#f00",
            "#ff0000",
            "#ff0000ff",
            "rgb(255,0,0)",
            "rgb(100% 0% 0%)",
            "hsl(0,100%,50%)",
            "hwb(0 0% 0%)",
            "rgba(255,0,0,1)",
            "RED",
            "color(srgb 1 0 0)",
        ] {
            sees_box(&format!("#a{{background:{color}}}"), 20.0, 20.0, 100.0, 50.0);
        }
        let half = boxes("#a{background:rgba(255,0,0,.5)}").at(50.0, 40.0);
        assert!(half[0] == 255 && close(half[1] as f32, 128.0, 3.0));
        sees_box("#a{color:red;background:currentColor}", 20.0, 20.0, 100.0, 50.0);
    }),
    ("css/opacity", |_| {
        let half = boxes("#a{background:red;opacity:.5}").at(50.0, 40.0);
        assert!(half[0] == 255 && close(half[1] as f32, 128.0, 3.0));
    }),
    ("css/visibility", |_| {
        let shot = boxes("#a{background:red;visibility:hidden}#b{background:blue}");
        assert_eq!(shot.count(shot.whole(), red), 0);
        assert!(close(shot.seen(blue).y, 70.0, 1.0));
        let shot = boxes("#a{background:red;display:none}#b{background:blue}");
        assert!(close(shot.seen(blue).y, 20.0, 1.0));
    }),
    ("css/background-pictures", |_| {
        let show = |css: &str| {
            Epub::styled(
                &format!("div{{width:100px;height:60px;background:url(p.png)}}{css}"),
                "<div></div>",
            )
            .resource("p.png", "image/png", picture(20, 20, [255, 0, 0]))
            .view()
            .first()
        };
        assert!(close(show("").seen(red).width, 100.0, 1.0));
        let once = show("div{background-repeat:no-repeat}").seen(red);
        assert_eq!((once.width, once.height), (20.0, 20.0));
        let placed = show("div{background-repeat:no-repeat;background-position:right bottom}").seen(red);
        assert_eq!((placed.right(), placed.bottom()), (120.0, 80.0));
        let sized = show("div{background-repeat:no-repeat;background-size:50px 30px}").seen(red);
        assert_eq!((sized.width, sized.height), (50.0, 30.0));
        assert!(close(
            show("div{background-repeat:repeat-x}").seen(red).height,
            20.0,
            1.0
        ));
    }),
    ("css/gradients", |_| {
        let shot = boxes("#a{background:linear-gradient(to right,red,blue)}");
        assert!(red(shot.at(23.0, 40.0)) && blue(shot.at(117.0, 40.0)));
        let shot = boxes("#a{background:radial-gradient(circle,red,blue 40px)}");
        assert!(red(shot.at(70.0, 45.0)) && blue(shot.at(22.0, 22.0)));
    }),
    ("css/page-background", |_| {
        let shot = shot("body{background:red}", "<p>text</p>");
        assert!(red(shot.at(2.0, 2.0)) && red(shot.at(397.0, 697.0)));
    }),
    ("css/borders", |_| {
        let shot = boxes("#a{border:5px solid red;border-left:10px solid blue;border-bottom:none}");
        assert!(red(shot.at(80.0, 22.0)) && red(shot.at(132.0, 50.0)) && blue(shot.at(25.0, 50.0)));
        assert!(white(shot.at(80.0, 78.0)) && white(shot.at(80.0, 50.0)));
        for style in ["dashed", "dotted"] {
            let shot = boxes(&format!("#a{{border-top:4px {style} red}}"));
            let share = shot.share(area(20.0, 21.0, 100.0, 1.0), red);
            assert!(share > 0.25 && share < 0.85, "{style} fills {share}");
        }
        let shot = boxes("#a{border-top:9px double red}");
        assert!(red(shot.at(70.0, 21.0)) && white(shot.at(70.0, 24.0)) && red(shot.at(70.0, 27.0)));
    }),
    ("css/round-corners", |_| {
        let shot = boxes("#a{background:red;border-radius:25px}");
        assert!(white(shot.at(22.0, 22.0)) && red(shot.at(70.0, 22.0)) && red(shot.at(24.0, 45.0)));
    }),
    ("css/shadows", |_| {
        let shot = boxes("#a{background:blue;box-shadow:20px 10px 0 red}");
        assert!(red(shot.at(130.0, 60.0)) && blue(shot.at(70.0, 40.0)));
    }),
    ("css/text-shadows", |_| {
        let shot = shot("p{font-size:40px;text-shadow:3px 60px 0 red}", "<p>Text</p>");
        assert!(shot.count(shot.whole(), red) > 100);
    }),
    ("css/outlines", |_| {
        let shot = boxes("#a{margin:20px;outline:4px solid red}");
        assert!(red(shot.at(90.0, 38.0)) && white(shot.at(90.0, 42.0)));
    }),
    ("css/margins-and-padding", |_| {
        sees_box(
            "#a{background:red;margin:10px 0 0 30px;padding:5px}",
            50.0,
            30.0,
            110.0,
            60.0,
        );
        sees_box("#a{background:red;margin-left:auto}", 280.0, 20.0, 100.0, 50.0);
        sees_box("#a{background:red;margin:0 auto}", 150.0, 20.0, 100.0, 50.0);
        sees_box("#a{background:red;margin-left:-10px}", 10.0, 20.0, 100.0, 50.0);
        sees_box(
            "#a{background:red;box-sizing:border-box;padding:20px}",
            20.0,
            20.0,
            100.0,
            50.0,
        );
        let shot = boxes("#a{margin-bottom:30px}#b{margin-top:20px;background:red}");
        assert!(close(shot.seen(red).y, 100.0, 1.0), "margins don't collapse");
    }),
    ("css/sizes", |_| {
        sees_box("#a{background:red;max-width:60px}", 20.0, 20.0, 60.0, 50.0);
        sees_box(
            "#a{background:red;min-width:50%;min-height:80px}",
            20.0,
            20.0,
            180.0,
            80.0,
        );
        sees_box("#a{background:red;max-height:10px}", 20.0, 20.0, 100.0, 10.0);
        sees_box("#a{background:red;height:auto;aspect-ratio:2}", 20.0, 20.0, 100.0, 50.0);
        let width = shot("div{background:red;width:fit-content}", "<div>text</div>")
            .seen(red)
            .width;
        assert!(width < 60.0);
    }),
    ("css/overflow", |_| {
        let body = r#"<div id="o"><div id="i"></div></div>"#;
        let css = "#o{width:50px;height:50px}#i{max-width:none;width:150px;height:150px;background:red}";
        assert!(close(shot(css, body).seen(red).width, 150.0, 1.0));
        assert!(close(
            shot(&format!("{css}#o{{overflow:hidden}}"), body).seen(red).width,
            50.0,
            1.0
        ));
    }),
    ("css/float", |_| {
        let css = "div{float:left;width:100px;height:60px;background:red}";
        let view = Epub::styled(&format!("p{{margin:0}}{css}"), &format!("<div></div><p>{LOREM}</p>")).view();
        assert!(view.area("The quick").x > 119.0);
        assert!(close(view.area("bright.").x, 20.0, 300.0));
        let lines = view.paragraph("The quick", "bright.");
        assert!(lines[0].1.x > 119.0 && close(lines.last().unwrap().1.x, 20.0, 1.0));
        let right = shot(
            "div{float:right;width:100px;height:60px;background:red}",
            "<div></div><p>x</p>",
        );
        assert!(close(right.seen(red).right(), 380.0, 1.0));
    }),
    ("css/clear", |_| {
        let css = "div{float:left;width:100px;height:60px}p{margin:0}.c{clear:both}";
        let view = Epub::styled(css, r#"<div></div><p>beside</p><p class="c">below</p>"#).view();
        assert!(view.area("beside").y < 40.0 && close(view.area("below").y, 80.0, 3.0));
    }),
    ("css/drop-capitals", |_| {
        let css = "p{margin:0}.d{float:left;font-size:60px;line-height:50px;padding-right:4px}";
        let view = Epub::styled(css, &format!(r#"<p><span class="d">T</span>{}</p>"#, &LOREM[1..])).view();
        let lines = view.paragraph("he quick", "bright.");
        assert!(
            lines[0].1.x > 45.0 && lines[1].1.x > 45.0 && close(lines[3].1.x, 20.0, 1.0),
            "{lines:?}"
        );
    }),
    ("css/position", |_| {
        sees_box(
            "#a{background:red;position:relative;left:30px;top:10px}",
            50.0,
            30.0,
            100.0,
            50.0,
        );
        let css = "#o{position:relative;width:200px;height:200px}#i{position:absolute;right:0;bottom:0;width:20px;height:20px;background:red}";
        let found = shot(css, r#"<div id="o"><div id="i"></div></div>"#).seen(red);
        assert!(close(found.right(), 220.0, 1.0) && close(found.bottom(), 220.0, 1.0));
    }),
    ("css/stacking", |_| {
        let shot = boxes(
            "#a{background:red;position:relative;z-index:2}#b{background:blue;margin-top:-50px;position:relative;z-index:1}",
        );
        assert!(red(shot.at(70.0, 45.0)));
    }),
    ("css/display", |_| {
        let view = view(
            "span{display:block}div{display:inline}",
            "<p><span>a1</span><span>b2</span></p><div>c3</div><div>d4</div>",
        );
        assert!(view.area("b2").y > view.area("a1").y + 10.0);
        assert!(close(view.area("c3").y, view.area("d4").y, 1.0));
    }),
    ("css/inline-blocks", |_| {
        let view = view(
            "span{display:inline-block;width:100px}",
            "<p><span>a1</span><span>b2</span></p>",
        );
        assert!(close(view.area("b2").x - view.area("a1").x, 100.0, 1.0));
    }),
    ("css/inline-boxes", |_| {
        let view = view(
            "b{font-weight:normal;padding:0 20px;margin-left:10px;border-left:5px solid red}",
            "<p>one<b>two</b>three</p>",
        );
        assert!(
            close(word_gap(&view, "one", "two"), 35.0, 2.0),
            "{}",
            word_gap(&view, "one", "two")
        );
        assert!(close(word_gap(&view, "two", "three"), 20.0, 2.0));
        assert!(view.first().count(view.first().whole(), red) > 50);
        let kerned = Epub::styled("b{font-weight:normal;margin-right:-1px}", "<p><b>w</b>ord</p>").view();
        assert!(kerned.first().pixels == shot("p{margin:revert}", "<p>word</p>").pixels);
    }),
    ("css/tables", |_| {
        let css =
            "table{border-collapse:collapse;width:300px}td{border:2px solid red;padding:0}td:first-child{width:100px}";
        let view = view(
            css,
            "<table><tr><td>a1</td><td>b2</td></tr><tr><td>c3</td><td>d4</td></tr></table>",
        );
        assert!(
            close(view.area("b2").x - view.area("a1").x, 100.0, 3.0),
            "{:?}",
            view.area("b2")
        );
        let frame = view.first().seen(red);
        assert!(close(frame.width, 300.0, 3.0));
        let line = area(
            100.0,
            view.area("a1").bottom() - 2.0,
            1.0,
            view.area("c3").y - view.area("a1").bottom() + 4.0,
        );
        assert!(view.first().count(line, red) <= 3, "the borders aren't joined");
        let spaced = Epub::styled(
            "table{border-spacing:20px}td{padding:0}",
            "<table><tr><td>a1</td><td>b2</td></tr></table>",
        )
        .view();
        assert!(close(word_gap(&spaced, "a1", "b2"), 20.0, 2.0));
    }),
    ("css/table-parts", |_| {
        let css = ".t{display:table}.r{display:table-row}.c{display:table-cell;width:80px}";
        let view = view(
            css,
            r#"<div class="t"><div class="r"><div class="c">a1</div><div class="c">b2</div></div></div>"#,
        );
        assert!(close(view.area("a1").y, view.area("b2").y, 1.0) && view.area("b2").x > 90.0);
        let fixed = Epub::styled(
            "table{table-layout:fixed;width:200px;border-spacing:0}td{padding:0}",
            "<table><tr><td>a long text for a cell</td><td>b2</td></tr></table>",
        )
        .view();
        assert!(close(fixed.area("b2").x, 120.0, 2.0));
        let middle = Epub::styled(
            "td{height:100px;vertical-align:middle;padding:0}.b{vertical-align:bottom}table{border-spacing:0}",
            r#"<table><tr><td>a1</td><td class="b">b2</td></tr></table>"#,
        )
        .view();
        assert!(close(middle.area("a1").middle().1, 70.0, 3.0) && close(middle.area("b2").bottom(), 120.0, 3.0));
    }),
    ("css/list-markers", |_| {
        let list = "<ul><li>x</li></ul>";
        let marker = |css: &str| {
            let shot = shot(css, list);
            shot.count(area(0.0, 0.0, 58.0, 100.0), |c| !white(c))
        };
        assert_eq!(marker("ul{list-style-type:none}"), 0);
        assert_eq!(marker("ul{list-style:none}"), 0);
        for kind in [
            "circle",
            "square",
            "decimal",
            "lower-alpha",
            "upper-alpha",
            "lower-greek",
            "decimal-leading-zero",
        ] {
            assert!(
                marker(&format!("ul{{list-style-type:{kind}}}")) > 5,
                "{kind} isn't shown"
            );
            differs(&format!("ul{{list-style-type:{kind}}}"), list);
        }
        let inside = view("ul{list-style-position:inside}", list);
        assert!(inside.area("x").x > 62.0, "the marker isn't inside");
        differs("ul{list-style-type:'→ '}", list);
    }),
    ("css/list-pictures", |_| {
        let view = Epub::styled("ul{list-style-image:url(p.png)}", "<ul><li>x</li></ul>")
            .resource("p.png", "image/png", picture(10, 10, [255, 0, 0]))
            .view();
        assert!(close(view.first().seen(red).width, 10.0, 1.0));
    }),
    ("css/counters", |_| {
        looks_like(
            "body{counter-reset:c 4}p{counter-increment:c}p::before{content:counter(c,upper-alpha) '. '}",
            "<p>one</p><p>two</p>",
            "",
            "<p>E. one</p><p>F. two</p>",
        );
        looks_like(
            "div{counter-reset:i}p{counter-increment:i}p::before{content:counters(i,'.') ' '}",
            "<div><p>a</p><section><div><p>b</p><p>c</p></div></section><p>d</p></div>",
            "",
            "<div><p>1 a</p><div><p>1.1 b</p><p>1.2 c</p></div><p>2 d</p></div>",
        );
    }),
    ("css/generated-content", |_| {
        let text = "“one” [x]";
        looks_like(
            "p::before{content:'\\201c'}p::after{content:'\\201d' ' [' attr(title) ']'}",
            r#"<p title="x">one</p>"#,
            "",
            &format!("<p>{text}</p>"),
        );
        let shot = shot(
            "p::before{content:'';display:block;width:50px;height:20px;background:red}",
            "<p>x</p>",
        );
        assert_eq!(shot.seen(red).width, 50.0);
        differs("p:before{content:'x'}", "<p>one</p>");
    }),
    ("css/generated-pictures", |_| {
        let view = Epub::styled("p::before{content:url(p.png)}", "<p>x</p>")
            .resource("p.png", "image/png", picture(30, 10, [255, 0, 0]))
            .view();
        assert_eq!(view.first().seen(red).width, 30.0);
    }),
    ("css/quotes", |_| {
        looks_like(
            "q{quotes:'«' '»'}q::before{content:open-quote}q::after{content:close-quote}",
            "<p><q>one</q></p>",
            "",
            "<p>«one»</p>",
        );
    }),
    ("css/font-size", |_| {
        let width = |css: &str| view(css, "<p>measured words</p>").area("measured words").width;
        let normal = width("");
        for (size, factor) in [
            ("32px", 2.0),
            ("2em", 2.0),
            ("200%", 2.0),
            ("24pt", 2.0),
            ("2rem", 2.0),
            ("medium", 1.0),
        ] {
            let factor = width(&format!("p{{font-size:{size}}}")) / normal / factor;
            assert!(close(factor, 1.0, 0.03), "{size} is wrong by {factor}");
        }
        let sizes = ["xx-small", "small", "large", "xx-large"].map(|s| width(&format!("p{{font-size:{s}}}")));
        assert!(sizes.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(width("body{font-size:20px}p{font-size:smaller}") < width("body{font-size:20px}"));
    }),
    ("css/font-weight-and-style", |_| {
        let body = "<p style=\"font-size:30px\">words</p>";
        for css in [
            "p{font-weight:bold}",
            "p{font-weight:700}",
            "p{font-style:italic}",
            "p{font-style:oblique}",
            "p{font:italic bold 30px serif}",
        ] {
            differs(css, body);
        }
        let normal = shot("b{font-weight:normal}", "<p><b>words</b></p>");
        assert!(normal.pixels == shot("", "<p>words</p>").pixels);
    }),
    ("css/font-families", |_| {
        let width = |css: &str, text: &str| view(css, &format!("<p>{text}</p>")).area(text).width;
        assert!(close(
            width("p{font-family:monospace}", "iiii"),
            width("p{font-family:monospace}", "mmmm"),
            0.5
        ));
        differs("p{font-family:sans-serif}", "<p>Illegal</p>");
        let unknown = shot("p{font-family:'No Such Font',serif}", "<p>words</p>");
        assert!(unknown.pixels == shot("", "<p>words</p>").pixels);
    }),
    ("css/font-face-ranges", |_| {
        let files = w3c_files("cnt-css-fonts_tt");
        let (_, font) = files
            .into_iter()
            .find(|(name, _)| name.ends_with("Lobster.ttf"))
            .unwrap();
        let width = |css: &str, text: &str| {
            let css = format!("@font-face{{font-family:x;src:url(f.ttf);{css}}}p{{font:30px x,serif}}");
            let book = Epub::styled(&css, &format!("<p>{text}</p>")).resource("f.ttf", "font/ttf", font.clone());
            book.view().area(text).width
        };
        assert!(width("", "words") != width("unicode-range:U+61", "words"));
        assert!(width("", "aaa") == width("unicode-range:U+61", "aaa"));
    }),
    ("css/small-capitals", |_| {
        let height = |css: &str, text: &str| {
            let css = format!("p{{font-size:40px;{css}}}");
            view(&css, &format!("<p>{text}</p>")).glyphs(text).height
        };
        let small = height("font-variant:small-caps", "l");
        assert!(small < height("", "L") - 2.0, "“l” isn't a small capital");
        assert!(close(height("font-variant:small-caps", "L"), height("", "L"), 1.0));
    }),
    ("css/font-features", |_| {
        let files = w3c_files("cnt-css-fonts_tt");
        let (_, font) = files
            .into_iter()
            .find(|(name, _)| name.ends_with("Lobster.ttf"))
            .unwrap();
        let shot = |css: &str| {
            let css = format!("@font-face{{font-family:x;src:url(f.ttf)}}p{{font:40px x;{css}}}");
            Epub::styled(&css, "<p>fi ffi Th of the</p>")
                .resource("f.ttf", "font/ttf", font.clone())
                .view()
                .first()
        };
        assert!(shot("").pixels != shot("font-variant-ligatures:none").pixels);
        assert!(shot("").pixels != shot("font-feature-settings:'liga' 0,'clig' 0,'calt' 0").pixels);
    }),
    ("css/letter-and-word-spacing", |_| {
        let width = |css: &str| view(css, "<p>two words</p>").area("two words").width;
        let normal = width("");
        assert!(close(width("p{letter-spacing:3px}"), normal + 27.0, 4.0));
        assert!(close(width("p{word-spacing:20px}"), normal + 20.0, 1.0));
    }),
    ("css/line-height", |_| {
        let step = |css: &str| {
            let view = view(css, "<p>one<br/>two</p>");
            view.area("two").y - view.area("one").y
        };
        for (value, expected) in [("40px", 40.0), ("2", 32.0), ("200%", 32.0), ("2em", 32.0)] {
            assert!(
                close(step(&format!("p{{line-height:{value}}}")), expected, 1.0),
                "{value}"
            );
        }
    }),
    ("css/text-indent", |_| {
        for (css, first) in [
            ("text-indent:50px", 70.0),
            ("text-indent:10%", 56.0),
            ("text-indent:2em", 52.0),
        ] {
            let lines = view(&format!("p{{{css}}}"), &format!("<p>{LOREM}</p>")).paragraph("The quick", "bright.");
            assert!(
                close(lines[0].1.x, first, 1.0) && close(lines[1].1.x, 20.0, 1.0),
                "{css}"
            );
        }
    }),
    ("css/hanging-indent", |_| {
        let css = "p{text-indent:-30px;padding-left:30px}";
        let lines = view(css, &format!("<p>{LOREM}</p>")).paragraph("The quick", "bright.");
        assert!(
            close(lines[0].1.x, 20.0, 1.0) && close(lines[1].1.x, 50.0, 1.0),
            "{lines:?}"
        );
    }),
    ("css/text-align", |_| {
        let at = |css: &str| view(css, "<p>word</p>").area("word");
        assert!(close(at("p{text-align:center}").middle().0, 200.0, 1.0));
        assert!(close(at("p{text-align:right}").right(), 380.0, 1.0));
        assert!(close(at("p{text-align:end}").right(), 380.0, 1.0));
        assert!(close(at("p{text-align:start}").x, 20.0, 1.0));
        let rights = |css: &str| -> Vec<f32> {
            let lines = view(css, &format!("<p>{LOREM}</p>")).paragraph("The quick", "bright.");
            lines.iter().map(|(_, line)| line.right()).collect()
        };
        let justified = rights("p{text-align:justify}");
        assert!(
            justified[..justified.len() - 1]
                .iter()
                .all(|right| close(*right, 380.0, 2.0))
        );
        let ragged = rights("p{text-align:left}");
        assert!(ragged[..ragged.len() - 1].iter().any(|right| *right < 375.0));
    }),
    ("css/vertical-align", |_| {
        let view = view(
            ".s{vertical-align:super}.b{vertical-align:sub}.l{vertical-align:10px}p{line-height:60px}",
            r#"<p>base <span class="s">high</span> <span class="b">deep</span> <span class="l">lift</span></p>"#,
        );
        let at = |text: &str| view.glyphs(text);
        assert!(at("lift").bottom() < at("base").bottom() - 8.0);
        assert!(at("high").y < at("lift").y + 8.0 && at("deep").bottom() > at("base").bottom() + 1.0);
        let picture = Epub::styled("img{vertical-align:middle}", "<p>x <img src=\"p.png\" alt=\"\"/></p>")
            .resource("p.png", "image/png", picture(40, 40, [255, 0, 0]))
            .view();
        let middle = picture.first().seen(red).middle().1;
        assert!(close(middle, picture.glyphs("x").middle().1, 4.0), "{middle}");
        let raised = |density: f32, lift: &str| {
            let book = Epub::styled(
                &format!("i{{display:inline-block;vertical-align:{lift};color:red}}"),
                "<p>base <i>lift</i></p>",
            );
            let view = book.view();
            view.reader.set_screen(shelfmark_reader::Screen {
                width: 400,
                height: 700,
                density,
            });
            view.area("lift").y - view.area("base").y
        };
        assert!(close(raised(2.0, "-10px") - raised(2.0, "0"), 20.0, 1.0));
        assert!(close(raised(1.0, "-10px") - raised(1.0, "0"), 10.0, 1.0));
    }),
    ("css/text-decoration", |_| {
        let ink = |css: &str| {
            let view = view(&format!("p{{font-size:40px}}{css}"), "<p>xxxx</p>");
            let word = view.area("xxxx");
            view.first()
                .bounds_in(area(word.x, word.y - 10.0, word.width, word.height + 20.0), |c| {
                    !white(c)
                })
                .unwrap()
        };
        let plain = ink("");
        assert!(ink("p{text-decoration:underline}").bottom() > plain.bottom() + 1.0);
        assert!(ink("p{text-decoration:overline}").y < plain.y - 1.0);
        differs("p{text-decoration:line-through}", "<p>xxxx</p>");
        let line = shot("p{text-decoration:underline red 4px;font-size:40px}", "<p>xx</p>").seen(red);
        assert!(close(line.height, 4.0, 1.0));
        let wavy = |style: &str| ink(&format!("p{{text-decoration:underline {style} 2px}}")).height;
        assert!(wavy("wavy") > wavy("solid") && wavy("double") > wavy("solid"));
        let link = shot("a{text-decoration:none}", "<p><a href=\"#x\">xx</a></p>");
        assert!(link.count(link.whole(), |c| !white(c)) > 5);
    }),
    ("css/text-transform", |_| {
        looks_like(
            "p{text-transform:uppercase}",
            "<p>straße mit</p>",
            "",
            "<p>STRASSE MIT</p>",
        );
        looks_like("p{text-transform:lowercase}", "<p>ABC Def</p>", "", "<p>abc def</p>");
        looks_like("p{text-transform:capitalize}", "<p>one two</p>", "", "<p>One Two</p>");
    }),
    ("css/white-space", |_| {
        let view = view(
            ".n{white-space:nowrap}.p{white-space:pre-wrap}.l{white-space:pre-line}",
            &format!("<p class=\"n\">{LOREM}</p><p class=\"p\">a1   b2\nc3</p><p class=\"l\">d4   e5\nf6</p>"),
        );
        assert_eq!(view.paragraph("The quick", "bright.").len(), 1);
        assert!(view.area("c3").y > view.area("b2").y && word_gap(&view, "a1", "b2") > 12.0);
        assert!(view.area("f6").y > view.area("e5").y && word_gap(&view, "d4", "e5") < 8.0);
    }),
    ("css/long-words", |_| {
        let long = "x".repeat(80);
        for css in [
            "p{overflow-wrap:break-word}",
            "p{word-wrap:break-word}",
            "p{word-break:break-all}",
            "",
        ] {
            let lines = view(css, &format!("<p>{long}</p>")).found(&long).remove(0).1;
            assert!(
                lines.len() > 1 && lines.iter().all(|line| line.right() <= 381.0),
                "{css}"
            );
        }
    }),
    ("css/hyphens", |_| {
        let text = "considerably international understanding responsibilities characteristically";
        let broken = |css: &str| {
            let css = format!("p{{width:90px;text-align:left;{css}}}");
            !view(&css, &format!("<p>{text}</p>"))
                .broken("considerably", "characteristically")
                .is_empty()
        };
        assert!(broken("hyphens:auto") && !broken("hyphens:none;width:200px"));
        assert!(!broken("hyphens:manual;width:200px"));
    }),
    ("css/hyphens-without-language", |_| {
        let german = "Die außergewöhnliche Wissenschaftlerin beschäftigte sich mit verschiedenen \
            Naturerscheinungen und veröffentlichte regelmäßig umfangreiche Untersuchungen über \
            Gletscherbewegungen, Wetterbeobachtungen und Landschaftsveränderungen.";
        let english = "The extraordinary investigation of considerably different circumstances \
            demonstrated that international understanding requires characteristically patient \
            conversations between responsible representatives.";
        let parts = |language: &str, text: &str| {
            let chapter = page("<style>p{width:150px}</style>", &format!("<p>{text}</p>"));
            let chapter = chapter.replace(" lang=\"en\"", language);
            let view = Epub::new().chapter("a", &chapter).view();
            let (first, last) = text.split_once(' ').unwrap();
            view.broken(first, last.rsplit(' ').next().unwrap())
        };
        for text in [german, english] {
            let right = if text == german { " lang=\"de\"" } else { " lang=\"en\"" };
            let expected = parts(right, text);
            assert!(expected.len() > 2, "{expected:?}");
            assert_eq!(parts("", text), expected);
            let wrong = if text == german { " lang=\"en\"" } else { " lang=\"de\"" };
            assert_eq!(parts(wrong, text), expected);
        }
    }),
    ("css/even-spaces", |_| {
        let text = "In another moment down went Alice after it, never once considering how in the \
            world she was to get out again. The hole went straight on like a tunnel for some way, \
            and then dipped suddenly down, so suddenly that she had not a moment to think about \
            stopping herself before she found herself falling down a very deep well.";
        for width in [240, 280, 320, 360] {
            let spaces = |css: &str| {
                let css = format!("p{{width:{width}px;{css}}}");
                view(&css, &format!("<p>{text}</p>")).spaces("In another", "deep well.")
            };
            let (even, ragged) = (spaces("text-align:justify"), spaces("text-align:left"));
            let normal = ragged[0][0];
            assert_eq!(even.len(), ragged.len());
            let (last, lines) = even.split_last().unwrap();
            assert!(last.iter().all(|space| close(*space, normal, 0.5)), "{last:?} {normal}");
            for line in lines {
                assert!(line.iter().all(|space| close(*space, line[0], 0.5)), "{line:?}");
                assert!(
                    line[0] > normal * 0.8 && line[0] < normal * 3.2,
                    "{width}: {} {normal}",
                    line[0]
                );
            }
        }
    }),
    ("css/even-spaces-around-boxes", |_| {
        let words = "one two three four five six seven eight nine ten eleven twelve ";
        let body = format!(
            r#"<p>{words}{words}before <span class="b">box</span> after {words}{words}</p>
            <p><img class="f" src="a.png"/>{words}{words}{words}{words}</p>"#
        );
        for width in [200, 230, 260, 290, 320] {
            let css = format!("p{{width:{width}px}}.b{{display:inline-block}}.f{{float:left;width:60px;height:60px}}");
            let epub = Epub::styled(&css, &body).resource("a.png", "image/png", picture(60, 60, [255, 0, 0]));
            let view = epub.view();
            let (before, inside, after) = (view.area("before"), view.area("box"), view.area("after"));
            let gap = |a: Area, b: Area| b.x - a.right();
            let mut gaps = Vec::new();
            if close(before.y, inside.y, 3.0) {
                gaps.push(gap(before, inside));
            }
            if close(inside.y, after.y, 3.0) {
                gaps.push(gap(inside, after));
            }
            assert!(gaps.iter().all(|gap| (3.0..16.0).contains(gap)), "{width}: {gaps:?}");
            let lines = view.paragraph("one", "twelve");
            assert!(
                lines
                    .iter()
                    .all(|(_, line)| line.x > 19.0 && line.right() < 24.0 + width as f32)
            );
            let red = view.first().bounds(|[r, g, _, _]| r > 200 && g < 50).unwrap();
            let last = view.found("one").pop().unwrap();
            assert!(last.1[0].x >= red.right() - 1.0 || last.1[0].y >= red.bottom() - 1.0);
        }
    }),
    ("css/tabs", |_| {
        let gap = |css: &str| {
            let view = view(&format!("pre{{{css}}}"), "<pre>a1\tb2</pre>");
            view.area("b2").x - view.area("a1").x
        };
        assert!(gap("tab-size:8") > gap("tab-size:4") + 10.0);
    }),
    ("css/direction", |_| {
        let view = view(
            ".r{direction:rtl}.l{unicode-bidi:isolate}",
            r#"<p class="r">word!</p><ul class="r"><li>item</li></ul>"#,
        );
        assert!(close(view.area("word").right(), 380.0, 1.0) && view.area("!").x < view.area("word").x);
        assert!(close(view.area("item").right(), 340.0, 2.0));
    }),
    ("css/direction-override", |_| {
        let view = view("p{unicode-bidi:bidi-override;direction:rtl}", "<p>abc</p>");
        assert!(view.area("a").x > view.area("c").x);
    }),
    ("css/vertical-writing", |_| {
        let view = view(
            "body{writing-mode:vertical-rl}",
            "<p>日本語の文章です</p><p>次の段落</p>",
        );
        let (first, second) = (view.area("日"), view.area("次"));
        assert!(first.x > second.x && view.area("本").y > first.y);
        assert!(close(first.width, first.height * 1.45, 1.0) && close(first.y, 20.0, 1.0));
    }),
    ("css/vertical-mixed", |_| {
        let view = view(
            ".v{writing-mode:vertical-rl;height:200px}",
            r#"<p>one two</p><div class="v">日本語</div>"#,
        );
        assert!(close(view.area("one").y, view.area("two").y, 1.0));
        assert!(view.area("本").y > view.area("日").y);
    }),
    ("css/vertical-boxes", |_| {
        for mode in ["vertical-rl", "vertical-lr"] {
            let css = format!(
                "html{{-epub-writing-mode:{mode}}}p{{margin:0}}.b{{margin:0 30px 0 10px;padding-top:50px}}\
                 div{{border:solid;border-width:2px 4px 6px 8px;border-color:red #0f0 blue #ff0;\
                 width:60px;height:200px;box-sizing:border-box}}"
            );
            let view = view(&css, r#"<p>one</p><div></div><p class="b">two</p><p>three</p>"#);
            let shot = view.first();
            let (left, right) = (
                shot.seen(|c| c == [255, 255, 0, 255]),
                shot.seen(|c| c == [0, 255, 0, 255]),
            );
            assert!(close(right.right() - left.x, 60.0, 1.0));
            assert!(close(left.width, 8.0, 1.0) && close(right.width, 4.0, 1.0));
            let (top, bottom) = (shot.seen(red), shot.seen(blue));
            assert!(close(top.y, 20.0, 1.0) && close(bottom.bottom(), 220.0, 1.0));
            assert!(close(top.height, 2.0, 1.0) && close(bottom.height, 6.0, 1.0));
            let [one, two, three] = ["one", "two", "three"].map(|text| view.area(text));
            let is_left = mode == "vertical-lr";
            let gaps = match is_left {
                true => (two.x - one.right(), three.x - two.right()),
                false => (one.x - two.right(), two.x - three.right()),
            };
            assert!(
                close(gaps.0, if is_left { 70.0 } else { 90.0 }, 1.0),
                "{mode}: {gaps:?}"
            );
            assert!(
                close(gaps.1, if is_left { 30.0 } else { 10.0 }, 1.0),
                "{mode}: {gaps:?}"
            );
            assert!(close(two.y, 70.0, 1.0));
        }
    }),
    ("css/vertical-shadows", |_| {
        for mode in ["vertical-rl", "vertical-lr"] {
            let css = format!(
                "html{{writing-mode:{mode}}}div{{margin:30px;width:60px;height:100px;background:#0f0;box-shadow:20px 10px 0 red}}"
            );
            let shot = view(&css, "<div></div>").first();
            let (box_, shadow) = (shot.seen(|c| c == [0, 255, 0, 255]), shot.seen(red));
            assert!(close(shadow.right() - box_.right(), 20.0, 1.0));
            assert!(close(shadow.bottom() - box_.bottom(), 10.0, 1.0));
            assert!(shadow.x > box_.x && shadow.y > box_.y);
        }
    }),
    ("css/vertical-places", |_| {
        for mode in ["vertical-rl", "vertical-lr"] {
            let paragraphs: String = (0..40).map(|n| format!("<p>row{n} 山川 more words</p>")).collect();
            let body = format!(r#"<p>日本語 <a href="http://x.y/">link</a></p>{paragraphs}"#);
            let view = view(&format!("html{{writing-mode:{mode}}}"), &body);
            let link = view.area("link");
            assert!(link.height > link.width && link.y > view.area("語").bottom());
            let page = view.page(0);
            assert_eq!(view.reader.links(page).unwrap(), [link]);
            let (x, y) = link.middle();
            assert!(matches!(view.reader.hit(page, x, y).unwrap(), Some(Hit::Link { .. })));
            let inside = |area: Area| {
                (19.0..=381.0).contains(&area.x) && area.right() <= 381.0 && area.y >= 19.0 && area.bottom() <= 681.0
            };
            for n in [0, 9, 25, 39] {
                let (page, area) = view.place(&format!("row{n} "));
                assert!(inside(area), "{mode}: {area:?}");
                let range = view.reader.search(0, &format!("row{n} ")).unwrap()[0].range.clone();
                let near = view.reader.offset_near(page, area.middle().0, area.y + 2.0).unwrap();
                assert_eq!(near, Some(range.start), "{mode}: row{n}");
                let marks = [Mark {
                    section: 0,
                    range,
                    color: 0xffff00,
                }];
                let pixels = view.reader.render(page, &marks).unwrap();
                let at = (area.y as usize + 1) * 400 + area.x as usize + 1;
                assert_eq!(pixels[at * 4..at * 4 + 3], [255, 255, 0]);
            }
            assert!(view.pages().len() > 1);
        }
    }),
    ("css/vertical-pictures", |_| {
        let halves = |size: (u32, u32)| {
            let picture = image::RgbImage::from_fn(size.0, size.1, |_, y| {
                image::Rgb(if y < size.1 / 2 { [255, 0, 0] } else { [0, 0, 255] })
            });
            let mut png = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
            png.into_inner()
        };
        let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 60"><rect width="30" height="30" fill="#f00"/><rect y="30" width="30" height="30" fill="#00f"/></svg>"##;
        let size = r#"width="60" height="120""#;
        for mode in ["vertical-rl", "vertical-lr"] {
            for body in [
                format!(r#"<img src="p.png" alt="" {size}/>"#),
                r#"<img src="p.png" alt="" style="width:60px"/>"#.to_string(),
                format!(r#"<img src="p.svg" alt="" {size}/>"#),
                drawing.replace("<svg", &format!("<svg {size}")),
                r#"<div style="background:url(p.png);width:60px;height:120px"></div>"#.to_string(),
            ] {
                let png = halves(if body.contains("div") { (60, 120) } else { (30, 60) });
                let view = Epub::styled(&format!("html{{writing-mode:{mode}}}"), &body)
                    .resource("p.png", "image/png", png)
                    .resource("p.svg", "image/svg+xml", drawing)
                    .view();
                let shot = view.first();
                let (top, bottom) = (shot.seen(red), shot.seen(blue));
                assert!(
                    close(top.width, 60.0, 1.0) && close(top.height, 60.0, 1.0),
                    "{mode} {body}: {top:?}"
                );
                assert!(
                    close(top.x, bottom.x, 1.0) && close(top.bottom(), bottom.y, 1.0),
                    "{mode} {body}"
                );
            }
        }
    }),
    ("css/columns", |_| {
        let view = view(
            "div{columns:2;column-gap:20px}p{margin:0}",
            "<div><p>a1</p><p>b2</p><p>c3</p><p>d4</p></div>",
        );
        assert!(close(view.area("a1").x, 20.0, 1.0) && close(view.area("d4").x, 210.0, 2.0));
        assert!(close(view.area("a1").y, view.area("c3").y, 1.0));
    }),
    ("css/flexible-boxes", |_| {
        let css = ".f{display:flex;justify-content:space-between;align-items:center}.b{height:100px;width:50px}.g{display:flex}.g>*{flex:1}.c{display:flex;flex-direction:column}.c :first-child{order:2}";
        let body = r#"<div class="f"><div>a1</div><div class="b"></div><div>b2</div></div><div class="g"><div>c3</div><div>d4</div></div><div class="c"><div>e5</div><div>f6</div></div>"#;
        let view = view(css, body);
        assert!(close(view.area("a1").middle().1, 70.0, 2.0) && close(view.area("b2").right(), 380.0, 1.0));
        assert!(close(view.area("d4").x, 200.0, 1.0));
        assert!(view.area("e5").y > view.area("f6").y);
    }),
    ("css/grids", |_| {
        let view = view(
            "div{display:grid;grid-template-columns:100px 1fr;gap:10px}p{margin:0}",
            "<div><p>a1</p><p>b2</p><p>c3</p><p>d4</p></div>",
        );
        assert!(close(view.area("b2").x, 130.0, 1.0) && close(view.area("d4").x, 130.0, 1.0));
        assert!(view.area("c3").y > view.area("a1").y);
    }),
    ("css/transforms", |_| {
        sees_box(
            "#a{background:red;transform:translate(30px,10px)}",
            50.0,
            30.0,
            100.0,
            50.0,
        );
        sees_box("#a{background:red;transform:scale(.5)}", 45.0, 32.0, 50.0, 25.0);
        let turned = boxes("#a{background:red;margin:50px;transform:rotate(90deg)}").seen(red);
        let view = Epub::styled(
            "p{position:absolute;margin:0;left:50px;top:60px;font-size:100px;color:red;transform:scale(.2);transform-origin:0 0}",
            "<p>Needle</p>",
        )
        .view();
        let (found, seen) = (view.area("Needle"), view.first().seen(red));
        assert!(
            close(found.x, seen.x, 2.0) && close(found.width, seen.width, 4.0),
            "{found:?} {seen:?}"
        );
        let near = view
            .reader
            .offset_near(view.page(0), found.right() - 2.0, found.middle().1);
        assert!(near.unwrap().is_some_and(|offset| offset > 3));
        assert!(close(turned.width, 50.0, 2.0) && close(turned.height, 100.0, 2.0));
    }),
    ("css/clip-paths", |_| {
        let shot = boxes("#a{background:red;clip-path:circle(20px at 50px 25px)}");
        assert!(close(shot.seen(red).width, 40.0, 2.0));
    }),
    ("css/filters", |_| {
        let shot = boxes("#a{background:red;filter:grayscale(1)}");
        assert_eq!(shot.count(shot.whole(), red), 0);
        assert!(shot.count(shot.whole(), |c| !white(c)) > 4000);
    }),
    ("css/object-fit", |_| {
        let show = |fit: &str| {
            Epub::styled(
                &format!("img{{width:100px;height:100px;object-fit:{fit}}}"),
                "<p><img src=\"p.png\" alt=\"\"/></p>",
            )
            .resource("p.png", "image/png", picture(40, 20, [255, 0, 0]))
            .view()
            .first()
            .seen(red)
        };
        assert!(close(show("contain").height, 50.0, 1.0) && close(show("fill").height, 100.0, 1.0));
        assert!(close(show("none").height, 20.0, 1.0));
    }),
    ("css/first-letter", |_| {
        let view = view("p::first-letter{color:red;font-size:40px}", "<p>Word</p>");
        let shot = view.first();
        assert!(shot.count(shot.whole(), red) > 50);
        assert!(!red(view.color("ord")));
    }),
    ("css/first-line", |_| {
        let view = view("p::first-line{color:red}", &format!("<p>{LOREM}</p>"));
        assert!(red(view.color("The quick")) && !red(view.color("bright.")));
        let css = "p{text-align:left}p::first-line{font-variant:small-caps;letter-spacing:4px}";
        let lines = Epub::styled(css, &format!("<p>{LOREM}</p>"))
            .view()
            .paragraph("The quick", "bright.");
        assert!(lines.len() > 3 && lines[1].1.width > 250.0, "{lines:?}");
    }),
    ("css/page-breaks", |_| {
        for css in [
            "break-before:page",
            "page-break-before:always",
            "break-before:always",
            "-webkit-column-break-before:always",
        ] {
            let view = view(&format!(".b{{{css}}}"), r#"<p>one</p><p class="b">two</p>"#);
            assert_eq!(page_of(&view, "two"), 1, "{css}");
        }
        for css in ["break-after:page", "page-break-after:always"] {
            let view = view(&format!(".b{{{css}}}"), r#"<p class="b">one</p><p>two</p>"#);
            assert_eq!(page_of(&view, "two"), 1, "{css}");
        }
    }),
    ("css/pages-without-breaks", |_| {
        let filler = "<div style=\"height:600px\">filler</div>";
        let list = "<p>first</p><p>second</p><p>third</p><p>fourth</p>";
        for css in ["break-inside:avoid", "page-break-inside:avoid"] {
            let view = view(
                &format!(".b{{{css}}}"),
                &format!("{filler}<div class=\"b\">{list}</div>"),
            );
            assert_eq!((page_of(&view, "first"), page_of(&view, "fourth")), (1, 1), "{css}");
        }
        for css in ["break-after:avoid", "page-break-after:avoid"] {
            let css = format!(".b{{{css};margin:0}}p{{margin:0}}.t{{break-inside:avoid;height:60px}}");
            let view = view(
                &css,
                &format!("{filler}<p class=\"b\">title</p><p class=\"t\">text</p>"),
            );
            assert_eq!(page_of(&view, "title"), 1, "{css}");
        }
    }),
    ("css/orphans-and-widows", |_| {
        let lines = |height: u32, css: &str| {
            let css = format!("p{{margin:0;line-height:20px;{css}}}");
            let text: String = (0..6).map(|n| format!("line{n}<br/>")).collect();
            let view = view(
                &css,
                &format!("<div style=\"height:{height}px\">filler</div><p>{text}end</p>"),
            );
            (0..6).filter(|n| page_of(&view, &format!("line{n}")) == 0).count()
        };
        assert_eq!(lines(580, "orphans:1;widows:1"), 4);
        assert_eq!(lines(580, "orphans:5;widows:1"), 0);
        assert_eq!(lines(580, "orphans:1;widows:5"), 2);
    }),
    ("css/cut-boxes", |_| {
        let css = "p{margin:0;line-height:20px}.b{border:4px solid red}";
        let text: String = (0..50).map(|n| format!("line{n}<br/>")).collect();
        let view = view(css, &format!("<p class=\"b\">{text}</p>"));
        let pages = view.pages();
        assert!(pages.len() >= 2);
        for page in pages {
            let shot = view.shot(page);
            assert!(
                shot.count(area(20.0, 100.0, 4.0, 100.0), red) > 300,
                "no border on page {}",
                page.index
            );
        }
    }),
    ("css/repeated-table-heads", |_| {
        let rows: String = (0..60).map(|n| format!("<tr><td>row{n}</td></tr>")).collect();
        let css = "th{background:red}";
        let view = view(
            css,
            &format!("<table><thead><tr><th>Head</th></tr></thead><tbody>{rows}</tbody></table>"),
        );
        let pages = view.pages();
        assert!(pages.len() > 1);
        assert!(view.shot(pages[1]).bounds(red).is_some(), "the head isn't repeated");
    }),
    ("css/ruby", |_| {
        let view = view("ruby{ruby-position:under}", "<p>x <ruby>漢<rt>kan</rt></ruby></p>");
        assert!(view.area("kan").y > view.area("漢").y);
    }),
    ("css/dark-mode", |_| {
        let theme = Theme {
            background: 0x101010,
            text: 0xe0e0e0,
            link: 0x80b0ff,
            book_colors: true,
        };
        let settings = Settings { theme, ..settings() };
        let view = with(
            settings,
            "@media (prefers-color-scheme:dark){p{color:red}}",
            "<p>target</p>",
        );
        assert!(red(view.color("target")));
    }),
    ("css/animations-rest", |_| {
        let shot = boxes("@keyframes k{from{width:0}to{width:300px}}#a{background:red;transition:all 1s}");
        assert_eq!(shot.seen(red).width, 100.0);
    }),
    ("css/shapes", |_| {
        let png = {
            let mut picture = image::RgbaImage::new(50, 100);
            for (x, y, pixel) in picture.enumerate_pixels_mut() {
                *pixel = image::Rgba([255, 0, 0, if x * 2 + y < 100 { 255 } else { 0 }]);
            }
            let mut bytes = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            bytes.into_inner()
        };
        let lines = |shape: &str| -> Vec<shelfmark_reader::Area> {
            let css = format!("img{{float:left;width:100px;height:200px;{shape}}}p{{margin:0;text-align:left}}");
            let view = Epub::styled(&css, &format!(r#"<img src="p.png" alt=""/><p>{LOREM} {LOREM}</p>"#))
                .resource("p.png", "image/png", png.clone())
                .view();
            view.paragraph("The quick", "bright.")
                .into_iter()
                .map(|(_, area)| area)
                .collect()
        };
        assert!(close(lines("")[4].x, lines("")[0].x, 1.0));
        for shape in [
            "shape-outside:polygon(0 0,100% 0,0 100%)",
            "shape-outside:path('M0 0H100L0 200Z')",
            "shape-outside:url(p.png)",
            "-webkit-shape-outside:url(p.png);shape-image-threshold:50%",
        ] {
            let lines = lines(shape);
            assert!(lines[4].x < lines[0].x - 20.0, "{shape}: {lines:?}");
            assert!(close(lines[0].x, 120.0, 12.0), "{shape}: {lines:?}");
        }
        let inset = lines("shape-outside:inset(0 60px 0 0)");
        assert!(close(inset[0].x, 60.0, 2.0), "{inset:?}");
        let wider = lines("shape-outside:inset(0 60px 0 0);shape-margin:20px");
        assert!(close(wider[0].x, 80.0, 2.0), "{wider:?}");
        for shape in [
            "circle(50px at 50px 100px)",
            "ellipse(50% 25%)",
            "border-box;border-radius:50%",
        ] {
            let lines = lines(&format!("shape-outside:{shape}"));
            assert!(lines[3].x > lines[0].x + 15.0, "{shape}: {lines:?}");
        }
        let right = lines("float:right;shape-outside:polygon(100% 0,100% 50%,0 50%)");
        assert!(
            right.windows(2).any(|pair| pair[0].right() > pair[1].right() + 15.0),
            "{right:?}"
        );
    }),
    ("css/blending", |_| {
        let shot = boxes("#a{background:#ff0}#b{background:#0ff;margin-top:-50px;mix-blend-mode:multiply}");
        assert_eq!(shot.at(70.0, 45.0), [0, 255, 0, 255]);
    }),
    ("reader/font-size", |_| {
        let width = |size: f32, css: &str| {
            let settings = Settings {
                font_size: size,
                ..settings()
            };
            with(settings, css, "<p>measured words</p>")
                .area("measured words")
                .width
        };
        for css in ["", "p{font-size:12px}", "body{font-size:.8em}"] {
            assert!(close(width(32.0, css) / width(16.0, css), 2.0, 0.05), "{css}");
        }
    }),
    ("reader/line-height", |_| {
        let settings = Settings {
            line_height: Some(3.0),
            ..settings()
        };
        let view = with(settings, "p{line-height:1}", "<p>one<br/>two</p>");
        assert!(close(view.area("two").y - view.area("one").y, 48.0, 1.0));
    }),
    ("reader/font-family", |_| {
        let settings = Settings {
            font_family: Some("monospace".into()),
            ..settings()
        };
        let view = with(settings, "p{font-family:serif}", "<p>iiii mmmm</p>");
        assert!(view.first().pixels != shot("", "<p>iiii mmmm</p>").pixels);
    }),
    ("reader/colors", |_| {
        let theme = Theme {
            background: 0x000000,
            text: 0xffffff,
            link: 0x00ff00,
            book_colors: false,
        };
        let settings = Settings { theme, ..settings() };
        let view = with(
            settings,
            "p{color:red;background:yellow}",
            "<p>word <a href=\"#x\">link</a></p>",
        );
        assert_eq!(view.color("word"), [255; 4]);
        assert_eq!(view.first().at(300.0, 40.0), [0, 0, 0, 255]);
    }),
    ("reader/margins", |_| {
        let mut settings = settings();
        settings.margins.left = 100.0;
        settings.margins.top = 150.0;
        let view = with(settings, "p{margin:0}", "<p>word</p>");
        assert!(close(view.area("word").x, 100.0, 1.0) && close(view.area("word").y, 150.0, 2.0));
    }),
    ("reader/alignment", |_| {
        let settings = Settings {
            justify: Some(false),
            ..settings()
        };
        let view = with(
            settings,
            "p{text-align:justify}h1{text-align:center}",
            &format!("<h1>Title</h1><p>{LOREM}</p>"),
        );
        let lines = view.paragraph("The quick", "bright.");
        assert!(lines[..lines.len() - 1].iter().any(|(_, line)| line.right() < 375.0));
        assert!(close(view.area("Title").middle().0, 200.0, 1.0));
    }),
];
