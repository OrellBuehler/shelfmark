use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use aes::Aes128;
use aes::cipher::{BlockModeDecrypt, InnerIvInit, KeyInit, block_padding::NoPadding};

use crate::aac;
use crate::error::{Error, Result};
use crate::fixup::{self, Asc};
use crate::mp4::{Node, Top, corrupt, read_at, scan};
use crate::tables::{self, Table};
use crate::update::temp_path;

type Cbc = cbc::Decryptor<Aes128>;

const BLOCK: usize = 16;
const PAD: u64 = 256 << 10;
const BUF: usize = 1 << 20;
const PROGRESS_STEP: u64 = 256 << 10;
const CHECKED_SAMPLES: usize = 128;
const MAX_ODD_FRAMES: usize = 3;
const MAX_SAMPLE: u32 = 1 << 20;
const AAC_LC: u32 = 2;

struct Job {
    moov: Node,
    audio: usize,
    table: Table,
    offsets: Vec<(usize, Vec<u64>)>,
    start: u64,
    end: u64,
    lc: Option<Asc>,
}

struct Checker<'a> {
    lc: Option<&'a Asc>,
    seen: usize,
    odd: usize,
}

impl Checker<'_> {
    fn check(&mut self, frame: &[u8]) -> Result<()> {
        if frame[0] == 0xff && frame[1] & 0xf0 == 0xf0 {
            return Err(Error::WrongKey);
        }
        let Some(asc) = self.lc else {
            return Ok(());
        };
        if self.seen < CHECKED_SAMPLES {
            self.seen += 1;
            if !aac::plausible(frame, asc) {
                self.odd += 1;
            }
            if self.odd > MAX_ODD_FRAMES {
                return Err(Error::WrongKey);
            }
        }
        Ok(())
    }
}

pub fn decrypt(
    src: &Path,
    dest: &Path,
    key: &[u8; 16],
    iv: &[u8; 16],
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<()> {
    let mut file = File::open(src)?;
    let len = file.metadata()?.len();
    let job = Job::open(&mut file, len)?;
    if is_same_file(src, dest) {
        return Err(Error::Invalid(
            "source and destination are the same file".into(),
        ));
    }
    if fs::symlink_metadata(dest).is_ok() {
        return Err(Error::Invalid("the destination already exists".into()));
    }
    let tmp = temp_path(dest)?;
    if is_same_file(src, &tmp) {
        return Err(Error::Invalid(
            "the source is named like the temporary file".into(),
        ));
    }
    let out = File::create(&tmp)?;
    let written = job.write(file, out, key, iv, cancel, progress);
    match written.and_then(|()| fs::rename(&tmp, dest).map_err(Error::from)) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            Err(err)
        }
    }
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a)
        .ok()
        .is_some_and(|a| fs::canonicalize(b).is_ok_and(|b| a == b))
}

fn single<'a>(tops: &'a [Top], name: &[u8; 4]) -> Result<&'a Top> {
    let mut found = tops.iter().filter(|t| &t.name == name);
    match (found.next(), found.next()) {
        (Some(top), None) => Ok(top),
        (None, _) => Err(corrupt("the file has no moov or mdat box")),
        _ => Err(Error::Unsupported("more than one moov or mdat box".into())),
    }
}

fn check_brand(file: &mut File, ftyp: &Top) -> Result<()> {
    if ftyp.size < ftyp.header + 4 {
        return Err(Error::NotAaxc("the ftyp box is too short".into()));
    }
    let brand = read_at(file, ftyp.data_start(), 4)?;
    match brand.as_slice() {
        b"aaxc" => Ok(()),
        b"aax " => Err(Error::OldAax),
        other => Err(Error::NotAaxc(format!(
            "the major brand is {:?}",
            String::from_utf8_lossy(other)
        ))),
    }
}

fn new_ftyp() -> Vec<u8> {
    let mut data = b"isom".to_vec();
    data.extend_from_slice(&0x200u32.to_be_bytes());
    for brand in [b"iso2", b"mp41", b"M4A ", b"M4B "] {
        data.extend_from_slice(brand);
    }
    Node::leaf(b"ftyp", data).to_bytes()
}

fn mdat_header(total: u64) -> Vec<u8> {
    if total + 8 > u64::from(u32::MAX) {
        let mut out = 1u32.to_be_bytes().to_vec();
        out.extend_from_slice(b"mdat");
        out.extend_from_slice(&(total + 16).to_be_bytes());
        out
    } else {
        let mut out = ((total + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(b"mdat");
        out
    }
}

fn decrypt_sample(aes: &Aes128, iv: &[u8; 16], buf: &mut [u8]) {
    let whole = buf.len() / BLOCK * BLOCK;
    if whole > 0 {
        let _ = Cbc::inner_iv_init(aes.clone(), &(*iv).into())
            .decrypt_padded::<NoPadding>(&mut buf[..whole]);
    }
}

impl Job {
    fn open(file: &mut File, len: u64) -> Result<Job> {
        let head = read_at(file, 0, len.min(12))?;
        if head.len() < 12 || &head[4..8] != b"ftyp" {
            return Err(Error::NotAaxc("the file does not start with ftyp".into()));
        }
        let tops = scan(file, len)?;
        let ftyp = single(&tops, b"ftyp").map_err(|_| Error::NotAaxc("ftyp box".into()))?;
        check_brand(file, ftyp)?;
        if tops.iter().any(|t| &t.name == b"moof") {
            return Err(Error::Unsupported("fragmented mp4".into()));
        }
        let moov_top = single(&tops, b"moov")?;
        let mdat = single(&tops, b"mdat")?;
        let payload = read_at(file, moov_top.data_start(), moov_top.size - moov_top.header)?;
        let mut moov = Node::from_payload(*b"moov", &payload)?;
        let audio = tables::find_track(&moov, b"soun").ok_or_else(|| corrupt("no audio track"))?;
        let table = Table::read(&moov.kids[audio])?;
        if table.sizes.is_empty() || table.offsets.is_empty() {
            return Err(corrupt("the audio track has no samples"));
        }
        if table.sizes.iter().any(|&s| s > MAX_SAMPLE) {
            return Err(corrupt("an audio sample is too large"));
        }
        let stts = tables::durations(tables::stbl(&moov.kids[audio])?)?;
        let timed: u64 = stts.iter().map(|&(n, _)| u64::from(n)).sum();
        if timed != table.sizes.len() as u64 {
            return Err(corrupt("sample durations do not match the sample count"));
        }
        let timescale = tables::timescale(tables::media_header(&moov.kids[audio])?)?;
        let rates = fixup::bitrates(&table.sizes, &stts, timescale);
        let stsd = moov.kids[audio]
            .find_mut(&[b"mdia", b"minf", b"stbl", b"stsd"])
            .ok_or_else(|| corrupt("audio track has no sample description"))?;
        let asc = fixup::rewrite_stsd(stsd, rates.as_ref())?;
        fixup::fix_durations(&mut moov, audio, tables::total_duration(&stts))?;
        tables::isolate_track_tags(&mut moov);
        let job = Job {
            offsets: all_offsets(&moov)?,
            moov,
            audio,
            table,
            start: mdat.data_start(),
            end: mdat.end(),
            lc: asc.filter(|a| a.aot == AAC_LC),
        };
        job.validate()?;
        Ok(job)
    }

    fn validate(&self) -> Result<()> {
        let mut last = self.start;
        for chunk in self.table.chunks() {
            let end = chunk
                .offset
                .checked_add(self.table.chunk_bytes(&chunk))
                .filter(|&end| chunk.offset >= self.start && end <= self.end);
            let Some(end) = end else {
                return Err(corrupt("audio chunk is outside the mdat box"));
            };
            if chunk.offset < last {
                return Err(Error::Unsupported(
                    "audio chunks are not in file order".into(),
                ));
            }
            last = end;
        }
        for (i, offsets) in &self.offsets {
            if *i != self.audio && offsets.iter().any(|&o| o < self.start || o >= self.end) {
                return Err(corrupt("chunk offset is outside the mdat box"));
            }
        }
        Ok(())
    }

    fn settle(&mut self, ftyp: u64, mdat_header: u64) -> Result<()> {
        let mut shift = 0i64;
        for _ in 0..8 {
            for (i, offsets) in &self.offsets {
                let moved = offsets
                    .iter()
                    .map(|&o| {
                        o.checked_add_signed(shift)
                            .ok_or_else(|| corrupt("chunk offset overflows"))
                    })
                    .collect::<Result<Vec<u64>>>()?;
                tables::set_offsets(tables::stbl_mut(&mut self.moov.kids[*i])?, &moved);
            }
            let first = [ftyp, self.moov.len(), PAD, mdat_header]
                .iter()
                .try_fold(0u64, |sum, &part| sum.checked_add(part))
                .ok_or_else(|| corrupt("the box layout overflows"))?;
            let next = i64::try_from(i128::from(first) - i128::from(self.start))
                .map_err(|_| corrupt("the box layout overflows"))?;
            if next == shift {
                return Ok(());
            }
            shift = next;
        }
        Err(corrupt("the box layout does not settle"))
    }

    fn write(
        mut self,
        file: File,
        out: File,
        key: &[u8; 16],
        iv: &[u8; 16],
        cancel: &AtomicBool,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Result<()> {
        let ftyp = new_ftyp();
        let total = self.end - self.start;
        let mdat_header = mdat_header(total);
        self.settle(ftyp.len() as u64, mdat_header.len() as u64)?;
        let mut w = BufWriter::with_capacity(BUF, out);
        w.write_all(&ftyp)?;
        w.write_all(&self.moov.to_bytes())?;
        w.write_all(&Node::leaf(b"free", vec![0; PAD as usize - 8]).to_bytes())?;
        w.write_all(&mdat_header)?;
        let mut r = BufReader::with_capacity(BUF, file);
        r.seek(SeekFrom::Start(self.start))?;
        self.stream(&mut r, &mut w, key, iv, cancel, progress)?;
        w.flush()?;
        w.into_inner()
            .map_err(|e| Error::Io(e.into_error()))?
            .sync_all()?;
        Ok(())
    }

    fn stream(
        &self,
        r: &mut BufReader<File>,
        w: &mut BufWriter<File>,
        key: &[u8; 16],
        iv: &[u8; 16],
        cancel: &AtomicBool,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> Result<()> {
        let aes = Aes128::new(&(*key).into());
        let mut checker = Checker {
            lc: self.lc.as_ref(),
            seen: 0,
            odd: 0,
        };
        let total = self.end - self.start;
        let mut buf = Vec::new();
        let mut pos = self.start;
        let mut reported = pos;
        let mut done = 0;
        for chunk in self.table.chunks() {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let gap = chunk
                .offset
                .checked_sub(pos)
                .ok_or_else(|| corrupt("audio chunks overlap"))?;
            copy(r, w, gap, &mut buf, cancel)?;
            pos = chunk.offset;
            for &size in &self.table.sizes[chunk.first..chunk.first + chunk.count] {
                buf.resize(size as usize, 0);
                r.read_exact(&mut buf)?;
                if buf.len() >= BLOCK {
                    decrypt_sample(&aes, iv, &mut buf);
                    checker.check(&buf)?;
                }
                w.write_all(&buf)?;
                pos += u64::from(size);
                done += 1;
                if pos - reported >= PROGRESS_STEP {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(Error::Cancelled);
                    }
                    reported = pos;
                    progress(pos - self.start, total);
                }
            }
        }
        if done != self.table.sizes.len() {
            return Err(corrupt("not every audio sample was decrypted"));
        }
        copy(r, w, self.end - pos, &mut buf, cancel)?;
        progress(total, total);
        Ok(())
    }
}

fn all_offsets(moov: &Node) -> Result<Vec<(usize, Vec<u64>)>> {
    let mut out = Vec::new();
    for (i, trak) in moov.kids.iter().enumerate() {
        if &trak.name != b"trak" {
            continue;
        }
        if let Some(stbl) = trak.find(&[b"mdia", b"minf", b"stbl"]) {
            let offsets = tables::offsets(stbl)?;
            if !offsets.is_empty() {
                out.push((i, offsets));
            }
        }
    }
    Ok(out)
}

fn copy(
    r: &mut BufReader<File>,
    w: &mut BufWriter<File>,
    mut left: u64,
    buf: &mut Vec<u8>,
    cancel: &AtomicBool,
) -> Result<()> {
    while left > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let n = left.min(BUF as u64) as usize;
        buf.resize(n, 0);
        r.read_exact(buf)?;
        w.write_all(buf)?;
        left -= n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp4::Name;

    fn job(offset: u64, kind: &[u8; 4]) -> Job {
        let mut data = vec![0u8; 4];
        data.extend_from_slice(&1u32.to_be_bytes());
        if kind == b"co64" {
            data.extend_from_slice(&offset.to_be_bytes());
        } else {
            data.extend_from_slice(&(offset as u32).to_be_bytes());
        }
        let stbl = Node::boxed(b"stbl", Vec::new(), vec![Node::leaf(kind, data)]);
        let minf = Node::boxed(b"minf", Vec::new(), vec![stbl]);
        let mdia = Node::boxed(b"mdia", Vec::new(), vec![minf]);
        let trak = Node::boxed(b"trak", Vec::new(), vec![mdia]);
        Job {
            moov: Node::boxed(b"moov", Vec::new(), vec![trak]),
            audio: 0,
            table: Table {
                sizes: Vec::new(),
                runs: Vec::new(),
                offsets: Vec::new(),
            },
            offsets: vec![(0, vec![offset])],
            start: 100,
            end: u64::MAX,
            lc: None,
        }
    }

    fn stored(job: &Job) -> (Name, Vec<u64>) {
        let stbl = tables::stbl(&job.moov.kids[0]).unwrap();
        (stbl.kids[0].name, tables::offsets(stbl).unwrap())
    }

    #[test]
    fn offsets_move_with_the_new_layout() {
        let mut job = job(5000, b"stco");
        job.settle(32, 8).unwrap();
        let (name, offsets) = stored(&job);
        let moov = job.moov.len();
        assert_eq!(&name, b"stco");
        assert_eq!(offsets, [5000 + 32 + moov + PAD + 8 - 100]);
    }

    #[test]
    fn offsets_past_four_gigabytes_switch_to_co64() {
        let mut job = job(u64::from(u32::MAX) - 1000, b"stco");
        let narrow = job.moov.len();
        job.settle(32, 16).unwrap();
        let (name, offsets) = stored(&job);
        assert_eq!(&name, b"co64");
        assert_eq!(job.moov.len(), narrow + 4);
        assert_eq!(
            offsets,
            [u64::from(u32::MAX) - 1000 + 32 + job.moov.len() + PAD + 16 - 100]
        );
        assert!(offsets[0] > u64::from(u32::MAX));
    }

    #[test]
    fn large_mdat_gets_a_64_bit_header() {
        assert_eq!(mdat_header(100), [0, 0, 0, 108, b'm', b'd', b'a', b't']);
        let big = mdat_header(u64::from(u32::MAX));
        assert_eq!(big.len(), 16);
        assert_eq!(&big[..8], [0, 0, 0, 1, b'm', b'd', b'a', b't']);
        assert_eq!(
            u64::from_be_bytes(big[8..].try_into().unwrap()),
            u64::from(u32::MAX) + 16
        );
    }
}
