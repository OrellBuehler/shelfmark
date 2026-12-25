mod common;

use common::Dir;
use common::audio_gen::{M4b, Mp3, jpeg};
use shelfmark_audio::tags::read;

#[test]
fn reads_libation_m4b_tags() {
    let dir = Dir::new();
    let bytes = M4b::new(3_723_000)
        .text(b"\xa9nam", "Dune")
        .text(b"\xa9alb", "Dune")
        .text(b"\xa9ART", "Frank Herbert, Brian Herbert")
        .text(b"\xa9wrt", "Scott Brick")
        .text(b"\xa9gen", "Science Fiction; Classics")
        .text(b"asin", "B002V1A0WE")
        .free("com.pilabor.tone", "AUDIBLE_ASIN", "B002V1A0WE")
        .free("com.pilabor.tone", "SERIES", "Dune Chronicles")
        .free("com.pilabor.tone", "PART", "1")
        .free("com.pilabor.tone", "SUBTITLE", "Book One")
        .free("com.pilabor.tone", "PUBLISHER", "Macmillan")
        .free("com.pilabor.tone", "LANGUAGE", "english")
        .cover(jpeg(40, 40))
        .build();
    let path = dir.write("Dune [B002V1A0WE].m4b", &bytes);
    let t = read(&path, true).unwrap();
    assert_eq!(t.title.as_deref(), Some("Dune"));
    assert_eq!(t.authors, ["Frank Herbert", "Brian Herbert"]);
    assert_eq!(t.narrators, ["Scott Brick"]);
    assert_eq!(t.genres, ["Science Fiction", "Classics"]);
    assert_eq!(t.asin.as_deref(), Some("B002V1A0WE"));
    assert_eq!(t.series.as_deref(), Some("Dune Chronicles"));
    assert_eq!(t.series_index, Some(1.0));
    assert_eq!(t.subtitle.as_deref(), Some("Book One"));
    assert_eq!(t.publisher.as_deref(), Some("Macmillan"));
    assert_eq!(t.language.as_deref(), Some("english"));
    assert_eq!(t.duration_ms, 3_723_000);
    assert!(t.cover.is_some());
    assert!(read(&path, false).unwrap().cover.is_none());
}

#[test]
fn freeform_asin_is_used_when_atom_is_absent() {
    let dir = Dir::new();
    let bytes = M4b::new(1000)
        .text(b"\xa9nam", "X")
        .free("com.pilabor.tone", "AUDIBLE_ASIN", "b002v1a0we")
        .track(7)
        .build();
    let t = read(&dir.write("x.m4b", &bytes), false).unwrap();
    assert_eq!(t.asin.as_deref(), Some("B002V1A0WE"));
    assert_eq!(t.track, Some(7));
}

#[test]
fn untagged_m4b_still_has_duration() {
    let dir = Dir::new();
    let t = read(&dir.write("x.m4b", &M4b::new(5000).build()), true).unwrap();
    assert_eq!(t.duration_ms, 5000);
    assert!(t.title.is_none() && t.asin.is_none() && t.authors.is_empty());
}

#[test]
fn reads_mp3_frames_and_user_text() {
    let dir = Dir::new();
    let bytes = Mp3::new(20)
        .text(b"TIT2", "Chapter 1")
        .text(b"TALB", "Dune")
        .text(b"TPE1", "Frank Herbert")
        .text(b"TCOM", "Scott Brick")
        .text(b"TRCK", "3/40")
        .user("AUDIBLE_ASIN", "B002V1A0WE")
        .user("SERIES", "Dune Chronicles")
        .user("PART", "1")
        .build();
    let t = read(&dir.write("x.mp3", &bytes), false).unwrap();
    assert_eq!(t.title.as_deref(), Some("Chapter 1"));
    assert_eq!(t.album.as_deref(), Some("Dune"));
    assert_eq!(t.authors, ["Frank Herbert"]);
    assert_eq!(t.narrators, ["Scott Brick"]);
    assert_eq!(t.track, Some(3));
    assert_eq!(t.asin.as_deref(), Some("B002V1A0WE"));
    assert_eq!(t.series.as_deref(), Some("Dune Chronicles"));
    assert_eq!(t.series_index, Some(1.0));
    assert!(
        (19_000..=21_500).contains(&t.duration_ms),
        "{}",
        t.duration_ms
    );
}

const CHAPTERS: [&str; 3] = ["Opening Credits", "Kapitel 1", "Epilogue"];

fn dune() -> M4b {
    M4b::new(3_723_000)
        .text(b"\xa9nam", "Dune")
        .text(b"\xa9alb", "Dune")
        .text(b"\xa9cmt", "A desert planet.")
        .text(b"\xa9ART", "Frank Herbert")
        .free("com.pilabor.tone", "AUDIBLE_ASIN", "B002V1A0WE")
}

fn assert_dune(t: &shelfmark_audio::tags::FileTags) {
    assert_eq!(t.title.as_deref(), Some("Dune"));
    assert_eq!(t.album.as_deref(), Some("Dune"));
    assert_eq!(t.description.as_deref(), Some("A desert planet."));
    assert_eq!(t.authors, ["Frank Herbert"]);
    assert_eq!(t.asin.as_deref(), Some("B002V1A0WE"));
    assert_eq!(t.duration_ms, 3_723_000);
}

#[test]
fn chapter_track_tags_do_not_replace_the_book_tags() {
    let dir = Dir::new();
    let bytes = dune().chapters(&CHAPTERS).build();
    let t = read(&dir.write("Dune [B002V1A0WE].m4b", &bytes), false).unwrap();
    assert_dune(&t);
}

#[test]
fn chapter_track_tags_are_ignored_wherever_the_file_tags_sit() {
    let dir = Dir::new();
    for bytes in [
        dune().chapters(&CHAPTERS).tags_first().build(),
        dune().chapters(&CHAPTERS).moov_last().build(),
        dune().chapters(&CHAPTERS).tags_first().moov_last().build(),
    ] {
        let t = read(&dir.write("x.m4b", &bytes), false).unwrap();
        assert_dune(&t);
    }
}

#[test]
fn chapter_names_are_not_a_fallback_for_missing_book_tags() {
    let dir = Dir::new();
    for bytes in [
        M4b::new(5000).chapters(&CHAPTERS).build(),
        M4b::new(5000).chapters(&CHAPTERS).no_tags().build(),
    ] {
        let t = read(&dir.write("x.m4b", &bytes), true).unwrap();
        assert_eq!(t.duration_ms, 5000);
        assert!(t.title.is_none() && t.album.is_none() && t.description.is_none());
        assert!(t.authors.is_empty() && t.cover.is_none());
    }
}

#[test]
fn chapter_track_does_not_hide_the_cover_or_the_track_number() {
    let dir = Dir::new();
    let bytes = dune()
        .chapters(&CHAPTERS)
        .cover(jpeg(40, 40))
        .track(2)
        .build();
    let path = dir.write("x.m4b", &bytes);
    let t = read(&path, true).unwrap();
    assert_dune(&t);
    assert!(t.cover.is_some());
    assert_eq!(t.track, Some(2));
    assert!(read(&path, false).unwrap().cover.is_none());
}

#[test]
fn m4a_and_mp4_extensions_get_the_same_treatment() {
    let dir = Dir::new();
    let bytes = dune().chapters(&CHAPTERS).build();
    for name in ["x.m4a", "x.mp4", "X.M4B"] {
        assert_dune(&read(&dir.write(name, &bytes), false).unwrap());
    }
}

fn box_at(bytes: &[u8], name: &[u8; 4]) -> usize {
    bytes.windows(4).position(|w| w == name).unwrap() - 4
}

fn put_size(bytes: &mut [u8], at: usize, size: u32) {
    bytes[at..at + 4].copy_from_slice(&size.to_be_bytes());
}

#[test]
fn tags_are_found_in_boxes_with_64_bit_or_open_ended_sizes() {
    let dir = Dir::new();
    let plain = M4b::new(1000).text(b"\xa9nam", "Dune").build();
    let (moov, udta) = (box_at(&plain, b"moov"), box_at(&plain, b"udta"));
    let udta_size = u32::from_be_bytes(plain[udta..udta + 4].try_into().unwrap());
    let moov_size = u32::from_be_bytes(plain[moov..moov + 4].try_into().unwrap());
    let mut wide = plain[..udta].to_vec();
    wide.extend_from_slice(&1u32.to_be_bytes());
    wide.extend_from_slice(b"udta");
    wide.extend_from_slice(&(u64::from(udta_size) + 8).to_be_bytes());
    wide.extend_from_slice(&plain[udta + 8..]);
    put_size(&mut wide, moov, moov_size + 8);
    let t = read(&dir.write("wide.m4b", &wide), false).unwrap();
    assert_eq!(t.title.as_deref(), Some("Dune"));

    let mut open_udta = plain.clone();
    put_size(&mut open_udta, udta, 0);
    let t = read(&dir.write("open-udta.m4b", &open_udta), false).unwrap();
    assert_eq!(t.title.as_deref(), Some("Dune"));

    let mut open_moov = M4b::new(1000).text(b"\xa9nam", "Dune").moov_last().build();
    let at = box_at(&open_moov, b"moov");
    put_size(&mut open_moov, at, 0);
    let t = read(&dir.write("open-moov.m4b", &open_moov), false).unwrap();
    assert_eq!(t.title.as_deref(), Some("Dune"));
}

#[test]
fn corrupt_files_are_errors() {
    let dir = Dir::new();
    assert!(read(&dir.write("bad.m4b", b"not an mp4 at all"), false).is_err());
    assert!(read(&dir.path().join("missing.m4b"), false).is_err());
}
