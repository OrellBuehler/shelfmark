use sha1::{Digest, Sha1};
use shelfmark_reader::{Book, Error, Target};
use std::io::{Cursor, Write};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::Case;
use crate::view::*;

const LOCAL: &[u8] = b"PK\x03\x04";
const CENTRAL: &[u8] = b"PK\x01\x02";
const END: &[u8] = b"PK\x05\x06";

fn sample() -> Epub {
    Epub::single("<p>The first chapter</p>").chapter("b", &html("<p>The second chapter</p>"))
}

fn headers(bytes: &[u8], signature: &[u8]) -> Vec<usize> {
    bytes
        .windows(4)
        .enumerate()
        .filter(|(_, window)| *window == signature)
        .map(|(at, _)| at)
        .collect()
}

fn patched(signature: &[u8], offset: usize, value: u8) -> Vec<u8> {
    let mut bytes = sample().zip();
    let at = headers(&bytes, signature).pop().unwrap();
    bytes[at + offset] = value;
    bytes
}

fn before_end(extra: &[u8]) -> Vec<u8> {
    let mut bytes = sample().zip();
    let end = headers(&bytes, END).pop().unwrap();
    bytes.splice(end..end, extra.iter().copied());
    bytes
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as u64
}

fn encrypted(file: &str, algorithm: &str) -> String {
    format!(
        r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="{algorithm}"/><enc:CipherData><enc:CipherReference URI="{file}"/></enc:CipherData></enc:EncryptedData></encryption>"#
    )
}

fn font() -> Vec<u8> {
    let files = w3c_files("cnt-css-fonts_tt");
    let (_, bytes) = files
        .into_iter()
        .find(|(name, _)| name.ends_with("Lobster.ttf"))
        .unwrap();
    bytes
}

pub const CASES: &[Case] = &[
    ("container/file-names", |_| {
        let names = [
            ("a b.xhtml", "a%20b.xhtml"),
            ("ü.xhtml", "ü.xhtml"),
            ("名前.xhtml", "%E5%90%8D%E5%89%8D.xhtml"),
            ("50%.xhtml", "50%25.xhtml"),
            ("a&b,c;d=e+f.xhtml", "a&amp;b,c;d=e+f.xhtml"),
            ("[x] (y) 'z'!.xhtml", "[x] (y) 'z'!.xhtml"),
            ("a:b*c|d.xhtml", "./a:b*c|d.xhtml"),
        ];
        let mut book = Epub::new();
        for (index, (name, href)) in names.iter().enumerate() {
            let id = format!("i{index}");
            let next = names.get(index + 1).map_or("", |(_, href)| *href);
            book = book
                .item(&id, &format!(r#"href="{href}" media-type="{XHTML}""#))
                .itemref(&id, "")
                .file(
                    &format!("OPS/{name}"),
                    html(&format!(r#"<p>Chapter {index}.</p><p><a href="{next}">next</a></p>"#)),
                );
        }
        let view = book.view();
        for index in 0..names.len() {
            view.shows(&format!("Chapter {index}."));
            let Some((_, href)) = names.get(index + 1) else {
                break;
            };
            match view.reader.follow(index, &href.replace("&amp;", "&")) {
                Some(Target::Place(place)) => assert_eq!(place.section, index + 1),
                other => panic!("the link to {href} leads to {other:?}"),
            }
        }
    }),
    ("container/urls-stay-inside", |_| {
        let view = Epub::new()
            .item("a", &format!(r#"href="/OPS/a.xhtml" media-type="{XHTML}""#))
            .item("b", &format!(r#"href="../../../OPS/b.xhtml" media-type="{XHTML}""#))
            .itemref("a", "")
            .itemref("b", "")
            .file("OPS/a.xhtml", html("<p>absolute path</p>"))
            .file("OPS/b.xhtml", html("<p>too many dots</p>"))
            .view();
        view.shows("absolute path");
        view.shows("too many dots");
    }),
    ("container/metadata-unknown", |_| {
        let book = sample().file(
            "META-INF/metadata.xml",
            "<strange xmlns=\"urn:x\"><title>Other</title></strange>",
        );
        assert_eq!(book.book().package.metadata.title, "Book");
        book.view().shows("The first chapter");
    }),
    ("container/signed", |_| {
        let signatures = r##"<signatures xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><Signature Id="s" xmlns="http://www.w3.org/2000/09/xmldsig#"><SignedInfo/><SignatureValue>AAAA</SignatureValue></Signature></signatures>"##;
        sample()
            .file("META-INF/signatures.xml", signatures)
            .view()
            .shows("The first chapter");
    }),
    ("container/zip64", |_| {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in sample().files() {
            writer
                .start_file(name, SimpleFileOptions::default().large_file(true))
                .unwrap();
            writer.write_all(&bytes).unwrap();
        }
        let mut bytes = writer.finish().unwrap().into_inner();
        let end = headers(&bytes, END).pop().unwrap();
        let entries = bytes[end + 10] as u64;
        let (size, start) = (number(&bytes, end + 12), number(&bytes, end + 16));
        let mut extra = b"PK\x06\x06".to_vec();
        extra.extend(44u64.to_le_bytes());
        extra.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for value in [entries, entries, size, start] {
            extra.extend(value.to_le_bytes());
        }
        extra.extend(b"PK\x06\x07\0\0\0\0");
        extra.extend((end as u64).to_le_bytes());
        extra.extend([1, 0, 0, 0]);
        bytes[end + 8..end + 20].fill(0xff);
        bytes.splice(end..end, extra);
        View::new(Book::from_bytes(bytes).expect("the book opens")).shows("The second chapter");
    }),
    ("container/zip-password", |_| {
        let mut bytes = sample().zip();
        for (signature, offset) in [(LOCAL, 6), (CENTRAL, 8)] {
            for at in headers(&bytes, signature) {
                bytes[at + offset] |= 1;
            }
        }
        assert!(Book::from_bytes(bytes).is_err());
    }),
    ("container/zip-password-one-file", |_| {
        let mut bytes = patched(LOCAL, 6, 1);
        let at = headers(&bytes, CENTRAL).pop().unwrap();
        bytes[at + 8] = 1;
        assert!(Book::from_bytes(bytes).is_err());
    }),
    ("container/zip-version", |_| {
        for version in [10, 20, 45] {
            assert!(Book::from_bytes(patched(LOCAL, 4, version)).is_ok());
        }
        assert!(Book::from_bytes(patched(LOCAL, 4, 63)).is_err());
    }),
    ("container/zip-compression-field", |_| {
        for method in [1, 9, 12, 14, 93, 95] {
            let mut bytes = patched(CENTRAL, 10, method);
            let at = headers(&bytes, LOCAL).pop().unwrap();
            bytes[at + 8] = method;
            assert!(Book::from_bytes(bytes).is_err(), "method {method} is accepted");
        }
    }),
    ("container/zip-extra-record", |_| {
        let mut bytes = sample().zip();
        let start = headers(&bytes, CENTRAL)[0];
        let record = b"PK\x06\x08\x04\0\0\0abcd";
        bytes.splice(start..start, record.iter().copied());
        let end = headers(&bytes, END).pop().unwrap();
        bytes[end + 16..end + 20].copy_from_slice(&((start + record.len()) as u32).to_le_bytes());
        assert!(Book::from_bytes(bytes).is_err());
    }),
    ("container/zip-comment", |_| {
        let mut bytes = before_end(b"");
        let end = headers(&bytes, END).pop().unwrap();
        bytes[end + 20] = 5;
        bytes.extend(b"hello");
        assert!(Book::from_bytes(bytes).is_ok());
    }),
    ("container/font-key", |_| {
        let font = font();
        let key = Sha1::digest(b"urn:isbn:123456");
        let mut hidden = font.clone();
        for (byte, key) in hidden.iter_mut().take(1040).zip(key.iter().cycle()) {
            *byte ^= key;
        }
        let book = Epub::styled(
            "@font-face{font-family:x;src:url(f.ttf)}p{font-family:x}",
            "<p>unusual</p>",
        )
        .package(r#"version="3.0""#)
        .resource("f.ttf", "font/ttf", hidden)
        .file(
            "META-INF/encryption.xml",
            encrypted("OPS/f.ttf", "http://www.idpf.org/2008/embedding"),
        );
        let mut files = book.files();
        let (_, package) = files.iter_mut().find(|(name, _)| name == "OPS/book.opf").unwrap();
        let text = String::from_utf8(package.clone()).unwrap();
        *package = text.replace(">urn:x<", ">\n urn:isbn:\t123 456 \r\n<").into_bytes();
        let book = Book::from_bytes(zip(&files)).unwrap();
        assert!(book.resource("OPS/f.ttf").unwrap() == font);
        let plain = Epub::styled("", "<p>unusual</p>").view();
        assert!(View::new(book).first().pixels != plain.first().pixels);
    }),
    ("container/copy-protected", |_| {
        let algorithm = "http://www.w3.org/2001/04/xmlenc#aes256-cbc";
        let book = sample().file("META-INF/encryption.xml", encrypted("OPS/b.xhtml", algorithm));
        assert!(matches!(book.open(), Err(Error::Protected)));
    }),
];
