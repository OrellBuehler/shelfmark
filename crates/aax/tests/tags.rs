mod common;

use common::*;
use lofty::mp4::AtomData;
use shelfmark_aax::{Error, Tags, read_chapters, write_tags};

const TONE: &str = "com.pilabor.tone";

fn tags() -> Tags {
    Tags {
        title: "Dune".into(),
        subtitle: Some("Book One".into()),
        authors: vec!["Frank Herbert".into(), "Brian Herbert".into()],
        narrators: vec!["Scott Brick".into(), "Orlagh Cassidy".into()],
        series: Some("Dune Chronicles".into()),
        series_index: Some(2.5),
        publisher: Some("Macmillan Audio".into()),
        language: Some("english".into()),
        release_date: Some("2007-01-01".into()),
        description: Some("A desert planet.".into()),
        asin: Some("B002V1A0WE".into()),
        genres: vec!["Science Fiction".into(), "Classics".into()],
        cover: Some(jpeg(5000)),
    }
}

fn assert_intact(path: &std::path::Path, built: &Built) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    assert_eq!(samples(&bytes, b"text"), built.text.clone());
    assert!(lofty_ms(path).abs_diff(built.duration_ms) <= 1);
}

#[test]
fn tags_round_trip_through_lofty() {
    let (_dir, out, built) = decrypt_built(&Spec::default());
    let before = std::fs::metadata(&out).unwrap().len();
    write_tags(&out, &tags()).unwrap();
    assert_eq!(std::fs::metadata(&out).unwrap().len(), before);
    assert_intact(&out, &built);
    let file = open(&out);
    let ilst = file.ilst().unwrap();
    let text = |id: &[u8; 4]| fourcc_text(ilst, id).unwrap();
    assert_eq!(text(b"\xa9nam"), "Dune");
    assert_eq!(text(b"\xa9alb"), "Dune");
    assert_eq!(text(b"\xa9ART"), "Frank Herbert; Brian Herbert");
    assert_eq!(text(b"aART"), "Frank Herbert; Brian Herbert");
    assert_eq!(text(b"\xa9nrt"), "Scott Brick; Orlagh Cassidy");
    assert_eq!(text(b"\xa9wrt"), "Scott Brick; Orlagh Cassidy");
    assert_eq!(text(b"\xa9pub"), "Macmillan Audio");
    assert_eq!(text(b"rldt"), "2007-01-01");
    assert_eq!(text(b"\xa9day"), "2007-01-01");
    assert_eq!(text(b"\xa9cmt"), "A desert planet.");
    assert_eq!(text(b"\xa9des"), "A desert planet.");
    assert_eq!(text(b"ldes"), "A desert planet.");
    assert_eq!(text(b"asin"), "B002V1A0WE");
    assert_eq!(text(b"CDEK"), "B002V1A0WE");
    assert_eq!(text(b"\xa9gen"), "Science Fiction, Classics");
    let free = |name: &str| free_text(ilst, TONE, name).unwrap();
    assert_eq!(free("SUBTITLE"), "Book One");
    assert_eq!(free("PUBLISHER"), "Macmillan Audio");
    assert_eq!(free("LANGUAGE"), "english");
    assert_eq!(free("AUDIBLE_ASIN"), "B002V1A0WE");
    assert_eq!(free("SERIES"), "Dune Chronicles");
    assert_eq!(free("PART"), "2.5");
    let cover = ilst.pictures().unwrap().next().unwrap();
    assert_eq!(cover.data(), jpeg(5000));
}

#[test]
fn keeps_what_it_does_not_manage() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    write_tags(
        &out,
        &Tags {
            title: "Only A Title".into(),
            ..Tags::default()
        },
    )
    .unwrap();
    let file = open(&out);
    let ilst = file.ilst().unwrap();
    assert_eq!(
        fourcc_text(ilst, b"\xa9nam").as_deref(),
        Some("Only A Title")
    );
    assert_eq!(
        fourcc_text(ilst, b"\xa9alb").as_deref(),
        Some("Only A Title")
    );
    assert_eq!(
        fourcc_text(ilst, b"\xa9ART").as_deref(),
        Some("Richard K. Morgan")
    );
    assert_eq!(fourcc_text(ilst, b"\xa9too").as_deref(), Some("Audible"));
    assert_eq!(fourcc_text(ilst, b"CDEK").as_deref(), Some("B002V8H59I"));
    assert_eq!(fourcc_text(ilst, b"rldt").as_deref(), Some("17-Jun-2005"));
}

#[test]
fn cleans_the_copyright_line() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    write_tags(&out, &tags()).unwrap();
    let file = open(&out);
    let copyright = fourcc_text(file.ilst().unwrap(), b"cprt").unwrap();
    assert_eq!(
        copyright,
        "\u{a9}2003  Richard K. Morgan;\u{2117}2005  Tantor Media, Inc."
    );
}

#[test]
fn writing_twice_gives_the_same_tag_block() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    write_tags(&out, &tags()).unwrap();
    let once = std::fs::read(&out).unwrap();
    write_tags(&out, &tags()).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), once);
}

#[test]
fn the_title_is_never_a_chapter_name() {
    let (_dir, out, built) = decrypt_built(&Spec::default());
    write_tags(&out, &tags()).unwrap();
    let file = open(&out);
    let title = fourcc_text(file.ilst().unwrap(), b"\xa9nam").unwrap();
    assert!(built.chapters.iter().all(|c| c.0 != title));
    assert_eq!(title, "Dune");
}

#[test]
fn a_large_cover_moves_the_audio_and_keeps_everything_valid() {
    let (dir, out, built) = decrypt_built(&Spec::default());
    let before = std::fs::metadata(&out).unwrap().len();
    let mut big = tags();
    big.cover = Some(jpeg(600_000));
    write_tags(&out, &big).unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > before + 300_000);
    assert_intact(&out, &built);
    let file = open(&out);
    assert_eq!(
        file.ilst()
            .unwrap()
            .pictures()
            .unwrap()
            .next()
            .unwrap()
            .data(),
        jpeg(600_000)
    );
    assert_eq!(read_chapters(&out).unwrap().len(), built.chapters.len());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(leftovers.len(), 2);
    let grown = std::fs::metadata(&out).unwrap().len();
    big.cover = Some(jpeg(20_000));
    write_tags(&out, &big).unwrap();
    assert_eq!(std::fs::metadata(&out).unwrap().len(), grown);
    assert_intact(&out, &built);
}

#[test]
fn works_on_a_file_with_the_moov_at_the_end() {
    for wide in [false, true] {
        let spec = Spec {
            moov_first: false,
            wide,
            encrypted: false,
            brand: *b"M4B ",
            ..Spec::default()
        };
        let built = build(&spec);
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(dir.path(), "plain.m4b", &built.bytes);
        let mut big = tags();
        big.cover = Some(jpeg(300_000));
        write_tags(&path, &big).unwrap();
        assert_intact(&path, &built);
        let names: Vec<[u8; 4]> = boxes(&std::fs::read(&path).unwrap())
            .iter()
            .map(|b| b.name)
            .collect();
        assert_eq!(names, [*b"ftyp", *b"mdat", *b"moov"]);
        let file = open(&path);
        assert_eq!(
            fourcc_text(file.ilst().unwrap(), b"\xa9nam").as_deref(),
            Some("Dune")
        );
    }
}

#[test]
fn creates_the_tag_atoms_when_the_file_has_none() {
    let spec = Spec {
        encrypted: false,
        brand: *b"M4B ",
        text_track: false,
        ..Spec::default()
    };
    let built = build(&spec);
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = built.bytes.clone();
    let moov = boxes(&bytes)
        .into_iter()
        .find(|b| &b.name == b"moov")
        .unwrap();
    let moov_bytes = bytes[moov.start..moov.end].to_vec();
    let udta = boxes(&moov_bytes[8..])
        .into_iter()
        .find(|b| &b.name == b"udta")
        .unwrap();
    let mut stripped = moov_bytes[..8 + udta.start].to_vec();
    stripped.extend_from_slice(&moov_bytes[8 + udta.end..]);
    let size = (stripped.len() as u32).to_be_bytes();
    stripped[..4].copy_from_slice(&size);
    bytes.splice(moov.start..moov.end, stripped);
    let path = write_file(dir.path(), "bare.m4b", &bytes);
    assert!(read_ilst_opt(&path).is_none());
    write_tags(&path, &tags()).unwrap();
    let file = open(&path);
    assert_eq!(
        fourcc_text(file.ilst().unwrap(), b"\xa9nam").as_deref(),
        Some("Dune")
    );
}

fn read_ilst_opt(path: &std::path::Path) -> Option<()> {
    open(path).ilst().map(|_| ())
}

#[test]
fn rejects_a_cover_that_is_not_an_image_and_leaves_the_file_alone() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    let before = std::fs::read(&out).unwrap();
    let mut bad = tags();
    bad.cover = Some(b"GIF89a...".to_vec());
    assert!(matches!(write_tags(&out, &bad), Err(Error::Invalid(_))));
    assert_eq!(std::fs::read(&out).unwrap(), before);
}

#[test]
fn png_covers_are_marked_as_png() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    let mut png = tags();
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[7; 100]);
    png.cover = Some(bytes.clone());
    write_tags(&out, &png).unwrap();
    let file = open(&out);
    let picture = file.ilst().unwrap().pictures().unwrap().next().unwrap();
    assert_eq!(picture.mime_type(), Some(&lofty::picture::MimeType::Png));
    assert_eq!(picture.data(), bytes);
}

#[test]
fn text_atoms_are_utf8() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    let mut t = tags();
    t.title = "Caf\u{e9} \u{2014} \u{65e5}\u{672c}".into();
    write_tags(&out, &t).unwrap();
    let file = open(&out);
    let atom = file
        .ilst()
        .unwrap()
        .get(&lofty::mp4::AtomIdent::Fourcc(*b"\xa9nam"))
        .unwrap();
    assert!(matches!(atom.data().next(), Some(AtomData::UTF8(s)) if s == &t.title));
}

#[test]
fn debug_output_shows_the_cover_size_not_its_bytes() {
    let text = format!("{:?}", tags());
    assert!(text.contains("Dune"));
    assert!(text.contains("5006 bytes"), "{text}");
    assert!(text.len() < 600, "{}", text.len());
    let none = format!("{:?}", Tags::default());
    assert!(none.contains("cover: None"));
}
