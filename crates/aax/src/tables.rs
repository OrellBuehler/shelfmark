use crate::error::{Error, Result};
use crate::mp4::{Name, Node, be16, be32, be64, corrupt, need};

const MAX_SAMPLES: usize = 50_000_000;

pub struct Run {
    pub first_chunk: u32,
    pub samples: u32,
}

pub struct Chunk {
    pub offset: u64,
    pub first: usize,
    pub count: usize,
}

pub struct Chunks<'a> {
    offsets: &'a [u64],
    runs: &'a [Run],
    next: usize,
    run: usize,
    sample: usize,
}

impl Iterator for Chunks<'_> {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        let offset = *self.offsets.get(self.next)?;
        let number = self.next as u64 + 1;
        while self.run + 1 < self.runs.len()
            && u64::from(self.runs[self.run + 1].first_chunk) <= number
        {
            self.run += 1;
        }
        let count = self.runs.get(self.run)?.samples as usize;
        let chunk = Chunk {
            offset,
            first: self.sample,
            count,
        };
        self.next += 1;
        self.sample = self.sample.saturating_add(count);
        Some(chunk)
    }
}

pub fn chunks<'a>(offsets: &'a [u64], runs: &'a [Run]) -> Chunks<'a> {
    Chunks {
        offsets,
        runs,
        next: 0,
        run: 0,
        sample: 0,
    }
}

pub struct Table {
    pub sizes: Vec<u32>,
    pub runs: Vec<Run>,
    pub offsets: Vec<u64>,
}

impl Table {
    pub fn read(trak: &Node) -> Result<Table> {
        let stbl = stbl(trak)?;
        let table = Table {
            sizes: sizes(stbl)?,
            runs: runs(stbl)?,
            offsets: offsets(stbl)?,
        };
        table.check()?;
        Ok(table)
    }

    pub fn chunks(&self) -> Chunks<'_> {
        chunks(&self.offsets, &self.runs)
    }

    fn check(&self) -> Result<()> {
        if self.offsets.is_empty() {
            return match self.sizes.is_empty() {
                true => Ok(()),
                false => Err(corrupt("samples have no chunk offsets")),
            };
        }
        if self.runs.is_empty()
            || self
                .runs
                .windows(2)
                .any(|w| w[0].first_chunk >= w[1].first_chunk)
        {
            return Err(corrupt("sample to chunk table is invalid"));
        }
        let mut total = 0usize;
        for chunk in self.chunks() {
            total = total
                .checked_add(chunk.count)
                .filter(|&t| t <= self.sizes.len())
                .ok_or_else(|| corrupt("sample count does not match the chunk table"))?;
        }
        if total != self.sizes.len() {
            return Err(corrupt("sample count does not match the chunk table"));
        }
        Ok(())
    }

    pub fn chunk_bytes(&self, chunk: &Chunk) -> u64 {
        self.sizes[chunk.first..chunk.first + chunk.count]
            .iter()
            .map(|&s| u64::from(s))
            .sum()
    }
}

pub fn handler(trak: &Node) -> Option<Name> {
    let hdlr = trak.find(&[b"mdia", b"hdlr"])?;
    let b = hdlr.data.get(8..12)?;
    Some([b[0], b[1], b[2], b[3]])
}

pub fn isolate_track_tags(moov: &mut Node) {
    for trak in moov.kids.iter_mut().filter(|k| &k.name == b"trak") {
        let udta = trak.kids.iter().position(|k| &k.name == b"udta");
        let mdia = trak.kids.iter().position(|k| &k.name == b"mdia");
        if let (Some(u), Some(m)) = (udta, mdia)
            && u > m
        {
            let node = trak.kids.remove(u);
            trak.kids.insert(m, node);
        }
    }
}

pub fn find_track(moov: &Node, handler_type: &Name) -> Option<usize> {
    moov.kids
        .iter()
        .position(|k| &k.name == b"trak" && handler(k).as_ref() == Some(handler_type))
}

pub fn stbl(trak: &Node) -> Result<&Node> {
    trak.find(&[b"mdia", b"minf", b"stbl"])
        .ok_or_else(|| corrupt("track has no sample table"))
}

pub fn stbl_mut(trak: &mut Node) -> Result<&mut Node> {
    trak.find_mut(&[b"mdia", b"minf", b"stbl"])
        .ok_or_else(|| corrupt("track has no sample table"))
}

fn table_box<'a>(stbl: &'a Node, name: &Name, min: usize) -> Result<&'a Node> {
    let node = stbl
        .child(name)
        .ok_or_else(|| corrupt("sample table is incomplete"))?;
    need(&node.data, min, "sample table is truncated")?;
    Ok(node)
}

fn entries<'a>(node: &'a Node, head: usize, width: usize, what: &str) -> Result<&'a [u8]> {
    need(&node.data, head, what)?;
    let count = be32(&node.data[4..]) as usize;
    let end = count
        .checked_mul(width)
        .and_then(|n| n.checked_add(head))
        .ok_or_else(|| corrupt(what))?;
    need(&node.data, end, what)?;
    Ok(&node.data[head..end])
}

fn compact_sizes(stz2: &Node) -> Result<Vec<u32>> {
    need(&stz2.data, 12, "sample size table is truncated")?;
    let field = stz2.data[7];
    let count = be32(&stz2.data[8..]) as usize;
    if count > MAX_SAMPLES {
        return Err(Error::Unsupported("too many samples".into()));
    }
    if !matches!(field, 4 | 8 | 16) {
        return Err(corrupt("sample size field size is invalid"));
    }
    let end = 12 + (count * usize::from(field)).div_ceil(8);
    need(&stz2.data, end, "sample size table is truncated")?;
    let body = &stz2.data[12..end];
    Ok(match field {
        4 => (0..count)
            .map(|i| u32::from(body[i / 2] >> (4 * (1 - i % 2)) & 15))
            .collect(),
        8 => body.iter().map(|&b| u32::from(b)).collect(),
        _ => body.chunks_exact(2).map(|b| u32::from(be16(b))).collect(),
    })
}

pub fn sizes(stbl: &Node) -> Result<Vec<u32>> {
    if let Some(stz2) = stbl.child(b"stz2")
        && stbl.child(b"stsz").is_none()
    {
        return compact_sizes(stz2);
    }
    let stsz = table_box(stbl, b"stsz", 12)?;
    let fixed = be32(&stsz.data[4..]);
    let count = be32(&stsz.data[8..]) as usize;
    if count > MAX_SAMPLES {
        return Err(Error::Unsupported("too many samples".into()));
    }
    if fixed != 0 {
        return Ok(vec![fixed; count]);
    }
    need(&stsz.data, 12 + count * 4, "sample size table is truncated")?;
    Ok(stsz.data[12..12 + count * 4]
        .chunks_exact(4)
        .map(be32)
        .collect())
}

pub fn runs(stbl: &Node) -> Result<Vec<Run>> {
    let stsc = table_box(stbl, b"stsc", 8)?;
    let body = entries(stsc, 8, 12, "sample to chunk table is truncated")?;
    Ok(body
        .chunks_exact(12)
        .map(|e| Run {
            first_chunk: be32(e),
            samples: be32(&e[4..]),
        })
        .collect())
}

pub fn offsets(stbl: &Node) -> Result<Vec<u64>> {
    if let Some(stco) = stbl.child(b"stco") {
        let body = entries(stco, 8, 4, "chunk offset table is truncated")?;
        return Ok(body.chunks_exact(4).map(|b| u64::from(be32(b))).collect());
    }
    if let Some(co64) = stbl.child(b"co64") {
        let body = entries(co64, 8, 8, "chunk offset table is truncated")?;
        return Ok(body.chunks_exact(8).map(be64).collect());
    }
    Ok(Vec::new())
}

pub fn set_offsets(stbl: &mut Node, offsets: &[u64]) {
    let index = stbl
        .kids
        .iter()
        .position(|k| &k.name == b"stco" || &k.name == b"co64");
    let wide = offsets.iter().any(|&o| o > u64::from(u32::MAX))
        || index.is_some_and(|i| &stbl.kids[i].name == b"co64");
    let mut data = vec![0u8; 4];
    data.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
    for &o in offsets {
        if wide {
            data.extend_from_slice(&o.to_be_bytes());
        } else {
            data.extend_from_slice(&(o as u32).to_be_bytes());
        }
    }
    let node = Node::leaf(if wide { b"co64" } else { b"stco" }, data);
    match index {
        Some(i) => stbl.kids[i] = node,
        None => stbl.kids.push(node),
    }
}

pub fn durations(stbl: &Node) -> Result<Vec<(u32, u32)>> {
    let stts = table_box(stbl, b"stts", 8)?;
    let body = entries(stts, 8, 8, "time to sample table is truncated")?;
    Ok(body
        .chunks_exact(8)
        .map(|e| (be32(e), be32(&e[4..])))
        .collect())
}

pub fn total_duration(runs: &[(u32, u32)]) -> u64 {
    runs.iter().fold(0u64, |sum, &(n, d)| {
        sum.saturating_add(u64::from(n) * u64::from(d))
    })
}

fn field(data: &[u8], v0: usize, v1: usize, v1_width: usize) -> Result<(usize, usize)> {
    let version = *data
        .first()
        .ok_or_else(|| corrupt("header box is truncated"))?;
    let (at, width) = if version == 1 {
        (v1, v1_width)
    } else {
        (v0, 4)
    };
    need(data, at + width, "header box is truncated")?;
    Ok((at, width))
}

fn read_field(data: &[u8], at: usize, width: usize) -> u64 {
    if width == 8 {
        be64(&data[at..])
    } else {
        u64::from(be32(&data[at..]))
    }
}

fn widen(data: &mut Vec<u8>, duration_at: usize) {
    let mut wide = vec![1];
    wide.extend_from_slice(&data[1..4]);
    for time in [&data[4..8], &data[8..12]] {
        wide.extend_from_slice(&[0; 4]);
        wide.extend_from_slice(time);
    }
    wide.extend_from_slice(&data[12..duration_at]);
    wide.extend_from_slice(&[0; 8]);
    wide.extend_from_slice(&data[duration_at + 4..]);
    *data = wide;
}

fn write_duration(data: &mut Vec<u8>, v0: usize, v1: usize, value: u64) -> Result<()> {
    let (mut at, mut width) = field(data, v0, v1, 8)?;
    if width == 4 && u32::try_from(value).is_err() {
        widen(data, v0);
        (at, width) = (v1, 8);
    }
    if width == 8 {
        data[at..at + 8].copy_from_slice(&value.to_be_bytes());
    } else {
        data[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
    }
    Ok(())
}

pub fn media_header(trak: &Node) -> Result<&Node> {
    trak.find(&[b"mdia", b"mdhd"])
        .ok_or_else(|| corrupt("track has no mdhd"))
}

pub fn timescale(header: &Node) -> Result<u32> {
    let (at, _) = field(&header.data, 12, 20, 4)?;
    Ok(be32(&header.data[at..]))
}

pub fn duration(header: &Node) -> Result<u64> {
    let (at, width) = field(&header.data, 16, 24, 8)?;
    Ok(read_field(&header.data, at, width))
}

pub fn set_timescale(header: &mut Node, value: u32) -> Result<()> {
    let (at, _) = field(&header.data, 12, 20, 4)?;
    header.data[at..at + 4].copy_from_slice(&value.to_be_bytes());
    Ok(())
}

pub fn set_duration(header: &mut Node, value: u64) -> Result<()> {
    write_duration(&mut header.data, 16, 24, value)
}

pub fn set_track_duration(tkhd: &mut Node, value: u64) -> Result<()> {
    write_duration(&mut tkhd.data, 20, 28, value)
}

pub fn track_id(tkhd: &Node) -> Result<u32> {
    let (at, _) = field(&tkhd.data, 12, 20, 4)?;
    Ok(be32(&tkhd.data[at..]))
}

pub fn set_track_id(tkhd: &mut Node, id: u32) -> Result<()> {
    let (at, _) = field(&tkhd.data, 12, 20, 4)?;
    tkhd.data[at..at + 4].copy_from_slice(&id.to_be_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stbl_with(name: &Name) -> Node {
        let mut stbl = Node::boxed(b"stbl", Vec::new(), Vec::new());
        set_offsets(&mut stbl, &[10, 20]);
        assert_eq!(&stbl.kids[0].name, name);
        stbl
    }

    #[test]
    fn small_offsets_stay_narrow() {
        let stbl = stbl_with(b"stco");
        assert_eq!(offsets(&stbl).unwrap(), [10, 20]);
    }

    #[test]
    fn large_offsets_become_wide() {
        let mut stbl = stbl_with(b"stco");
        let big = u64::from(u32::MAX) + 5;
        set_offsets(&mut stbl, &[10, big]);
        assert_eq!(stbl.kids.len(), 1);
        assert_eq!(&stbl.kids[0].name, b"co64");
        assert_eq!(offsets(&stbl).unwrap(), [10, big]);
        set_offsets(&mut stbl, &[1, 2]);
        assert_eq!(&stbl.kids[0].name, b"co64");
    }

    fn stz2(field: u8, count: u32, body: &[u8]) -> Node {
        let mut data = vec![0, 0, 0, 0, 0, 0, 0, field];
        data.extend_from_slice(&count.to_be_bytes());
        data.extend_from_slice(body);
        Node::boxed(b"stbl", Vec::new(), vec![Node::leaf(b"stz2", data)])
    }

    #[test]
    fn compact_sample_sizes_have_three_widths() {
        assert_eq!(
            sizes(&stz2(16, 3, &[0, 1, 0x12, 0x34, 0xff, 0xff])).unwrap(),
            [1, 0x1234, 0xffff]
        );
        assert_eq!(sizes(&stz2(8, 3, &[7, 0, 255])).unwrap(), [7, 0, 255]);
        assert_eq!(sizes(&stz2(4, 4, &[0x1f, 0xa0])).unwrap(), [1, 15, 10, 0]);
        assert_eq!(sizes(&stz2(4, 3, &[0x1f, 0xa0])).unwrap(), [1, 15, 10]);
        assert_eq!(sizes(&stz2(4, 0, &[])).unwrap(), Vec::<u32>::new());
    }

    #[test]
    fn broken_compact_sample_sizes_are_corrupt() {
        assert!(matches!(
            sizes(&stz2(12, 1, &[0, 0])),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(
            sizes(&stz2(16, 2, &[0, 1, 0])),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(
            sizes(&stz2(4, 5, &[0, 0])),
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(
            sizes(&stz2(8, u32::MAX, &[0])),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn samples_need_chunk_offsets() {
        let table = |sizes: Vec<u32>, offsets: Vec<u64>| Table {
            runs: vec![Run {
                first_chunk: 1,
                samples: 2,
            }],
            sizes,
            offsets,
        };
        assert!(matches!(
            table(vec![1, 2], vec![]).check(),
            Err(Error::Corrupt(_))
        ));
        assert!(table(vec![], vec![]).check().is_ok());
        assert!(table(vec![1, 2], vec![10]).check().is_ok());
        assert!(table(vec![1, 2, 3], vec![10]).check().is_err());
        assert!(table(vec![1], vec![10]).check().is_err());
    }

    fn header(version: u8, tail: usize) -> Node {
        let mut data = vec![version, 0, 0, 3];
        let wide = version == 1;
        data.extend((1..=if wide { 16 } else { 8 }).map(|i| i as u8));
        data.extend_from_slice(&[0, 0, 0x56, 0x22]);
        data.extend(vec![0; if wide { 8 } else { 4 }]);
        data.extend((0..tail).map(|i| 0xa0 + i as u8));
        Node::leaf(b"mdhd", data)
    }

    #[test]
    fn a_duration_beyond_32_bits_upgrades_the_header() {
        let mut mdhd = header(0, 4);
        set_duration(&mut mdhd, 7).unwrap();
        assert_eq!(
            (mdhd.data[0], mdhd.data.len(), duration(&mdhd).unwrap()),
            (0, 24, 7)
        );
        let big = u64::from(u32::MAX) + 9;
        set_duration(&mut mdhd, big).unwrap();
        assert_eq!(mdhd.data.len(), 24 + 12);
        assert_eq!(mdhd.data[..4], [1, 0, 0, 3]);
        assert_eq!(mdhd.data[4..12], [0, 0, 0, 0, 1, 2, 3, 4]);
        assert_eq!(mdhd.data[12..20], [0, 0, 0, 0, 5, 6, 7, 8]);
        assert_eq!(timescale(&mdhd).unwrap(), 22050);
        assert_eq!(duration(&mdhd).unwrap(), big);
        assert_eq!(mdhd.data[32..], [0xa0, 0xa1, 0xa2, 0xa3]);
        set_duration(&mut mdhd, 5).unwrap();
        assert_eq!(
            (mdhd.data[0], mdhd.data.len(), duration(&mdhd).unwrap()),
            (1, 36, 5)
        );
    }

    #[test]
    fn a_track_header_keeps_its_id_when_upgraded() {
        let mut data = vec![0, 0, 0, 3];
        data.extend_from_slice(&[0; 8]);
        data.extend_from_slice(&7u32.to_be_bytes());
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(&100u32.to_be_bytes());
        data.extend_from_slice(&[0xee; 60]);
        let mut tkhd = Node::leaf(b"tkhd", data);
        set_track_duration(&mut tkhd, u64::MAX).unwrap();
        assert_eq!(tkhd.data[0], 1);
        assert_eq!(track_id(&tkhd).unwrap(), 7);
        assert_eq!(be64(&tkhd.data[28..]), u64::MAX);
        assert_eq!(tkhd.data.len(), 24 + 8 + 60 + 4);
        assert!(tkhd.data[36..].iter().all(|&b| b == 0xee));
        set_track_id(&mut tkhd, 9).unwrap();
        assert_eq!(track_id(&tkhd).unwrap(), 9);
    }

    #[test]
    fn chunks_follow_runs() {
        let runs = [
            Run {
                first_chunk: 1,
                samples: 3,
            },
            Run {
                first_chunk: 3,
                samples: 2,
            },
        ];
        let offsets = [100, 200, 300, 400];
        let all: Vec<_> = chunks(&offsets, &runs)
            .map(|c| (c.first, c.count))
            .collect();
        assert_eq!(all, [(0, 3), (3, 3), (6, 2), (8, 2)]);
    }
}
