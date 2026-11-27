use crate::error::{Error, Result};
use crate::mp4::{Name, Node, be32, be64, corrupt, need};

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
        self.sample += count;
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
            return Ok(());
        }
        if self.runs.is_empty()
            || self
                .runs
                .windows(2)
                .any(|w| w[0].first_chunk >= w[1].first_chunk)
        {
            return Err(corrupt("sample to chunk table is invalid"));
        }
        let total: usize = self.chunks().map(|c| c.count).sum();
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

pub fn sizes(stbl: &Node) -> Result<Vec<u32>> {
    if stbl.child(b"stz2").is_some() {
        return Err(Error::Unsupported("compact sample sizes (stz2)".into()));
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
    let count = be32(&stsc.data[4..]) as usize;
    need(
        &stsc.data,
        8 + count.saturating_mul(12),
        "sample to chunk table is truncated",
    )?;
    Ok(stsc.data[8..8 + count * 12]
        .chunks_exact(12)
        .map(|e| Run {
            first_chunk: be32(e),
            samples: be32(&e[4..]),
        })
        .collect())
}

pub fn offsets(stbl: &Node) -> Result<Vec<u64>> {
    if let Some(stco) = stbl.child(b"stco") {
        need(&stco.data, 8, "chunk offset table is truncated")?;
        let count = be32(&stco.data[4..]) as usize;
        need(
            &stco.data,
            8 + count.saturating_mul(4),
            "chunk offset table is truncated",
        )?;
        return Ok(stco.data[8..8 + count * 4]
            .chunks_exact(4)
            .map(|b| u64::from(be32(b)))
            .collect());
    }
    if let Some(co64) = stbl.child(b"co64") {
        need(&co64.data, 8, "chunk offset table is truncated")?;
        let count = be32(&co64.data[4..]) as usize;
        need(
            &co64.data,
            8 + count.saturating_mul(8),
            "chunk offset table is truncated",
        )?;
        return Ok(co64.data[8..8 + count * 8]
            .chunks_exact(8)
            .map(be64)
            .collect());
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
    let count = be32(&stts.data[4..]) as usize;
    need(
        &stts.data,
        8 + count.saturating_mul(8),
        "time to sample table is truncated",
    )?;
    Ok(stts.data[8..8 + count * 8]
        .chunks_exact(8)
        .map(|e| (be32(e), be32(&e[4..])))
        .collect())
}

pub fn total_duration(runs: &[(u32, u32)]) -> u64 {
    runs.iter().map(|&(n, d)| u64::from(n) * u64::from(d)).sum()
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

fn write_field(data: &mut [u8], at: usize, width: usize, value: u64) {
    if width == 8 {
        data[at..at + 8].copy_from_slice(&value.to_be_bytes());
    } else {
        data[at..at + 4].copy_from_slice(&(value as u32).to_be_bytes());
    }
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

pub fn set_duration(header: &mut Node, value: u64) -> Result<()> {
    let (at, width) = field(&header.data, 16, 24, 8)?;
    write_field(&mut header.data, at, width, value);
    Ok(())
}

pub fn set_track_duration(tkhd: &mut Node, value: u64) -> Result<()> {
    let (at, width) = field(&tkhd.data, 20, 28, 8)?;
    write_field(&mut tkhd.data, at, width, value);
    Ok(())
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
