use std::fs::File;
use std::path::Path;

use crate::error::{Error, Result};
use crate::mp4::{Node, be16, be32, corrupt, read_at, scan};
use crate::tables::{self, Table};
use crate::tags::text_item;
use crate::update::{Tail, update};

const ENCD: [u8; 12] = [0, 0, 0, 12, b'e', b'n', b'c', b'd', 0, 0, 1, 0];
const UNDETERMINED: [u8; 2] = [0x55, 0xc4];

const TEXT_TRACK: &str = concat!(
    "000002117472616b0000005c746b68640000100100000000000000000000000000000000000000000000000000000000",
    "0000000001000000000100000000000000000000000000000001000000000000000000000000000040000000000000a0",
    "000000a0000001706d646961000000206d64686400000000000000000000000000000000000000003533000000000039",
    "68646c72000000006d686c72746578746170706c0000000000000000184170706c652054657874204d65646961204861",
    "6e646c65720000010f6d696e660000004c676d686400000018676d696e00000000004080008000800000000000000000",
    "2c746578740001000000000000000000000000000000010000000000000000000000000000400000000000002464696e",
    "660000001c6472656600000000000000010000000c616c697300000001000000977374626c0000004b73747364000000",
    "00000000010000003b7465787400000000000000010000000100000001ffffffffffff00000000000000000000000000",
    "000000000000000000000000000000000000001073747473000000000000000000000010737473630000000000000000",
    "000000107374636f0000000000000000000000147374737a0000000000000000000000000000003d7564746100000035",
    "6d657461000000000000002168646c7200000000000000006d6469726170706c00000000000000000000000008696c73",
    "74"
);

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_ms: u64,
    pub length_ms: u64,
}

pub fn write_chapters(path: &Path, chapters: &[Chapter]) -> Result<()> {
    if chapters.is_empty() {
        return Err(Error::Invalid("there are no chapters to write".into()));
    }
    if chapters
        .iter()
        .any(|c| c.title.len() > usize::from(u16::MAX))
    {
        return Err(Error::Invalid("a chapter title is too long".into()));
    }
    if chapters.windows(2).any(|w| w[0].start_ms > w[1].start_ms) {
        return Err(Error::Invalid("chapters must be sorted by start".into()));
    }
    update(path, |moov| build(moov, chapters).map(Some))
}

pub fn read_chapters(path: &Path) -> Result<Vec<Chapter>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let tops = scan(&mut file, len)?;
    let top = tops
        .iter()
        .find(|t| &t.name == b"moov")
        .ok_or_else(|| corrupt("the file has no moov box"))?;
    let payload = read_at(&mut file, top.data_start(), top.size - top.header)?;
    let moov = Node::from_payload(*b"moov", &payload)?;
    let Some(audio) = tables::find_track(&moov, b"soun") else {
        return Ok(Vec::new());
    };
    let Some(text) = chapter_track(&moov, audio) else {
        return Ok(Vec::new());
    };
    let trak = &moov.kids[text];
    let table = Table::read(trak)?;
    let scale = u64::from(tables::timescale(tables::media_header(trak)?)?).max(1);
    let stts = tables::durations(tables::stbl(trak)?)?;
    let mut deltas = stts
        .iter()
        .flat_map(|&(n, d)| std::iter::repeat_n(u64::from(d), n as usize));
    let ms = |ticks: u64| (u128::from(ticks) * 1000 + u128::from(scale) / 2) / u128::from(scale);
    let mut out = Vec::new();
    let mut start = 0u64;
    for chunk in table.chunks() {
        let mut at = chunk.offset;
        for &size in &table.sizes[chunk.first..chunk.first + chunk.count] {
            let sample = read_at(&mut file, at, u64::from(size))?;
            at += u64::from(size);
            let delta = deltas
                .next()
                .ok_or_else(|| corrupt("chapter durations are missing"))?;
            if sample.len() < 2 {
                return Err(corrupt("chapter sample is too short"));
            }
            let end = (2 + usize::from(be16(&sample))).min(sample.len());
            out.push(Chapter {
                title: String::from_utf8_lossy(&sample[2..end]).into_owned(),
                start_ms: ms(start) as u64,
                length_ms: ms(start + delta) as u64 - ms(start) as u64,
            });
            start += delta;
        }
    }
    Ok(out)
}

fn chapter_track(moov: &Node, audio: usize) -> Option<usize> {
    let id = moov.kids[audio]
        .find(&[b"tref", b"chap"])
        .and_then(|c| c.data.get(..4))
        .map(be32);
    let by_id = id.and_then(|id| {
        moov.kids.iter().position(|k| {
            &k.name == b"trak"
                && k.child(b"tkhd")
                    .is_some_and(|t| tables::track_id(t).is_ok_and(|i| i == id))
        })
    });
    by_id.or_else(|| tables::find_track(moov, b"text"))
}

fn new_text_track(moov: &mut Node, audio: usize) -> Result<usize> {
    let hex: String = TEXT_TRACK.split_whitespace().collect();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("template is hex"))
        .collect();
    let mut trak = Node::from_payload(*b"trak", &bytes[8..])?;
    let id = next_track_id(moov)?;
    tables::set_track_id(trak.child_mut(b"tkhd").expect("template has tkhd"), id)?;
    let mdhd = trak
        .find_mut(&[b"mdia", b"mdhd"])
        .expect("template has mdhd");
    mdhd.data[20..22].copy_from_slice(&UNDETERMINED);
    moov.kids.insert(audio + 1, trak);
    let audio_trak = &mut moov.kids[audio];
    let chap = Node::leaf(b"chap", id.to_be_bytes().to_vec());
    match audio_trak.child_mut(b"tref") {
        Some(tref) => {
            tref.remove(b"chap");
            tref.kids.push(chap);
        }
        None => audio_trak
            .kids
            .insert(1, Node::boxed(b"tref", Vec::new(), vec![chap])),
    }
    Ok(audio + 1)
}

fn next_track_id(moov: &mut Node) -> Result<u32> {
    let mvhd = moov
        .child_mut(b"mvhd")
        .ok_or_else(|| corrupt("the file has no mvhd box"))?;
    let at = if mvhd.data.first() == Some(&1) {
        108
    } else {
        96
    };
    if mvhd.data.len() < at + 4 {
        return Err(corrupt("mvhd box is truncated"));
    }
    let id = be32(&mvhd.data[at..]);
    mvhd.data[at..at + 4].copy_from_slice(&(id + 1).to_be_bytes());
    Ok(id)
}

fn sample(title: &str) -> Vec<u8> {
    let mut out = (title.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(title.as_bytes());
    out.extend_from_slice(&ENCD);
    out
}

fn ticks(ms: u64, scale: u32) -> u64 {
    (u128::from(ms) * u128::from(scale) / 1000) as u64
}

fn table_box(name: &[u8; 4], entries: u32, body: &[u8]) -> Node {
    let mut data = vec![0u8; 4];
    data.extend_from_slice(&entries.to_be_bytes());
    data.extend_from_slice(body);
    Node::leaf(name, data)
}

fn build(moov: &mut Node, chapters: &[Chapter]) -> Result<Tail> {
    let audio = tables::find_track(moov, b"soun").ok_or_else(|| corrupt("no audio track"))?;
    let audio_header = tables::media_header(&moov.kids[audio])?;
    let media_scale = tables::timescale(audio_header)?;
    let media = tables::duration(audio_header)?;
    let movie = tables::duration(
        moov.child(b"mvhd")
            .ok_or_else(|| corrupt("the file has no mvhd box"))?,
    )?;
    if let Some(udta) = moov.child_mut(b"udta") {
        udta.remove(b"chpl");
    }
    let text = match chapter_track(moov, audio) {
        Some(i) => i,
        None => new_text_track(moov, audio)?,
    };
    let trak = &mut moov.kids[text];
    let mdhd = trak
        .find_mut(&[b"mdia", b"mdhd"])
        .ok_or_else(|| corrupt("chapter track has no mdhd"))?;
    let mut scale = tables::timescale(mdhd)?;
    if scale == 0 {
        scale = media_scale;
        let at = if mdhd.data[0] == 1 { 20 } else { 12 };
        mdhd.data[at..at + 4].copy_from_slice(&scale.to_be_bytes());
    }
    let total = (u128::from(media) * u128::from(scale) / u128::from(media_scale.max(1))) as u64;
    let mut bounds: Vec<u64> = chapters
        .iter()
        .map(|c| ticks(c.start_ms, scale).min(total))
        .collect();
    bounds[0] = 0;
    bounds.push(total);
    let kept: Vec<(&str, u64)> = chapters
        .iter()
        .zip(bounds.windows(2))
        .filter(|(_, w)| w[1] > w[0])
        .map(|(c, w)| (c.title.as_str(), w[1] - w[0]))
        .collect();
    if kept.is_empty() {
        return Err(Error::Invalid("the chapters are outside the audio".into()));
    }
    let count = kept.len() as u32;
    let (mut data, mut stts, mut sizes, mut offsets) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (title, duration) in &kept {
        let sample = sample(title);
        let duration =
            u32::try_from(*duration).map_err(|_| Error::Invalid("a chapter is too long".into()))?;
        stts.extend_from_slice(&1u32.to_be_bytes());
        stts.extend_from_slice(&duration.to_be_bytes());
        sizes.extend_from_slice(&(sample.len() as u32).to_be_bytes());
        offsets.extend_from_slice(&(data.len() as u64).to_be_bytes());
        data.extend_from_slice(&sample);
    }
    let stsz = [count.to_be_bytes().to_vec(), sizes].concat();
    let stsc = [1u32, 1, 1]
        .iter()
        .flat_map(|n| n.to_be_bytes())
        .collect::<Vec<_>>();
    let stbl = tables::stbl_mut(trak)?;
    for name in [b"stts", b"stsc", b"stsz", b"stco", b"co64", b"stss"] {
        stbl.remove(name);
    }
    stbl.kids.push(table_box(b"stts", count, &stts));
    stbl.kids.push(table_box(b"stsc", 1, &stsc));
    stbl.kids.push(table_box(b"stsz", 0, &stsz));
    stbl.kids.push(table_box(b"co64", count, &offsets));
    tables::set_duration(
        trak.find_mut(&[b"mdia", b"mdhd"]).expect("mdhd exists"),
        total,
    )?;
    if let Some(tkhd) = trak.child_mut(b"tkhd") {
        tables::set_track_duration(tkhd, movie)?;
    }
    if let Some(ilst) = trak.find_mut(&[b"udta", b"meta", b"ilst"]) {
        ilst.kids.clear();
        for (title, _) in &kept {
            ilst.kids.push(text_item(b"\xa9nam", title));
            ilst.kids.push(text_item(b"\xa9cmt", title));
        }
    }
    Ok(Tail { trak: text, data })
}
