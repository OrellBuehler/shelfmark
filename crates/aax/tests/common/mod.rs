#![allow(dead_code)]

use aes::Aes128;
use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::NoPadding};

pub const KEY: [u8; 16] = *b"0123456789abcdef";
pub const IV: [u8; 16] = *b"fedcba9876543210";
pub const SCALE: u32 = 22050;
pub const SIZES: [usize; 14] = [1, 5, 15, 16, 17, 31, 32, 33, 100, 255, 256, 700, 1000, 48];
pub const PER_CHUNK: [usize; 6] = [4, 7, 3, 8, 5, 6];

#[derive(Clone)]
pub struct Spec {
    pub moov_first: bool,
    pub wide: bool,
    pub big_mdat: bool,
    pub encrypted: bool,
    pub brand: [u8; 4],
    pub text_track: bool,
    pub core_coder: bool,
    pub adrm: bool,
    pub samples: usize,
    pub mdhd_duration: Option<u32>,
    pub chpl: bool,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            moov_first: true,
            wide: false,
            big_mdat: false,
            encrypted: true,
            brand: *b"aaxc",
            text_track: true,
            core_coder: true,
            adrm: false,
            samples: 200,
            mdhd_duration: None,
            chpl: false,
        }
    }
}

pub struct Built {
    pub bytes: Vec<u8>,
    pub plain: Vec<Vec<u8>>,
    pub text: Vec<Vec<u8>>,
    pub chapters: Vec<(String, u64, u64)>,
    pub duration_ms: u64,
}

pub fn atom(name: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = (payload.len() as u32 + 8).to_be_bytes().to_vec();
    out.extend_from_slice(name);
    out.extend_from_slice(payload);
    out
}

pub fn full(name: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut p = vec![0u8; 4];
    p.extend_from_slice(payload);
    atom(name, &p)
}

fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

pub fn item(name: &[u8; 4], text: &str) -> Vec<u8> {
    let mut data = 1u32.to_be_bytes().to_vec();
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(text.as_bytes());
    atom(name, &atom(b"data", &data))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u8
    }
}

fn esds(asc: [u8; 2]) -> Vec<u8> {
    let mut dcd = vec![0x40, 0x15, 0, 0, 0];
    dcd.extend_from_slice(&1u32.to_be_bytes());
    dcd.extend_from_slice(&1u32.to_be_bytes());
    dcd.extend_from_slice(&[5, 2]);
    dcd.extend_from_slice(&asc);
    let mut es = vec![0, 1, 0, 4, dcd.len() as u8];
    es.extend_from_slice(&dcd);
    let mut payload = vec![3, es.len() as u8];
    payload.extend_from_slice(&es);
    full(b"esds", &payload)
}

fn audio_entry(spec: &Spec) -> Vec<u8> {
    let mut p = vec![0u8; 6];
    p.extend_from_slice(&1u16.to_be_bytes());
    p.extend_from_slice(&[0; 8]);
    p.extend_from_slice(&2u16.to_be_bytes());
    p.extend_from_slice(&16u16.to_be_bytes());
    p.extend_from_slice(&[0; 4]);
    p.extend_from_slice(&(SCALE << 16).to_be_bytes());
    p.extend(esds([0x13, if spec.core_coder { 0x92 } else { 0x90 }]));
    p.extend(atom(b"free", &[0; 12]));
    if spec.adrm {
        p.extend(atom(b"adrm", &[7; 80]));
    }
    atom(if spec.encrypted { b"aavd" } else { b"mp4a" }, &p)
}

fn hdlr(kind: &[u8; 4]) -> Vec<u8> {
    let mut p = vec![0u8; 4];
    p.extend_from_slice(kind);
    p.extend_from_slice(&[0; 12]);
    p.extend_from_slice(b"Handler\0");
    full(b"hdlr", &p)
}

fn mdhd(duration: u32) -> Vec<u8> {
    let mut p = vec![0u8; 8];
    p.extend_from_slice(&SCALE.to_be_bytes());
    p.extend_from_slice(&duration.to_be_bytes());
    p.extend_from_slice(&[0x55, 0xc4, 0, 0]);
    full(b"mdhd", &p)
}

fn tkhd(id: u32, duration: u32) -> Vec<u8> {
    let mut p = vec![0u8; 8];
    p.extend_from_slice(&id.to_be_bytes());
    p.extend_from_slice(&[0; 4]);
    p.extend_from_slice(&duration.to_be_bytes());
    p.extend_from_slice(&[0; 8 + 2 + 2 + 2 + 2]);
    for m in [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000] {
        p.extend_from_slice(&m.to_be_bytes());
    }
    p.extend_from_slice(&[0; 8]);
    let mut out = vec![0, 0, 0, 3];
    out.extend(p);
    atom(b"tkhd", &out)
}

fn table(name: &[u8; 4], entries: u32, body: &[u8]) -> Vec<u8> {
    let mut p = entries.to_be_bytes().to_vec();
    p.extend_from_slice(body);
    full(name, &p)
}

fn offsets(wide: bool, values: &[u64]) -> Vec<u8> {
    let mut body = Vec::new();
    for &v in values {
        if wide {
            body.extend_from_slice(&v.to_be_bytes());
        } else {
            body.extend_from_slice(&(v as u32).to_be_bytes());
        }
    }
    table(
        if wide { b"co64" } else { b"stco" },
        values.len() as u32,
        &body,
    )
}

fn dinf() -> Vec<u8> {
    let mut url = full(b"url ", &[]);
    url[11] = 1;
    atom(b"dinf", &table(b"dref", 1, &url))
}

fn runs(counts: &[usize]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut last = 0;
    let mut n = 0;
    for (i, &c) in counts.iter().enumerate() {
        if c != last {
            body.extend_from_slice(&(i as u32 + 1).to_be_bytes());
            body.extend_from_slice(&(c as u32).to_be_bytes());
            body.extend_from_slice(&1u32.to_be_bytes());
            last = c;
            n += 1;
        }
    }
    table(b"stsc", n, &body)
}

pub fn chapter_sample(title: &str) -> Vec<u8> {
    let mut out = (title.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(title.as_bytes());
    out.extend_from_slice(&[0, 0, 0, 12, b'e', b'n', b'c', b'd', 0, 0, 1, 0]);
    out
}

pub fn ilst() -> Vec<u8> {
    cat(&[
        item(b"\xa9nam", "Broken Angels (Unabridged)"),
        item(b"\xa9alb", "Broken Angels (Unabridged)"),
        item(b"\xa9ART", "Richard K. Morgan"),
        item(b"\xa9cmt", "Original description"),
        item(
            b"cprt",
            "&#169;2003  Richard K. Morgan;(P)2005  Tantor Media, Inc.",
        ),
        item(b"rldt", "17-Jun-2005"),
        item(b"\xa9day", "2005"),
        item(b"CDEK", "B002V8H59I"),
        item(b"\xa9too", "Audible"),
    ])
}

fn udta(inner: Vec<u8>) -> Vec<u8> {
    let mut hdlr = vec![0u8; 4];
    hdlr.extend_from_slice(b"mdirappl");
    hdlr.extend_from_slice(&[0; 9]);
    let mut meta = vec![0u8; 4];
    meta.extend(full(b"hdlr", &hdlr));
    meta.extend(atom(b"ilst", &inner));
    atom(b"udta", &atom(b"meta", &meta))
}

fn chpl() -> Vec<u8> {
    let mut p = vec![1, 0, 0, 0, 0, 0, 0, 0, 1];
    p.extend_from_slice(&0u64.to_be_bytes());
    p.extend_from_slice(&[4]);
    p.extend_from_slice(b"Stale");
    atom(b"chpl", &p)
}

fn ftyp(spec: &Spec) -> Vec<u8> {
    let mut p = spec.brand.to_vec();
    p.extend_from_slice(&0u32.to_be_bytes());
    p.extend_from_slice(&spec.brand);
    p.extend_from_slice(b"iso2mp42");
    atom(b"ftyp", &p)
}

struct Layout {
    audio_offsets: Vec<u64>,
    text_offsets: Vec<u64>,
    chunk_counts: Vec<usize>,
}

fn moov(
    spec: &Spec,
    sizes: &[usize],
    layout: &Layout,
    base: u64,
    chapters: &[(String, u64, u64)],
) -> Vec<u8> {
    let n = sizes.len() as u32;
    let media = (n - 1) * 1024 + 512;
    let movie = (u64::from(media) * 1000 / u64::from(SCALE)) as u32;
    let shifted = |v: &[u64]| v.iter().map(|o| o + base).collect::<Vec<_>>();
    let mut stsz = vec![0u8; 4];
    stsz.extend_from_slice(&n.to_be_bytes());
    for &s in sizes {
        stsz.extend_from_slice(&(s as u32).to_be_bytes());
    }
    let mut stts = Vec::new();
    stts.extend_from_slice(&(n - 1).to_be_bytes());
    stts.extend_from_slice(&1024u32.to_be_bytes());
    stts.extend_from_slice(&1u32.to_be_bytes());
    stts.extend_from_slice(&512u32.to_be_bytes());
    let stsd = table(b"stsd", 1, &audio_entry(spec));
    let stbl = cat(&[
        stsd,
        table(b"stts", 2, &stts),
        runs(&layout.chunk_counts),
        full(b"stsz", &stsz),
        offsets(spec.wide, &shifted(&layout.audio_offsets)),
    ]);
    let minf = cat(&[full(b"smhd", &[0; 4]), dinf(), atom(b"stbl", &stbl)]);
    let mdia = cat(&[
        mdhd(spec.mdhd_duration.unwrap_or(media)),
        hdlr(b"soun"),
        atom(b"minf", &minf),
    ]);
    let mut audio_trak = vec![tkhd(1, movie)];
    if spec.text_track {
        audio_trak.push(atom(b"tref", &atom(b"chap", &2u32.to_be_bytes())));
    }
    audio_trak.push(atom(b"mdia", &mdia));
    let mut mvhd = vec![0u8; 8];
    mvhd.extend_from_slice(&1000u32.to_be_bytes());
    mvhd.extend_from_slice(&movie.to_be_bytes());
    mvhd.extend_from_slice(&0x10000u32.to_be_bytes());
    mvhd.extend_from_slice(&0x100u16.to_be_bytes());
    mvhd.extend_from_slice(&[0; 10]);
    for m in [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000] {
        mvhd.extend_from_slice(&m.to_be_bytes());
    }
    mvhd.extend_from_slice(&[0; 24]);
    mvhd.extend_from_slice(&3u32.to_be_bytes());
    let mut parts = vec![full(b"mvhd", &mvhd), atom(b"trak", &cat(&audio_trak))];
    if spec.text_track {
        let mut text_stts = Vec::new();
        let mut text_stsz = vec![0u8; 4];
        text_stsz.extend_from_slice(&(chapters.len() as u32).to_be_bytes());
        for (title, _, length) in chapters {
            let ticks = (length * u64::from(SCALE) / 1000) as u32;
            text_stts.extend_from_slice(&1u32.to_be_bytes());
            text_stts.extend_from_slice(&ticks.to_be_bytes());
            text_stsz.extend_from_slice(&(chapter_sample(title).len() as u32).to_be_bytes());
        }
        let mut entry = vec![0u8; 6];
        entry.extend_from_slice(&1u16.to_be_bytes());
        entry.extend_from_slice(&[0; 43]);
        let text_stbl = cat(&[
            table(b"stsd", 1, &atom(b"text", &entry)),
            table(b"stts", chapters.len() as u32, &text_stts),
            table(b"stsc", 1, &[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
            full(b"stsz", &text_stsz),
            offsets(spec.wide, &shifted(&layout.text_offsets)),
        ]);
        let text_minf = cat(&[dinf(), atom(b"stbl", &text_stbl)]);
        let titles: Vec<Vec<u8>> = chapters
            .iter()
            .map(|(t, _, _)| item(b"\xa9nam", t))
            .collect();
        let text_mdia = cat(&[mdhd(media), hdlr(b"text"), atom(b"minf", &text_minf)]);
        parts.push(atom(
            b"trak",
            &cat(&[
                tkhd(2, movie),
                atom(b"mdia", &text_mdia),
                udta(cat(&titles)),
            ]),
        ));
    }
    let mut tags = udta(ilst());
    if spec.chpl {
        let extra = chpl();
        tags.extend_from_slice(&extra);
        let size = (tags.len() as u32).to_be_bytes();
        tags[..4].copy_from_slice(&size);
    }
    parts.push(tags);
    atom(b"moov", &cat(&parts))
}

pub fn build(spec: &Spec) -> Built {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let sizes: Vec<usize> = (0..spec.samples).map(|i| SIZES[i % SIZES.len()]).collect();
    let plain: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let mut v: Vec<u8> = (0..s).map(|_| rng.next()).collect();
            v[0] &= 0x7f;
            v
        })
        .collect();
    let stored: Vec<Vec<u8>> = plain
        .iter()
        .map(|p| {
            if spec.encrypted {
                encrypt(p)
            } else {
                p.clone()
            }
        })
        .collect();
    let media = (spec.samples as u64 - 1) * 1024 + 512;
    let total_ms = media * 1000 / u64::from(SCALE);
    let titles = [
        "Opening Credits",
        "Chapter 1",
        "Chapter 2",
        "Epilog \u{2014} \u{fc}",
    ];
    let part = total_ms / 4;
    let chapters: Vec<(String, u64, u64)> = titles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let start = part * i as u64;
            let length = if i == 3 { total_ms - start } else { part };
            (t.to_string(), start, length)
        })
        .collect();
    let text: Vec<Vec<u8>> = chapters.iter().map(|(t, _, _)| chapter_sample(t)).collect();
    let mut payload = Vec::new();
    let mut layout = Layout {
        audio_offsets: Vec::new(),
        text_offsets: Vec::new(),
        chunk_counts: Vec::new(),
    };
    let mut next = 0;
    let mut chunk = 0;
    while next < stored.len() {
        let count = PER_CHUNK[chunk % PER_CHUNK.len()].min(stored.len() - next);
        layout.audio_offsets.push(payload.len() as u64);
        layout.chunk_counts.push(count);
        for s in &stored[next..next + count] {
            payload.extend_from_slice(s);
        }
        next += count;
        if spec.text_track && chunk % 3 == 2 && layout.text_offsets.len() < text.len() {
            layout.text_offsets.push(payload.len() as u64);
            payload.extend_from_slice(&text[layout.text_offsets.len() - 1]);
        }
        chunk += 1;
    }
    while spec.text_track && layout.text_offsets.len() < text.len() {
        layout.text_offsets.push(payload.len() as u64);
        payload.extend_from_slice(&text[layout.text_offsets.len() - 1]);
    }
    let ftyp = ftyp(spec);
    let mdat_header = if spec.big_mdat { 16 } else { 8 };
    let probe = moov(spec, &sizes, &layout, 0, &chapters);
    let base = if spec.moov_first {
        (ftyp.len() + probe.len() + mdat_header) as u64
    } else {
        (ftyp.len() + mdat_header) as u64
    };
    let moov = moov(spec, &sizes, &layout, base, &chapters);
    let mut mdat = Vec::new();
    if spec.big_mdat {
        mdat.extend_from_slice(&1u32.to_be_bytes());
        mdat.extend_from_slice(b"mdat");
        mdat.extend_from_slice(&(payload.len() as u64 + 16).to_be_bytes());
    } else {
        mdat.extend_from_slice(&(payload.len() as u32 + 8).to_be_bytes());
        mdat.extend_from_slice(b"mdat");
    }
    mdat.extend_from_slice(&payload);
    let mut bytes = ftyp;
    if spec.moov_first {
        bytes.extend(moov);
        bytes.extend(mdat);
    } else {
        bytes.extend(mdat);
        bytes.extend(moov);
    }
    Built {
        bytes,
        plain,
        text,
        chapters,
        duration_ms: total_ms,
    }
}

pub fn encrypt(plain: &[u8]) -> Vec<u8> {
    let mut out = plain.to_vec();
    let whole = out.len() / 16 * 16;
    if whole > 0 {
        let enc = cbc::Encryptor::<Aes128>::new(&KEY.into(), &IV.into());
        enc.encrypt_padded::<NoPadding>(&mut out[..whole], whole)
            .unwrap();
    }
    out
}

pub struct Box4 {
    pub name: [u8; 4],
    pub start: usize,
    pub data: usize,
    pub end: usize,
}

pub fn boxes(buf: &[u8]) -> Vec<Box4> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 8 <= buf.len() {
        let mut size = u32::from_be_bytes(buf[pos..pos + 4].try_into().unwrap()) as usize;
        let mut head = 8;
        if size == 1 {
            size = u64::from_be_bytes(buf[pos + 8..pos + 16].try_into().unwrap()) as usize;
            head = 16;
        } else if size == 0 {
            size = buf.len() - pos;
        }
        out.push(Box4 {
            name: buf[pos + 4..pos + 8].try_into().unwrap(),
            start: pos,
            data: pos + head,
            end: pos + size,
        });
        pos += size;
    }
    out
}

pub fn child<'a>(buf: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(buf)
        .iter()
        .find(|b| &b.name == name)
        .map(|b| &buf[b.data..b.end])
}

pub fn path<'a>(buf: &'a [u8], names: &[&[u8; 4]]) -> Option<&'a [u8]> {
    let mut cur = buf;
    for n in names {
        cur = child(cur, n)?;
    }
    Some(cur)
}

pub fn moov_of(file: &[u8]) -> &[u8] {
    child(file, b"moov").expect("moov")
}

pub fn track<'a>(moov: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(moov)
        .iter()
        .filter(|b| &b.name == b"trak")
        .map(|b| &moov[b.data..b.end])
        .find(|t| path(t, &[b"mdia", b"hdlr"]).is_some_and(|h| &h[8..12] == kind))
}

fn be32(b: &[u8]) -> usize {
    u32::from_be_bytes(b[..4].try_into().unwrap()) as usize
}

pub fn samples(file: &[u8], kind: &[u8; 4]) -> Vec<Vec<u8>> {
    let moov = moov_of(file);
    let Some(trak) = track(moov, kind) else {
        return Vec::new();
    };
    let stbl = path(trak, &[b"mdia", b"minf", b"stbl"]).unwrap();
    let stsz = child(stbl, b"stsz").unwrap();
    let count = be32(&stsz[8..]);
    let sizes: Vec<usize> = (0..count).map(|i| be32(&stsz[12 + i * 4..])).collect();
    let stsc = child(stbl, b"stsc").unwrap();
    let runs: Vec<(usize, usize)> = (0..be32(&stsc[4..]))
        .map(|i| (be32(&stsc[8 + i * 12..]), be32(&stsc[12 + i * 12..])))
        .collect();
    let offsets: Vec<usize> = if let Some(stco) = child(stbl, b"stco") {
        (0..be32(&stco[4..]))
            .map(|i| be32(&stco[8 + i * 4..]))
            .collect()
    } else {
        let co64 = child(stbl, b"co64").unwrap();
        (0..be32(&co64[4..]))
            .map(|i| u64::from_be_bytes(co64[8 + i * 8..16 + i * 8].try_into().unwrap()) as usize)
            .collect()
    };
    let mut out = Vec::new();
    let mut sample = 0;
    for (c, &offset) in offsets.iter().enumerate() {
        let per = runs.iter().rev().find(|r| r.0 <= c + 1).unwrap().1;
        let mut at = offset;
        for _ in 0..per {
            out.push(file[at..at + sizes[sample]].to_vec());
            at += sizes[sample];
            sample += 1;
        }
    }
    out
}

pub fn read_ilst(file: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let ilst = path(moov_of(file), &[b"udta", b"meta"])
        .and_then(|m| child(&m[4..], b"ilst"))
        .unwrap();
    boxes(ilst)
        .iter()
        .map(|b| (b.name, ilst[b.data..b.end].to_vec()))
        .collect()
}

pub fn write_file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

pub fn jpeg(len: usize) -> Vec<u8> {
    let mut v = vec![0xff, 0xd8, 0xff, 0xe0];
    v.extend((0..len).map(|i| (i % 251) as u8));
    v.extend_from_slice(&[0xff, 0xd9]);
    v
}

pub fn open(path: &std::path::Path) -> lofty::mp4::Mp4File {
    use lofty::config::ParseOptions;
    use lofty::file::AudioFile;
    let mut reader = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    lofty::mp4::Mp4File::read_from(&mut reader, ParseOptions::new().read_cover_art(true)).unwrap()
}

pub fn lofty_ms(path: &std::path::Path) -> u64 {
    use lofty::file::AudioFile;
    open(path).properties().duration().as_millis() as u64
}

pub fn atom_text(ilst: &lofty::mp4::Ilst, ident: &lofty::mp4::AtomIdent<'_>) -> Option<String> {
    ilst.get(ident)?.data().find_map(|d| match d {
        lofty::mp4::AtomData::UTF8(s) => Some(s.clone()),
        _ => None,
    })
}

pub fn fourcc_text(ilst: &lofty::mp4::Ilst, id: &[u8; 4]) -> Option<String> {
    atom_text(ilst, &lofty::mp4::AtomIdent::Fourcc(*id))
}

pub fn free_text(ilst: &lofty::mp4::Ilst, mean: &str, name: &str) -> Option<String> {
    atom_text(
        ilst,
        &lofty::mp4::AtomIdent::Freeform {
            mean: mean.into(),
            name: name.into(),
        },
    )
}

pub fn decrypt_built(spec: &Spec) -> (tempfile::TempDir, std::path::PathBuf, Built) {
    let built = build(spec);
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "book.aaxc", &built.bytes);
    let out = dir.path().join("book.m4b");
    shelfmark_aax::decrypt(
        &src,
        &out,
        &KEY,
        &IV,
        &std::sync::atomic::AtomicBool::new(false),
        &|_, _| {},
    )
    .unwrap();
    (dir, out, built)
}
