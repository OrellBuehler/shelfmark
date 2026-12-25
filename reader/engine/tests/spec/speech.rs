use shelfmark_reader::{Area, Book, Hit, Page, Part, Role, Skip, Sound};

use crate::Case;
use crate::view::*;

const COLOR: u32 = 0xffe066;
const ALL: Skip = Skip {
    notes: false,
    page_numbers: false,
};

fn open(name: &str) -> View {
    View::new(Book::from_bytes(zip(&w3c_files(name))).expect("the book opens"))
}

fn from(view: &View, section: usize, skip: Skip) -> Vec<Part> {
    let mut parts = vec![view.reader.part_on(view.page(section), skip).unwrap().unwrap()];
    while let Some(part) = view.reader.part_after(&parts[parts.len() - 1], skip).unwrap() {
        parts.push(part);
    }
    parts
}

fn clips(parts: &[Part]) -> Vec<(&str, f64, Option<f64>)> {
    parts
        .iter()
        .filter_map(|part| part.clip.as_ref())
        .map(|clip| (clip.path.rsplit('/').next().unwrap(), clip.start, clip.end))
        .collect()
}

fn texts(parts: &[Part]) -> Vec<&str> {
    parts.iter().map(|part| part.text.as_str()).collect()
}

fn page_with(view: &View, part: &Part) -> Page {
    let place = shelfmark_reader::Place {
        section: part.section,
        offset: part.range.start,
    };
    view.reader.page_of(place).unwrap()
}

fn areas(view: &View, part: &Part) -> (Page, Vec<Area>) {
    let page = page_with(view, part);
    (page, view.reader.areas(page, part.range.clone()).unwrap())
}

fn share(view: &View, part: &Part, color: [u8; 3]) -> f32 {
    let (page, areas) = areas(view, part);
    view.shot(page).share(areas[0], |other| other[..3] == color)
}

#[track_caller]
fn marks(view: &View, part: &Part, background: [u8; 3], ink: Option<[u8; 3]>) {
    assert_eq!(share(view, part, background), 0.0);
    view.reader.speak(Some(part), COLOR);
    assert!(share(view, part, background) > 0.15);
    assert!(ink.is_none_or(|ink| share(view, part, ink) > 0.02));
    view.reader.speak(None, COLOR);
    assert_eq!(share(view, part, background), 0.0);
}

fn marks_sentence(name: &str, background: [u8; 3], ink: Option<[u8; 3]>) {
    let view = open(name);
    let parts = from(&view, 1, ALL);
    let part = parts.iter().find(|part| part.range.len() > 12).unwrap();
    marks(&view, part, background, ink);
}

const GREEN: [u8; 3] = [13, 146, 95];
const IVORY: [u8; 3] = [241, 241, 220];

fn words(name: &str) {
    let view = open(name);
    let parts = from(&view, 1, ALL);
    assert!(parts.iter().all(|part| part.clip.is_some()));
    assert_eq!(texts(&parts)[..3], ["Call", "me", "Ishmael."]);
    assert_eq!(clips(&parts)[0], ("mobydick.mp4", 29.268, Some(29.441)));
    assert!(
        parts[3]
            .text
            .starts_with("Some years ago—never mind how long precisely")
    );
    for pair in clips(&parts).windows(2) {
        assert_eq!(pair[0].2, Some(pair[1].1));
    }
    let (page, spoken) = areas(&view, &parts[2]);
    assert_eq!(page.section, 1);
    assert!(spoken[0].y > 0.0 && spoken[0].bottom() < view.size.1 as f32);
}

fn goes_on(name: &str) {
    words(name);
    let view = open(name);
    let parts = from(&view, 1, ALL);
    let next = parts.iter().position(|part| part.section == 2).unwrap();
    assert!(parts[next].text.starts_with("There now is your insular city"));
    assert_eq!(parts[next].index, 0);
    assert_eq!(parts[next - 1].clip.as_ref().unwrap().end, Some(106.45));
    assert_eq!(parts[next].clip.as_ref().unwrap().start, 106.45);
    let there = view.reader.part_on(view.page(2), ALL).unwrap().unwrap();
    assert_eq!(there, parts[next]);
    assert_eq!(
        view.reader.part_before(&there, ALL).unwrap(),
        Some(parts[next - 1].clone())
    );
}

fn plays(name: &str, expected: &[(&str, f64, Option<f64>)]) {
    assert_eq!(clips(&from(&open(name), 1, ALL)), expected);
}

const THREE: [(&str, f64, Option<f64>); 3] = [
    ("mobydick.mp3", 29.268, Some(44.783)),
    ("mobydick.mp3", 44.783, Some(50.45)),
    ("mobydick.mp3", 50.45, Some(87.85)),
];
const FOUR: [(&str, f64, Option<f64>); 4] = [
    ("mobydick_1.mp3", 29.268, Some(44.783)),
    ("mobydick_1.mp3", 44.783, Some(50.45)),
    ("mobydick_1.mp3", 50.45, Some(87.85)),
    ("mobydick_2.mp3", 0.0, Some(18.5)),
];

fn overlay(body: &str, smil: &str) -> Epub {
    let smil = format!(
        r#"<smil xmlns="http://www.w3.org/ns/SMIL" xmlns:epub="http://www.idpf.org/2007/ops" version="3.0"><body>{smil}</body></smil>"#
    );
    Epub::new()
        .item(
            "a",
            &format!(r#"href="a.xhtml" media-type="{XHTML}" media-overlay="o""#),
        )
        .itemref("a", "")
        .file("OPS/a.xhtml", html(body))
        .item("o", r#"href="o.smil" media-type="application/smil+xml""#)
        .file("OPS/o.smil", smil)
        .resource("s.mp3", "audio/mpeg", "sound")
}

fn par(id: &str, start: u32) -> String {
    typed_par(id, start, "")
}

fn typed_par(id: &str, start: u32, attributes: &str) -> String {
    let end = start + 1;
    format!(
        r##"<par {attributes}><text src="a.xhtml#{id}"/><audio src="s.mp3" clipBegin="{start}s" clipEnd="{end}s"/></par>"##
    )
}

fn embedded(name: &str, media: &str, extension: &str) {
    let view = open(name);
    let page = view.page(0);
    let shot = view.shot(page);
    let control = shot.bounds(|color| color[..3] != [255, 255, 255]).unwrap();
    let (x, y) = control.middle();
    let link = view.reader.links(page).unwrap()[0];
    assert!(link.x <= x && link.x + link.width > x && link.y <= y && link.y + link.height > y);
    let Some(Hit::Sound { path, range }) = view.reader.hit(page, x, y).unwrap() else {
        panic!("no sound at {x} {y}");
    };
    assert_eq!(path, media);
    let part = Part {
        section: page.section,
        range,
        ..Default::default()
    };
    let gray = shot.at(x, y);
    view.reader.speak(Some(&part), COLOR);
    assert!(view.shot(page).at(x, y)[2] < gray[2] - 40);
    view.reader.speak(None, COLOR);
    let folder = std::env::temp_dir().join(format!("shelfmark-{name}-{}", std::process::id()));
    let saved = view.book().save_sound(&path, &folder, false).unwrap();
    let bytes = std::fs::read(&saved).unwrap();
    assert_eq!(saved.extension().unwrap(), extension);
    assert!(bytes == view.book().resource(media).unwrap());
    assert_eq!(view.book().save_sound(&path, &folder, false).unwrap(), saved);
    std::fs::remove_dir_all(folder).unwrap();
}

pub const CASES: &[Case] = &[
    ("pub-cmt-mp3", |name| embedded(name, "EPUB/aud/001.mp3", "mp3")),
    ("pub-cmt-mp4", |name| embedded(name, "EPUB/aud/001.m4a", "m4a")),
    ("pub-cmt-opus", |name| embedded(name, "EPUB/aud/001.opus", "ogg")),
    ("mol-audio", |name| {
        plays(name, &[("mobydick_1.mp3", 29.268, Some(44.783))])
    }),
    ("mol-audio-exceeding-clipend", |name| {
        let end = |index: usize, end| (FOUR[index].0, FOUR[index].1, Some(end));
        plays(name, &[FOUR[0], FOUR[1], end(2, 120.0), FOUR[3]]);
    }),
    ("mol-audio-no-clipbegin", |name| {
        plays(name, &[(THREE[0].0, 0.0, THREE[0].2), THREE[1], THREE[2]]);
    }),
    ("mol-audio-no-clipend", |name| {
        plays(name, &[THREE[0], (THREE[1].0, THREE[1].1, None)]);
    }),
    ("mol-css", |name| marks_sentence(name, GREEN, Some(IVORY))),
    ("mol-navigation", |name| {
        let view = open(name);
        let first = view.reader.part_on(view.page(0), ALL).unwrap().unwrap();
        assert_eq!(first.text, "Chapter 1");
        let (title, link) = (1, &view.book().contents()[1].1);
        assert_eq!(link.section, Some(title));
        let place = view.reader.open(link.href.as_deref().unwrap()).unwrap();
        let page = view.reader.page_of(place).unwrap();
        let part = view.reader.part_on(page, ALL).unwrap().unwrap();
        assert_eq!(part.text, "Chapter 2");
        assert_eq!(clips(&[part]), [("ch2.mp3", 0.0, Some(1.365))]);
    }),
    ("mol-support_xhtml", words),
    ("mol-support_xhtml-fxl", words),
    ("mol-support_xhtml-load", goes_on),
    ("mol-support_xhtml-load-fxl", goes_on),
    ("mol-support_xhtml-load-next", goes_on),
    ("mol-support_xhtml-load-next-fxl", goes_on),
    ("mol-timing-synchronization", words),
    ("mol-timing-synchronization_fxl", |name| plays(name, &THREE)),
    ("mol-timing-synchronization_svg", |name| {
        plays(name, &THREE);
        marks_sentence(name, [0xfb, 0xf4, 0xef], None);
    }),
    ("mol-timing-synchronization_svg-fxl", |name| plays(name, &THREE)),
    ("mol-timing-synchronization_multiple_audio", |name| plays(name, &FOUR)),
    ("mol-timing-synchronization_multiple_audio-fxl", |name| {
        plays(name, &FOUR)
    }),
    ("mol-tts_multi", |name| {
        let view = open(name);
        let parts = from(&view, 1, ALL);
        assert_eq!(parts.len(), 4);
        assert!(clips(&parts).is_empty());
        assert_eq!(
            parts[1].text,
            "It is a way I have of driving off the spleen and regulating the circulation."
        );
        assert!(parts.iter().all(|part| part.language.as_deref() == Some("en")));
        marks_sentence(name, GREEN, Some(IVORY));
    }),
    ("mol-tts_single", |name| {
        let view = open(name);
        let parts = from(&view, 1, ALL);
        assert_eq!(parts.len(), 1);
        assert!(parts[0].text.starts_with("Call me Ishmael. Some years ago"));
        assert!(parts[0].clip.is_none());
    }),
    ("speech/voice", |_| {
        let view = Epub::new()
            .chapter("a", &html("<h1>One</h1><p>Mr. A went <b>home</b>.\nThen <i>he</i> slept.</p><p style='display:none'>No.</p><img src='x.png' alt='A cat'/>"))
            .chapter("b", &html("<p lang='de'>Guten Tag!</p>"))
            .view();
        let parts = from(&view, 0, ALL);
        assert_eq!(
            texts(&parts),
            ["One", "Mr. A went home.", "Then he slept.", "A cat", "Guten Tag!"]
        );
        assert_eq!(parts[1].language.as_deref(), Some("en"));
        assert_eq!(parts[4].language.as_deref(), Some("de"));
        assert_eq!((parts[4].section, parts[4].index), (1, 0));
        assert_eq!(
            view.reader.part_before(&parts[4], ALL).unwrap().as_ref(),
            Some(&parts[3])
        );
        marks(&view, &parts[2], [0xff, 0xe0, 0x66], None);
    }),
    ("speech/pronunciation", |_| {
        let lexicon = r#"<lexicon version="1.0" alphabet="x-sampa" xml:lang="en" xmlns="http://www.w3.org/2005/01/pronunciation-lexicon">
            <lexeme><grapheme>Goethe</grapheme><phoneme>"g2:t@</phoneme></lexeme>
            <lexeme><grapheme>W3C</grapheme><alias>World Wide Web Consortium</alias></lexeme></lexicon>"#;
        let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:ssml="http://www.w3.org/2001/10/synthesis" lang="en"><head><title>t</title>
            <link rel="pronunciation" type="application/pls+xml" href="words.pls"/></head>
            <body ssml:alphabet="ipa"><p>The W3C read Goethe with a <span ssml:ph="beɪs">bass</span> voice, not Goethes.</p></body></html>"#;
        let view = Epub::new()
            .resource("words.pls", "application/pls+xml", lexicon)
            .chapter("a", markup)
            .view();
        let part = from(&view, 0, ALL).remove(0);
        let text = "The World Wide Web Consortium read Goethe with a bass voice, not Goethes.";
        assert_eq!(part.text, text);
        let sound = |word: &str, ipa: &str| {
            let start = text.find(word).unwrap();
            Sound {
                range: start..start + word.len(),
                ipa: ipa.into(),
            }
        };
        assert_eq!(part.sounds, [sound("Goethe", "ˈɡøːtə"), sound("bass", "beɪs")]);
    }),
    ("speech/skipping", |_| {
        let body = r#"<p id="a">One</p><span id="b" epub:type="pagebreak">12</span><aside id="c" epub:type="footnote">A note</aside><p id="d">Two</p>"#;
        let smil = ["a", "b", "c", "d"].into_iter().zip(0..).map(|(id, at)| par(id, at));
        let recorded = overlay(body, &smil.collect::<String>()).view();
        let spoken = Epub::single(body).view();
        for view in [recorded, spoken] {
            assert_eq!(texts(&from(&view, 0, ALL)), ["One", "12", "A note", "Two"]);
            let no_notes = Skip { notes: true, ..ALL };
            assert_eq!(texts(&from(&view, 0, no_notes)), ["One", "12", "Two"]);
            let neither = Skip {
                page_numbers: true,
                ..no_notes
            };
            let parts = from(&view, 0, neither);
            assert_eq!(texts(&parts), ["One", "Two"]);
            assert_eq!(
                view.reader.part_before(&parts[1], neither).unwrap().as_ref(),
                Some(&parts[0])
            );
        }
        let typed = typed_par("a", 0, "") + &typed_par("d", 1, r#"epub:type="footnote""#);
        let parts = from(&overlay(body, &typed).view(), 0, ALL);
        assert_eq!(parts[1].role, Role::Note);
        let inline =
            r##"<p>He left<a epub:type="noteref" href="#n">1</a> the<span epub:type="pagebreak">7</span> house.</p>"##;
        assert_eq!(
            texts(&from(&Epub::single(inline).view(), 0, ALL)),
            ["He left the house."]
        );
    }),
    ("speech/embedded-sound", |_| {
        let body = r#"<p id="a">One</p><audio id="b" src="s.mp3">not shown</audio><p>Two</p>"#;
        let smil = format!(r##"{}<par><text src="a.xhtml#b"/></par>"##, par("a", 3));
        let view = overlay(body, &smil).view();
        view.hides("not shown");
        assert!(view.area("Two").y - view.area("One").y < 60.0);
        let parts = from(&view, 0, ALL);
        assert_eq!(clips(&parts), [("s.mp3", 3.0, Some(4.0)), ("s.mp3", 0.0, None)]);
    }),
    ("speech/leaving", |_| {
        let body = r#"<p id="a">One</p><table><tr><td id="b">1</td><td id="c">2</td></tr></table><p id="d">Two</p><ul><li>x<ul><li>y</li></ul></li><li>z</li></ul><p>Three</p>"#;
        let view = Epub::single(body).view();
        let parts = from(&view, 0, ALL);
        let after = |index: usize| {
            let part = view.reader.part_outside(&parts[index], ALL).unwrap();
            part.map(|part| part.text)
        };
        assert_eq!(texts(&parts), ["One", "1", "2", "Two", "x", "y", "z", "Three"]);
        assert_eq!(after(0), None);
        assert_eq!(after(1).as_deref(), Some("Two"));
        assert_eq!(after(5).as_deref(), Some("Three"));
        let smil = format!(
            r#"{}<seq epub:type="table"><seq epub:type="table-row">{}{}</seq></seq>{}"#,
            par("a", 0),
            par("b", 1),
            par("c", 2),
            par("d", 3)
        );
        let view = overlay(&body.replace("table", "div").replace("td", "p"), &smil).view();
        let part = &from(&view, 0, ALL)[1];
        assert_eq!(view.reader.part_outside(part, ALL).unwrap().unwrap().text, "Two");
    }),
];
