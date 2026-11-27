mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use common::*;
use shelfmark_aax::{Chapter, Tags, decrypt, read_chapters, write_chapters, write_tags};

const MUTATIONS: usize = 1000;

fn rounds() -> usize {
    std::env::var("AAX_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(MUTATIONS)
}

fn scratch() -> tempfile::TempDir {
    tempfile::tempdir_in("/dev/shm")
        .or_else(|_| tempfile::tempdir())
        .unwrap()
}
const INTERESTING: [u64; 18] = [
    0,
    1,
    2,
    3,
    4,
    8,
    12,
    16,
    0x7f,
    0x80,
    0xff,
    0xffff,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_fffe,
    0xffff_ffff,
    0x7fff_ffff_ffff_ffff,
    u64::MAX,
];
const EXTREME: [u64; 8] = [
    0,
    1,
    0xffff_ffff,
    0x1_0000_0000,
    1 << 63,
    u64::MAX - 7,
    u64::MAX - 1,
    u64::MAX,
];
const CONTAINERS: [&[u8; 4]; 10] = [
    b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"dinf", b"udta", b"meta", b"ilst",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
}

const TABLES: [&[u8; 4]; 10] = [
    b"stco", b"co64", b"stsz", b"stz2", b"stsc", b"stts", b"mdhd", b"tkhd", b"mvhd", b"chap",
];

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
    parent: Option<usize>,
    table: bool,
}

fn spans(buf: &[u8], from: usize, to: usize, parent: Option<usize>, out: &mut Vec<Span>) {
    let mut pos = from;
    while pos + 8 <= to && out.len() < 400 {
        let mut size = u32::from_be_bytes(buf[pos..pos + 4].try_into().unwrap()) as usize;
        let mut head = 8;
        if size == 1 && pos + 16 <= to {
            size = u64::from_be_bytes(buf[pos + 8..pos + 16].try_into().unwrap()) as usize;
            head = 16;
        }
        if size < head || size > to - pos {
            return;
        }
        let name: [u8; 4] = buf[pos + 4..pos + 8].try_into().unwrap();
        out.push(Span {
            start: pos,
            end: pos + size,
            parent,
            table: TABLES.contains(&&name),
        });
        let id = out.len() - 1;
        if CONTAINERS.contains(&&name) {
            let inner = if &name == b"meta" { head + 4 } else { head };
            if inner <= size {
                spans(buf, pos + inner, pos + size, Some(id), out);
            }
        }
        pos += size;
    }
}

fn resize_ancestors(buf: &mut [u8], all: &[Span], of: usize, delta: i64) {
    let mut at = all[of].parent;
    while let Some(id) = at {
        let start = all[id].start;
        let size = u32::from_be_bytes(buf[start..start + 4].try_into().unwrap());
        let size = (i64::from(size) + delta) as u32;
        buf[start..start + 4].copy_from_slice(&size.to_be_bytes());
        at = all[id].parent;
    }
}

fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut buf = base.to_vec();
    let mut all = Vec::new();
    spans(&buf, 0, buf.len(), None, &mut all);
    let header = all
        .iter()
        .find(|s| &base[s.start + 4..s.start + 8] == b"moov")
        .map_or(buf.len(), |s| s.end);
    let total = buf.len();
    let spot = |rng: &mut Rng, width: usize| {
        let limit = if rng.below(4) == 0 { total } else { header };
        rng.below(limit.saturating_sub(width).max(1))
    };
    match rng.below(9) {
        0 => {
            for _ in 0..1 + rng.below(3) {
                let at = spot(rng, 1);
                buf[at] ^= 1 << rng.below(8);
            }
        }
        1 => {
            let at = spot(rng, 4);
            let value = INTERESTING[rng.below(INTERESTING.len())] as u32;
            buf[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        2 => {
            let at = spot(rng, 8);
            let value = EXTREME[rng.below(EXTREME.len())];
            buf[at..at + 8].copy_from_slice(&value.to_be_bytes());
        }
        3 if !all.is_empty() => {
            let span = all[rng.below(all.len())];
            let size = match rng.below(3) {
                0 => INTERESTING[rng.below(INTERESTING.len())] as u32,
                1 => (span.end - span.start) as u32 + rng.below(40) as u32,
                _ => (span.end - span.start).saturating_sub(rng.below(40)) as u32,
            };
            buf[span.start..span.start + 4].copy_from_slice(&size.to_be_bytes());
        }
        7 | 8 if !all.is_empty() => {
            let tables: Vec<Span> = all.iter().copied().filter(|s| s.table).collect();
            let span = match tables.is_empty() || rng.below(4) == 0 {
                true => all[rng.below(all.len())],
                false => tables[rng.below(tables.len())],
            };
            let words = (span.end - span.start).saturating_sub(8) / 4;
            let at = span.start + 8 + 4 * rng.below(words.min(64));
            if at + 8 <= span.end && rng.below(2) == 0 {
                let value = EXTREME[rng.below(EXTREME.len())];
                buf[at..at + 8].copy_from_slice(&value.to_be_bytes());
            } else if at + 4 <= span.end {
                let value = INTERESTING[rng.below(INTERESTING.len())];
                buf[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
            }
        }
        4 => {
            let keep = match rng.below(3) {
                0 => rng.below(buf.len()),
                1 => header.saturating_sub(rng.below(64)),
                _ => buf.len().saturating_sub(1 + rng.below(64)),
            };
            buf.truncate(keep);
        }
        5 if !all.is_empty() => {
            let id = rng.below(all.len());
            let span = all[id];
            let copy = buf[span.start..span.end].to_vec();
            buf.splice(span.end..span.end, copy.iter().copied());
            resize_ancestors(&mut buf, &all, id, copy.len() as i64);
        }
        _ if !all.is_empty() => {
            let id = rng.below(all.len());
            let span = all[id];
            buf.drain(span.start..span.end);
            resize_ancestors(&mut buf, &all, id, -((span.end - span.start) as i64));
        }
        _ => {}
    }
    buf
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn guarded<T>(label: &str, f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(_) => panic!("{label}: panicked"),
    }
}

fn chapter() -> Vec<Chapter> {
    vec![
        Chapter {
            title: "One".into(),
            start_ms: 0,
            length_ms: 10,
        },
        Chapter {
            title: "Two".into(),
            start_ms: 1,
            length_ms: 10,
        },
    ]
}

fn exercise(dir: &Path, bytes: &[u8], label: &str) {
    let src = write_file(dir, "src.aaxc", bytes);
    let dest = dir.join("out.m4b");
    let cancel = AtomicBool::new(false);
    let result = guarded(label, || {
        decrypt(&src, &dest, &KEY, &IV, &cancel, &|_, _| {})
    });
    assert_eq!(
        std::fs::read(&src).unwrap(),
        bytes,
        "{label}: source changed"
    );
    match result {
        Ok(()) => {
            assert_eq!(names(dir), ["out.m4b", "src.aaxc"], "{label}");
            guarded(label, || read_chapters(&dest)).ok();
            std::fs::remove_file(&dest).unwrap();
        }
        Err(err) => {
            assert_eq!(names(dir), ["src.aaxc"], "{label}: {err}");
        }
    }
    let target = write_file(dir, "m.m4b", bytes);
    let tags = Tags {
        title: "Title".into(),
        cover: Some(jpeg(100)),
        ..Tags::default()
    };
    for (step, name) in ["tags", "chapters", "read"].into_iter().enumerate() {
        let before = std::fs::read(&target).unwrap();
        let ok = guarded(&format!("{label} {name}"), || match step {
            0 => write_tags(&target, &tags).is_ok(),
            1 => write_chapters(&target, &chapter()).is_ok(),
            _ => read_chapters(&target).is_ok(),
        });
        assert_eq!(names(dir), ["m.m4b", "src.aaxc"], "{label} {name}");
        if !ok {
            assert_eq!(std::fs::read(&target).unwrap(), before, "{label} {name}");
        }
        if ok && step == 1 {
            let got = guarded(label, || read_chapters(&target));
            assert!(got.is_ok_and(|c| !c.is_empty()), "{label}: chapters lost");
        }
    }
    std::fs::remove_file(&target).unwrap();
}

fn bases() -> Vec<(&'static str, Vec<u8>)> {
    let small = Spec {
        samples: 40,
        ..Spec::default()
    };
    let wide = Spec {
        samples: 40,
        moov_first: false,
        wide: true,
        big_mdat: true,
        ..Spec::default()
    };
    let (_dir, out, _built) = decrypt_built(&small);
    write_chapters(&out, &chapter()).unwrap();
    write_tags(
        &out,
        &Tags {
            title: "Dune".into(),
            cover: Some(jpeg(300)),
            ..Tags::default()
        },
    )
    .unwrap();
    vec![
        ("aaxc", build(&small).bytes),
        ("aaxc-wide", build(&wide).bytes),
        ("m4b", std::fs::read(&out).unwrap()),
    ]
}

#[test]
fn mutated_files_never_panic_or_leave_litter() {
    let dir = scratch();
    let seed = std::env::var("AAX_SEED").ok().and_then(|v| v.parse().ok());
    let mut rng = Rng(seed.unwrap_or(0x2545_f491_4f6c_dd1d));
    for (name, base) in bases() {
        exercise(dir.path(), &base, &format!("{name} unmodified"));
        for round in 0..rounds() {
            let mutated = mutate(&mut rng, &base);
            exercise(dir.path(), &mutated, &format!("{name} #{round}"));
        }
    }
}
