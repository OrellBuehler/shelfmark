mod common;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use common::*;
use shelfmark_aax::{Error, decrypt, read_chapters};

fn run(src: &std::path::Path, dest: &std::path::Path) -> shelfmark_aax::Result<()> {
    decrypt(src, dest, &KEY, &IV, &AtomicBool::new(false), &|_, _| {})
}

fn has(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn check_chapters(path: &std::path::Path, built: &Built) {
    let chapters = read_chapters(path).unwrap();
    assert_eq!(chapters.len(), built.chapters.len());
    for (got, want) in chapters.iter().zip(&built.chapters) {
        assert_eq!(got.title, want.0);
        assert!(
            got.start_ms.abs_diff(want.1) <= 2,
            "{} {}",
            got.start_ms,
            want.1
        );
        assert!(got.length_ms.abs_diff(want.2) <= 2);
    }
}

#[test]
fn decrypts_every_layout() {
    for moov_first in [true, false] {
        for wide in [false, true] {
            for big_mdat in [false, true] {
                let spec = Spec {
                    moov_first,
                    wide,
                    big_mdat,
                    ..Spec::default()
                };
                let (_dir, out, built) = decrypt_built(&spec);
                let label = format!("moov_first={moov_first} wide={wide} big_mdat={big_mdat}");
                let bytes = std::fs::read(&out).unwrap();
                assert_eq!(samples(&bytes, b"soun"), built.plain, "{label}");
                assert_eq!(samples(&bytes, b"text"), built.text, "{label}");
                let names: Vec<[u8; 4]> = boxes(&bytes).iter().map(|b| b.name).collect();
                assert_eq!(names, [*b"ftyp", *b"moov", *b"free", *b"mdat"], "{label}");
                assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1, "{label}");
                check_chapters(&out, &built);
            }
        }
    }
}

#[test]
fn rewrites_the_headers_like_aaxclean() {
    let (_dir, out, built) = decrypt_built(&Spec::default());
    let bytes = std::fs::read(&out).unwrap();
    let ftyp = boxes(&bytes)[0].end;
    assert_eq!(&bytes[8..12], b"isom");
    assert_eq!(&bytes[12..16], &0x200u32.to_be_bytes());
    assert_eq!(&bytes[16..ftyp], b"iso2mp41M4A M4B ");
    let stsd = path(
        track(moov_of(&bytes), b"soun").unwrap(),
        &[b"mdia", b"minf", b"stbl", b"stsd"],
    )
    .unwrap();
    assert!(has(stsd, b"mp4a"));
    assert!(!has(stsd, b"aavd"));
    assert!(!has(stsd, b"free"));
    assert!(has(stsd, &[5, 2, 0x13, 0x90]));
    let at = stsd
        .windows(5)
        .position(|w| w == [0x40, 0x15, 0, 0, 0])
        .unwrap();
    let total: usize = built.plain.iter().map(Vec::len).sum();
    let media = (built.plain.len() as u64 - 1) * 1024 + 512;
    let avg = (total as u64 * 8 * u64::from(SCALE) / media) as u32;
    assert_eq!(
        u32::from_be_bytes(stsd[at + 9..at + 13].try_into().unwrap()),
        avg
    );
    assert!(u32::from_be_bytes(stsd[at + 5..at + 9].try_into().unwrap()) >= avg);
    let ilst = read_ilst(&bytes);
    assert!(ilst.iter().any(|(n, _)| n == b"\xa9nam"));
}

#[test]
fn keeps_the_source_untouched() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    run(&src, &dir.path().join("a.m4b")).unwrap();
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
}

#[test]
fn fixes_a_wrong_media_duration() {
    let spec = Spec {
        mdhd_duration: Some(1000),
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1);
}

#[test]
fn reports_progress() {
    let built = build(&Spec {
        samples: 3000,
        ..Spec::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let calls = std::sync::Mutex::new(Vec::new());
    decrypt(
        &src,
        &dir.path().join("a.m4b"),
        &KEY,
        &IV,
        &AtomicBool::new(false),
        &|done, total| calls.lock().unwrap().push((done, total)),
    )
    .unwrap();
    let calls = calls.into_inner().unwrap();
    assert!(calls.len() >= 3);
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));
    let last = calls.last().unwrap();
    assert_eq!(last.0, last.1);
}

#[test]
fn cancel_before_start_leaves_nothing() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    let err = decrypt(&src, &dest, &KEY, &IV, &AtomicBool::new(true), &|_, _| {}).unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert!(!dest.exists());
}

#[test]
fn cancel_midway_removes_the_partial_file() {
    let built = build(&Spec {
        samples: 3000,
        ..Spec::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    let cancel = AtomicBool::new(false);
    let calls = AtomicU32::new(0);
    let err = decrypt(&src, &dest, &KEY, &IV, &cancel, &|_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        cancel.store(true, Ordering::SeqCst);
    })
    .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!dest.exists());
}

#[test]
fn a_wrong_key_is_detected() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    for byte in 0..16 {
        let mut key = KEY;
        key[byte] ^= 1;
        let err = decrypt(&src, &dest, &key, &IV, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
        assert!(matches!(err, Error::WrongKey), "key byte {byte}");
        assert!(!dest.exists());
    }
}

#[test]
fn an_iv_that_breaks_the_start_of_every_frame_is_detected() {
    let flips: [(u8, usize, u8, &str); 6] = [
        (2, 0, 0xc0, "a stereo frame starting with the end marker"),
        (2, 1, 0x80, "the reserved bit of a stereo frame"),
        (2, 2, 0x20, "the prediction flag of a stereo frame"),
        (1, 1, 0x01, "the reserved bit of a mono frame"),
        (1, 3, 0x40, "the prediction flag of a mono frame"),
        (1, 0, 0x20, "a mono frame starting as a pair"),
    ];
    for (channels, byte, mask, what) in flips {
        let built = build(&Spec {
            channels,
            ..Spec::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let src = write_file(dir.path(), "a.aaxc", &built.bytes);
        let dest = dir.path().join("a.m4b");
        let run =
            |iv: &[u8; 16]| decrypt(&src, &dest, &KEY, iv, &AtomicBool::new(false), &|_, _| {});
        let mut iv = IV;
        iv[byte] ^= mask;
        let err = run(&iv).unwrap_err();
        assert!(matches!(err, Error::WrongKey), "{what}: {err}");
        assert!(!dest.exists());
        run(&IV).unwrap();
    }
}

#[test]
fn most_random_ivs_are_detected_but_not_all() {
    for channels in [1, 2] {
        let (dir, src, _built) = source(&Spec {
            channels,
            ..Spec::default()
        });
        let dest = dir.path().join("a.m4b");
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut detected = 0;
        for _ in 0..200 {
            let mut iv = [0u8; 16];
            for byte in &mut iv {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *byte = (state >> 24) as u8;
            }
            match decrypt(&src, &dest, &KEY, &iv, &AtomicBool::new(false), &|_, _| {}) {
                Err(Error::WrongKey) => detected += 1,
                Ok(()) => std::fs::remove_file(&dest).unwrap(),
                Err(err) => panic!("{err}"),
            }
        }
        assert!(
            (140..200).contains(&detected),
            "{channels} channels: {detected}"
        );
    }
}

#[test]
fn an_iv_change_in_the_unparsed_part_of_the_frame_is_not_noticed() {
    let (dir, src, built) = source(&Spec::default());
    let dest = dir.path().join("a.m4b");
    let mut iv = IV;
    iv[15] ^= 0x01;
    decrypt(&src, &dest, &KEY, &iv, &AtomicBool::new(false), &|_, _| {}).unwrap();
    let bytes = std::fs::read(&dest).unwrap();
    assert_ne!(samples(&bytes, b"soun"), built.plain);
}

#[test]
fn rejects_other_files_without_touching_dest() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.m4b");
    std::fs::write(&dest, b"keep").unwrap();
    let plain = build(&Spec {
        encrypted: false,
        brand: *b"M4B ",
        ..Spec::default()
    });
    let src = write_file(dir.path(), "plain.m4b", &plain.bytes);
    assert!(matches!(run(&src, &dest), Err(Error::NotAaxc(_))));
    let old = build(&Spec {
        brand: *b"aax ",
        adrm: true,
        ..Spec::default()
    });
    let src = write_file(dir.path(), "old.aax", &old.bytes);
    assert!(matches!(run(&src, &dest), Err(Error::OldAax)));
    let hidden = build(&Spec {
        adrm: true,
        ..Spec::default()
    });
    let src = write_file(dir.path(), "hidden.aaxc", &hidden.bytes);
    assert!(matches!(run(&src, &dest), Err(Error::OldAax)));
    let src = write_file(dir.path(), "text.txt", b"this is not an mp4 file at all");
    assert!(matches!(run(&src, &dest), Err(Error::NotAaxc(_))));
    let src = write_file(dir.path(), "empty.aaxc", b"");
    assert!(matches!(run(&src, &dest), Err(Error::NotAaxc(_))));
    let good = build(&Spec::default());
    let cut = &good.bytes[..good.bytes.len() / 2];
    let src = write_file(dir.path(), "cut.aaxc", cut);
    assert!(matches!(run(&src, &dest), Err(Error::Corrupt(_))));
    assert!(matches!(
        run(&dir.path().join("missing.aaxc"), &dest),
        Err(Error::Io(_))
    ));
    assert_eq!(std::fs::read(&dest).unwrap(), b"keep");
}

#[test]
fn refuses_to_overwrite_the_source() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    assert!(matches!(run(&src, &src), Err(Error::Invalid(_))));
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
}

#[test]
fn removes_a_partial_file_when_the_audio_is_corrupt() {
    let mut built = build(&Spec::default());
    let at = built.bytes.len() - 5;
    built.bytes.truncate(at);
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    assert!(run(&src, &dest).is_err());
    assert!(!dest.exists());
}

#[test]
fn chapter_names_do_not_leak_into_the_file_tags() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    let file = open(&out);
    let ilst = file.ilst().unwrap();
    assert_eq!(
        fourcc_text(ilst, b"\xa9nam").as_deref(),
        Some("Broken Angels (Unabridged)")
    );
    assert_eq!(
        fourcc_text(ilst, b"\xa9cmt").as_deref(),
        Some("Original description")
    );
    assert_eq!(
        ilst.get(&lofty::mp4::AtomIdent::Fourcc(*b"\xa9nam"))
            .unwrap()
            .data()
            .count(),
        1
    );
}

fn source(spec: &Spec) -> (tempfile::TempDir, std::path::PathBuf, Built) {
    let built = build(spec);
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "book.aaxc", &built.bytes);
    (dir, src, built)
}

fn listing(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn be64(bytes: &[u8]) -> u64 {
    u64::from_be_bytes(bytes[..8].try_into().unwrap())
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

const STBL: [&[u8; 4]; 5] = [b"moov", b"trak", b"mdia", b"minf", b"stbl"];

fn audio_table(name: &'static [u8; 4]) -> Vec<&'static [u8; 4]> {
    let mut path = STBL.to_vec();
    path.push(name);
    path
}

#[test]
fn a_media_duration_beyond_32_bits_gets_a_version_1_mdhd() {
    let spec = Spec {
        delta: Some(22_000_000),
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let media = 200u64 * 22_000_000;
    assert!(media > u64::from(u32::MAX));
    let bytes = std::fs::read(&out).unwrap();
    let moov = moov_of(&bytes);
    let audio = track(moov, b"soun").unwrap();
    let mdhd = path(audio, &[b"mdia", b"mdhd"]).unwrap();
    assert_eq!(mdhd[0], 1);
    assert_eq!(be32(&mdhd[20..]), SCALE);
    assert_eq!(be64(&mdhd[24..]), media);
    let movie = media * 1000 / u64::from(SCALE);
    assert_eq!(be32(&child(audio, b"tkhd").unwrap()[20..]) as u64, movie);
    assert_eq!(be32(&child(moov, b"mvhd").unwrap()[16..]) as u64, movie);
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    assert_eq!(samples(&bytes, b"text"), built.text);
    assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1);
}

#[test]
fn every_header_that_overflows_is_upgraded_to_version_1() {
    let spec = Spec {
        delta: Some(1_000_000_000),
        ..Spec::default()
    };
    let (_dir, out, _built) = decrypt_built(&spec);
    let media = 200u64 * 1_000_000_000;
    let movie = media * 1000 / u64::from(SCALE);
    assert!(movie > u64::from(u32::MAX));
    let bytes = std::fs::read(&out).unwrap();
    let moov = moov_of(&bytes);
    let audio = track(moov, b"soun").unwrap();
    let mdhd = path(audio, &[b"mdia", b"mdhd"]).unwrap();
    assert_eq!((mdhd[0], be64(&mdhd[24..])), (1, media));
    let tkhd = child(audio, b"tkhd").unwrap();
    assert_eq!(
        (tkhd[0], be32(&tkhd[20..]), be64(&tkhd[28..])),
        (1, 1, movie)
    );
    let mvhd = child(moov, b"mvhd").unwrap();
    assert_eq!(
        (mvhd[0], be32(&mvhd[20..]), be64(&mvhd[24..])),
        (1, 1000, movie)
    );
    assert_eq!(be32(&mvhd[mvhd.len() - 4..]), 3);
    assert_eq!(mvhd.len(), 112);
}

#[test]
fn version_1_headers_survive_decrypting() {
    let spec = Spec {
        v1: true,
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let bytes = std::fs::read(&out).unwrap();
    let moov = moov_of(&bytes);
    let audio = track(moov, b"soun").unwrap();
    assert_eq!(path(audio, &[b"mdia", b"mdhd"]).unwrap()[0], 1);
    assert_eq!(child(audio, b"tkhd").unwrap()[0], 1);
    assert_eq!(child(moov, b"mvhd").unwrap()[0], 1);
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1);
    check_chapters(&out, &built);
}

#[test]
fn a_wrong_duration_in_a_version_1_header_is_fixed_in_place() {
    let spec = Spec {
        v1: true,
        mdhd_duration: Some(1000),
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let bytes = std::fs::read(&out).unwrap();
    let audio = track(moov_of(&bytes), b"soun").unwrap();
    let mdhd = path(audio, &[b"mdia", b"mdhd"]).unwrap();
    assert_eq!(mdhd[0], 1);
    assert_eq!(be64(&mdhd[24..]), (200 - 1) * 1024 + 512);
    assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1);
}

#[test]
fn a_zero_sample_duration_sum_leaves_the_durations_alone() {
    let spec = Spec {
        delta: Some(0),
        mdhd_duration: Some(1000),
        ..Spec::default()
    };
    let (_dir, out, _built) = decrypt_built(&spec);
    let bytes = std::fs::read(&out).unwrap();
    let audio = track(moov_of(&bytes), b"soun").unwrap();
    assert_eq!(be32(&path(audio, &[b"mdia", b"mdhd"]).unwrap()[16..]), 1000);
}

#[test]
fn an_audio_track_without_chunk_offsets_is_corrupt() {
    for wide in [false, true] {
        for missing in [false, true] {
            let name: &'static [u8; 4] = if wide { b"co64" } else { b"stco" };
            let (dir, src, built) = source(&Spec {
                wide,
                ..Spec::default()
            });
            let mut bytes = built.bytes.clone();
            let table = locate(&bytes, &audio_table(name)).unwrap();
            if missing {
                bytes[table.start + 4..table.start + 8].copy_from_slice(b"skip");
            } else {
                bytes[table.data + 4..table.data + 8].copy_from_slice(&[0; 4]);
            }
            std::fs::write(&src, &bytes).unwrap();
            let dest = dir.path().join("book.m4b");
            let err = run(&src, &dest).unwrap_err();
            let label = format!("missing={missing} wide={wide}");
            assert!(matches!(err, Error::Corrupt(_)), "{label}: {err}");
            assert_eq!(listing(dir.path()), ["book.aaxc"], "{label}");
        }
    }
}

#[test]
fn an_existing_destination_is_never_touched() {
    let (dir, src, _built) = source(&Spec::default());
    let dest = dir.path().join("book.m4b");
    std::fs::write(&dest, b"keep").unwrap();
    assert!(matches!(run(&src, &dest), Err(Error::Invalid(_))));
    assert_eq!(std::fs::read(&dest).unwrap(), b"keep");
    assert_eq!(listing(dir.path()), ["book.aaxc", "book.m4b"]);
}

#[test]
fn a_failed_second_run_keeps_the_first_output() {
    let (dir, src, built) = source(&Spec::default());
    let dest = dir.path().join("book.m4b");
    run(&src, &dest).unwrap();
    let first = std::fs::read(&dest).unwrap();
    let mut key = KEY;
    key[0] ^= 0xff;
    let err = decrypt(&src, &dest, &key, &IV, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
    assert!(matches!(err, Error::Invalid(_) | Error::WrongKey));
    assert_eq!(std::fs::read(&dest).unwrap(), first);
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
    assert_eq!(listing(dir.path()), ["book.aaxc", "book.m4b"]);
}

#[test]
fn the_output_is_written_to_a_hidden_temp_file_and_renamed() {
    let (dir, src, built) = source(&Spec {
        samples: 3000,
        ..Spec::default()
    });
    let dest = dir.path().join("book.m4b");
    let seen = std::sync::Mutex::new(Vec::new());
    decrypt(
        &src,
        &dest,
        &KEY,
        &IV,
        &AtomicBool::new(false),
        &|done, total| {
            if done < total {
                seen.lock().unwrap().push(listing(dir.path()));
            }
        },
    )
    .unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(!seen.is_empty());
    for names in &seen {
        assert_eq!(names, &[".book.m4b.tmp", "book.aaxc"]);
    }
    assert_eq!(listing(dir.path()), ["book.aaxc", "book.m4b"]);
    let bytes = std::fs::read(&dest).unwrap();
    assert_eq!(samples(&bytes, b"soun"), built.plain);
}

#[test]
fn errors_and_cancels_remove_only_the_temp_file() {
    let (dir, src, built) = source(&Spec {
        samples: 3000,
        ..Spec::default()
    });
    let dest = dir.path().join("book.m4b");
    let cancel = AtomicBool::new(false);
    let err = decrypt(&src, &dest, &KEY, &IV, &cancel, &|_, _| {
        cancel.store(true, Ordering::SeqCst)
    })
    .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert_eq!(listing(dir.path()), ["book.aaxc"]);
    let mut key = KEY;
    key[5] ^= 0x40;
    let err = decrypt(&src, &dest, &key, &IV, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
    assert!(matches!(err, Error::WrongKey));
    assert_eq!(listing(dir.path()), ["book.aaxc"]);
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
}

#[test]
fn a_source_named_like_the_temp_file_is_not_clobbered() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), ".book.m4b.tmp", &built.bytes);
    let dest = dir.path().join("book.m4b");
    assert!(matches!(run(&src, &dest), Err(Error::Invalid(_))));
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
    assert!(!dest.exists());
}

#[test]
fn progress_and_cancel_work_inside_a_single_chunk() {
    let spec = Spec {
        samples: 3000,
        one_chunk: true,
        ..Spec::default()
    };
    let (dir, src, built) = source(&spec);
    let dest = dir.path().join("book.m4b");
    let calls = std::sync::Mutex::new(Vec::new());
    decrypt(
        &src,
        &dest,
        &KEY,
        &IV,
        &AtomicBool::new(false),
        &|done, total| calls.lock().unwrap().push((done, total)),
    )
    .unwrap();
    let calls = calls.into_inner().unwrap();
    assert!(calls.len() >= 3, "{calls:?}");
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));
    let bytes = std::fs::read(&dest).unwrap();
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    std::fs::remove_file(&dest).unwrap();
    let cancel = AtomicBool::new(false);
    let count = AtomicU32::new(0);
    let err = decrypt(&src, &dest, &KEY, &IV, &cancel, &|_, _| {
        count.fetch_add(1, Ordering::SeqCst);
        cancel.store(true, Ordering::SeqCst);
    })
    .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(listing(dir.path()), ["book.aaxc"]);
}

#[test]
fn chunks_without_samples_are_skipped() {
    let spec = Spec {
        empty_chunks: true,
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    assert_eq!(samples(&bytes, b"text"), built.text);
    check_chapters(&out, &built);
}

#[test]
fn descriptors_with_multi_byte_lengths_are_patched() {
    let spec = Spec {
        long_esds: true,
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let bytes = std::fs::read(&out).unwrap();
    let stsd = path(
        track(moov_of(&bytes), b"soun").unwrap(),
        &[b"mdia", b"minf", b"stbl", b"stsd"],
    )
    .unwrap();
    assert!(has(stsd, &[5, 0x80, 0x80, 0x80, 2, 0x13, 0x90]));
    let at = stsd
        .windows(5)
        .position(|w| w == [0x40, 0x15, 0, 0, 0])
        .unwrap();
    assert_eq!(be32(&stsd[at + 5..]), 38627);
    assert_eq!(be32(&stsd[at + 9..]), 30362);
    assert_eq!(samples(&bytes, b"soun"), built.plain);
}

#[test]
fn the_max_bitrate_follows_the_busiest_second() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    let bytes = std::fs::read(&out).unwrap();
    let stsd = path(
        track(moov_of(&bytes), b"soun").unwrap(),
        &[b"mdia", b"minf", b"stbl", b"stsd"],
    )
    .unwrap();
    let at = stsd
        .windows(5)
        .position(|w| w == [0x40, 0x15, 0, 0, 0])
        .unwrap();
    assert_eq!(be32(&stsd[at + 5..]), 38627);
    assert_eq!(be32(&stsd[at + 9..]), 30362);
}

#[test]
fn compact_sample_sizes_are_supported() {
    let small = |sizes: &[usize]| Some(aac_frames(2, sizes));
    let cases = [
        (16, None),
        (
            8,
            small(&[1, 5, 15, 16, 17, 31, 32, 33, 100, 200, 255, 48, 2]),
        ),
        (4, small(&[1, 5, 15, 2, 3, 7, 9, 15, 1, 4, 6])),
    ];
    for (field, frames) in cases {
        let spec = Spec {
            compact: Some(field),
            frames,
            ..Spec::default()
        };
        let (_dir, out, built) = decrypt_built(&spec);
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(samples(&bytes, b"soun"), built.plain, "field size {field}");
        check_chapters(&out, &built);
    }
}

#[test]
fn a_chunk_offset_near_the_end_of_the_address_space_is_corrupt() {
    let (dir, src, built) = source(&Spec {
        wide: true,
        ..Spec::default()
    });
    let mut bytes = built.bytes.clone();
    let table = locate(&bytes, &audio_table(b"co64")).unwrap();
    bytes[table.data + 8..table.data + 16].copy_from_slice(&(u64::MAX - 5).to_be_bytes());
    std::fs::write(&src, &bytes).unwrap();
    let dest = dir.path().join("book.m4b");
    assert!(matches!(run(&src, &dest), Err(Error::Corrupt(_))));
    assert_eq!(listing(dir.path()), ["book.aaxc"]);
}

#[test]
fn a_box_that_ends_inside_its_own_header_is_corrupt_not_io() {
    let (dir, src, built) = source(&Spec::default());
    let mut bytes = built.bytes.clone();
    bytes.extend_from_slice(&[0, 0, 0, 1, b'f', b'r', b'e', b'e']);
    std::fs::write(&src, &bytes).unwrap();
    let dest = dir.path().join("book.m4b");
    assert!(matches!(run(&src, &dest), Err(Error::Corrupt(_))));
}

fn nested(depth: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 * (depth + 1));
    for level in 0..depth {
        out.extend_from_slice(&((8 * (depth - level + 1)) as u32).to_be_bytes());
        out.extend_from_slice(b"trak");
    }
    out.extend_from_slice(&atom(b"free", &[]));
    out
}

#[test]
fn deeply_nested_boxes_are_corrupt_not_a_stack_overflow() {
    let spec = Spec {
        moov_first: false,
        ..Spec::default()
    };
    let (dir, src, built) = source(&spec);
    let mut bytes = built.bytes.clone();
    let moov = locate(&bytes, &[b"moov"]).unwrap();
    let deep = nested(50_000);
    let size = (moov.end - moov.start + deep.len()) as u32;
    bytes[moov.start..moov.start + 4].copy_from_slice(&size.to_be_bytes());
    bytes.splice(moov.end..moov.end, deep.iter().copied());
    std::fs::write(&src, &bytes).unwrap();
    let dest = dir.path().join("book.m4b");
    assert!(matches!(run(&src, &dest), Err(Error::Corrupt(_))));
    let m4b = write_file(dir.path(), "deep.m4b", &bytes);
    assert!(matches!(read_chapters(&m4b), Err(Error::Corrupt(_))));
    let tags = shelfmark_aax::Tags {
        title: "x".into(),
        ..Default::default()
    };
    assert!(matches!(
        shelfmark_aax::write_tags(&m4b, &tags),
        Err(Error::Corrupt(_))
    ));
    let chapter = shelfmark_aax::Chapter {
        title: "x".into(),
        start_ms: 0,
        length_ms: 1,
    };
    assert!(matches!(
        shelfmark_aax::write_chapters(&m4b, &[chapter]),
        Err(Error::Corrupt(_))
    ));
    assert_eq!(std::fs::read(&m4b).unwrap(), bytes);
}

#[test]
fn a_tiny_meta_box_never_panics() {
    for len in 0..12 {
        for inside_udta in [true, false] {
            let spec = Spec {
                moov_first: false,
                encrypted: false,
                brand: *b"M4B ",
                ..Spec::default()
            };
            let built = build(&spec);
            let mut bytes = built.bytes.clone();
            let meta = atom(b"meta", &vec![0x11; len]);
            if inside_udta {
                splice(&mut bytes, &[b"moov", b"udta"], &atom(b"udta", &meta));
            } else {
                splice(&mut bytes, &[b"moov", b"udta"], &meta);
            }
            let dir = tempfile::tempdir().unwrap();
            let m4b = write_file(dir.path(), "tiny.m4b", &bytes);
            let label = format!("len={len} inside_udta={inside_udta}");
            let tags = shelfmark_aax::Tags {
                title: "x".into(),
                ..Default::default()
            };
            let chapter = shelfmark_aax::Chapter {
                title: "x".into(),
                start_ms: 0,
                length_ms: 1,
            };
            let results = [
                read_chapters(&m4b).map(|_| ()),
                shelfmark_aax::write_chapters(&m4b, &[chapter]),
                shelfmark_aax::write_tags(&m4b, &tags),
            ];
            for result in &results {
                if let Err(err) = result {
                    assert!(matches!(err, Error::Corrupt(_)), "{label}: {err}");
                }
            }
            if !inside_udta && len < 4 {
                assert!(results.iter().all(Result::is_err), "{label}");
            }
        }
    }
}
