use std::net::TcpListener;

use shelfmark_reader::{Hit, Target};

use crate::Case;
use crate::view::*;

const DOCTYPE: &str =
    r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">"#;

fn typed(doctype: &str, body: &str) -> Epub {
    let markup = html(body).replace("<html ", &format!("{doctype}<html "));
    Epub::new().chapter("a", &markup)
}

fn server() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    (listener, address)
}

fn assert_silent(listener: &TcpListener) {
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(listener.accept().is_err(), "the book reached the network");
}

fn target(view: &View, text: &str) -> Option<Target> {
    let (page, area) = view.place(text);
    let (x, y) = area.middle();
    match view.reader.hit(page, x, y).unwrap() {
        Some(Hit::Link { href, .. }) => view.reader.follow(page.section, &href),
        _ => None,
    }
}

fn hidden_file(name: &str, bytes: &[u8]) -> String {
    let path = std::env::temp_dir().join(format!("spec-{}-{name}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().replace('\\', "/")
}

pub const CASES: &[Case] = &[
    ("resources/network-blocked", |_| {
        let (listener, address) = server();
        let css = format!(
            "@import url({address}/a.css);@font-face{{font-family:x;src:url({address}/f.ttf)}}p{{font-family:x;background:url({address}/b.png)}}"
        );
        let body = format!(
            r#"<p>text</p><img src="{address}/a.png" alt="picture"/><iframe src="{address}/i.html"></iframe><object data="{address}/o.svg" type="image/svg+xml"></object>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image xlink:href="{address}/s.png" width="10" height="10"/></svg><video src="{address}/v.mp4" poster="{address}/p.png"/><audio src="{address}/a.mp3"/>"#
        );
        let head = format!(r#"<link rel="stylesheet" href="{address}/b.css"/><style>{css}</style>"#);
        let view = Epub::new().chapter("a", &page(&head, &body)).view();
        for page in view.pages() {
            view.shot(page);
        }
        assert_silent(&listener);
    }),
    ("resources/data-links", |_| {
        let view = Epub::single(r#"<p><a href="data:text/html,&lt;p&gt;evil&lt;/p&gt;">data link</a></p>"#).view();
        assert_eq!(target(&view, "data link"), None);
    }),
    ("resources/data-chapter", |_| {
        let view = Epub::single("<p>before</p>")
            .item(
                "d",
                &format!(r#"href="data:{XHTML},%3Cp%3Eevil%3C/p%3E" media-type="{XHTML}""#),
            )
            .itemref("d", "")
            .view();
        view.shows("before");
        view.hides("evil");
    }),
    ("resources/data-picture", |_| {
        let svg = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='100' height='50'%3E%3Crect width='100' height='50' fill='%23f00'/%3E%3C/svg%3E";
        let shot = Epub::single(&format!(r#"<p><img src="{svg}" alt="x"/></p>"#))
            .view()
            .first();
        assert!(close(shot.count(shot.whole(), red) as f32, 5000.0, 200.0));
    }),
    ("resources/file-links", |_| {
        let view = Epub::single(r#"<p><a href="file:///etc/passwd">file link</a></p>"#).view();
        assert_eq!(target(&view, "file link"), None);
    }),
    ("resources/files-blocked", |_| {
        let png = hidden_file("red.png", &picture(50, 50, [255, 0, 0]));
        let css = hidden_file("red.css", b"p{color:#f00!important}");
        let head = format!(
            r#"<link rel="stylesheet" href="file://{css}"/><style>@import url(file://{css});body{{background:url(file://{png})}}</style>"#
        );
        let body = format!(
            r#"<p>text</p><p><img src="file://{png}" alt="x"/><img src="../../../../../../../..{png}" alt="x"/></p>"#
        );
        let shot = Epub::new().chapter("a", &page(&head, &body)).view().first();
        for file in [png, css] {
            std::fs::remove_file(file).unwrap();
        }
        assert_eq!(shot.count(shot.whole(), red), 0);
    }),
    ("resources/web-links", |_| {
        let view = Epub::single(
            r#"<p><a href="https://example.org/a?b=c#d">web link</a></p><p><a href="mailto:a@example.org">mail link</a></p><p><a href="javascript:alert(1)">script link</a></p>"#,
        )
        .view();
        let external = |url: &str| Some(Target::External(url.into()));
        assert_eq!(target(&view, "web link"), external("https://example.org/a?b=c#d"));
        assert_eq!(target(&view, "mail link"), external("mailto:a@example.org"));
        assert_eq!(target(&view, "script link"), None);
    }),
    ("xml/external-entity", |_| {
        let secret = hidden_file("secret.txt", b"stolen words");
        let doctype = format!(r#"<!DOCTYPE html [<!ENTITY x SYSTEM "file://{secret}">]>"#);
        let view = typed(&doctype, "<p>before &x; after</p>").view();
        let text = view.sees("stolen words");
        std::fs::remove_file(secret).unwrap();
        assert!(!text);
        view.shows("before");
    }),
    ("xml/external-dtd", |_| {
        let (listener, address) = server();
        let doctype = format!(
            r#"<!DOCTYPE html SYSTEM "{address}/x.dtd" [<!ENTITY % p SYSTEM "{address}/p.ent"><!ENTITY e SYSTEM "{address}/e.txt">]>"#
        );
        typed(&doctype, "<p>text &e;</p>").view().shows("text");
        assert_silent(&listener);
    }),
    ("xml/internal-entity", |_| {
        let doctype = r#"<!DOCTYPE html [<!ENTITY who "the reader"><!ENTITY all "&who; and more">]>"#;
        typed(doctype, "<p>Hello &all;.</p>")
            .view()
            .shows("Hello the reader and more.");
    }),
    ("xml/entity-bomb", |_| {
        let entities: String = (1..12)
            .map(|n| format!("<!ENTITY e{n} \"{}\">", format!("&e{};", n - 1).repeat(10)))
            .collect();
        let doctype = format!(r#"<!DOCTYPE html [<!ENTITY e0 "bomb">{entities}]>"#);
        let start = std::time::Instant::now();
        let _ = typed(&doctype, "<p>text &e11;</p>").view().reader.first_page();
        assert!(start.elapsed().as_secs() < 20);
    }),
    ("xml/html-entities", |_| {
        typed(
            DOCTYPE,
            "<p>caf&eacute;&nbsp;&mdash;&nbsp;na&iuml;ve &amp; &lt;b&gt;</p>",
        )
        .view()
        .shows("café\u{a0}—\u{a0}naïve & <b>");
    }),
    ("xml/utf-16", |_| {
        let markup =
            html("<p>Zwölf Boxkämpfer 名前</p>").replace(r#"version="1.0""#, r#"version="1.0" encoding="utf-16""#);
        for big in [true, false] {
            let bytes: Vec<u8> = std::iter::once(0xfeff)
                .chain(markup.encode_utf16())
                .flat_map(|unit| if big { unit.to_be_bytes() } else { unit.to_le_bytes() })
                .collect();
            Epub::single("")
                .file("OPS/a.xhtml", bytes)
                .view()
                .shows("Zwölf Boxkämpfer 名前");
        }
    }),
    ("xml/namespace-prefixes", |_| {
        let markup = r#"<?xml version="1.0"?><h:html xmlns:h="http://www.w3.org/1999/xhtml"><h:head><h:title>t</h:title><h:style>h|p{color:#f00}</h:style></h:head><h:body><h:p>One</h:p><h:p>Two</h:p></h:body></h:html>"#;
        let mut files = Epub::new().chapter("a", markup).files();
        let (_, package) = files.iter_mut().find(|(name, _)| name == "OPS/book.opf").unwrap();
        let text = String::from_utf8(package.clone()).unwrap();
        let text = ["package", "metadata", "manifest", "spine", "itemref", "item"]
            .iter()
            .fold(text, |text, name| {
                let word = |end: &str| (format!("<{name}{end}"), format!("<o:{name}{end}"));
                [word(" "), word(">"), (format!("</{name}>"), format!("</o:{name}>"))]
                    .iter()
                    .fold(text, |text, (from, to)| text.replace(from, to))
            })
            .replace("xmlns=\"http://www.idpf", "xmlns:o=\"http://www.idpf");
        *package = text.into_bytes();
        let view = View::new(shelfmark_reader::Book::from_bytes(zip(&files)).expect("the book opens"));
        assert!(view.area("Two").y > view.area("One").y + 10.0);
    }),
    ("xml/cdata-and-comments", |_| {
        let view =
            Epub::single("<p>a <![CDATA[<b>&amp;</b>]]> z</p><!-- hidden words --><?target hidden words?>").view();
        view.shows("a <b>&amp;</b> z");
        view.hides("hidden words");
    }),
    ("xml/byte-order-mark", |_| {
        let markup = format!("\u{feff}{}", html("<p>marked</p>"));
        Epub::new().chapter("a", &markup).view().shows("marked");
    }),
];
