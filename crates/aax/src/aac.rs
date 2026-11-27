use crate::fixup::Asc;

const SCE: u32 = 0;
const CPE: u32 = 1;
const CCE: u32 = 2;
const DSE: u32 = 4;
const PCE: u32 = 5;
const FIL: u32 = 6;
const END: u32 = 7;
const EIGHT_SHORT: u32 = 2;
const RESERVED_CODEBOOK: u32 = 12;
const LONG_BANDS: [u32; 13] = [41, 41, 47, 49, 49, 51, 47, 47, 43, 43, 43, 40, 40];
const SHORT_BANDS: [u32; 13] = [12, 12, 12, 14, 14, 14, 15, 15, 15, 15, 15, 15, 15];
const MAX_RATE_INDEX: u32 = 12;

enum Fault {
    Short,
    Invalid,
}

type Parse<T = ()> = Result<T, Fault>;

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn take(&mut self, n: usize) -> Parse<u32> {
        let end = self.pos + n;
        if end > self.data.len() * 8 {
            return Err(Fault::Short);
        }
        let mut value = 0;
        for i in self.pos..end {
            value = value << 1 | u32::from(self.data[i / 8] >> (7 - i % 8) & 1);
        }
        self.pos = end;
        Ok(value)
    }

    fn flag(&mut self) -> Parse<bool> {
        Ok(self.take(1)? == 1)
    }

    fn skip(&mut self, n: usize) -> Parse {
        let end = self.pos + n;
        if end > self.data.len() * 8 {
            return Err(Fault::Short);
        }
        self.pos = end;
        Ok(())
    }

    fn align(&mut self) {
        self.pos = self.pos.next_multiple_of(8);
    }
}

struct Ics {
    short: bool,
    bands: u32,
    groups: usize,
}

pub fn plausible(frame: &[u8], asc: &Asc) -> bool {
    let mut bits = Bits {
        data: frame,
        pos: 0,
    };
    !matches!(elements(&mut bits, asc), Err(Fault::Invalid))
}

fn elements(bits: &mut Bits, asc: &Asc) -> Parse {
    loop {
        match bits.take(3)? {
            DSE => data_stream(bits)?,
            PCE => program_config(bits)?,
            FIL => fill(bits)?,
            END => return Err(Fault::Invalid),
            CCE => return Ok(()),
            id => return channel_element(bits, id, asc),
        }
    }
}

fn fits(channels: u32, id: u32) -> bool {
    match channels {
        1 => id == SCE || id == CPE,
        2 => id == CPE,
        3..=7 => id == SCE,
        _ => true,
    }
}

fn channel_element(bits: &mut Bits, id: u32, asc: &Asc) -> Parse {
    if !fits(asc.channels, id) {
        return Err(Fault::Invalid);
    }
    bits.skip(4)?;
    if id == CPE {
        pair(bits, asc.rate)
    } else {
        single(bits, asc.rate)
    }
}

fn single(bits: &mut Bits, rate: u32) -> Parse {
    bits.skip(8)?;
    let ics = ics_info(bits, rate)?;
    sections(bits, &ics)
}

fn pair(bits: &mut Bits, rate: u32) -> Parse {
    if !bits.flag()? {
        return single(bits, rate);
    }
    let ics = ics_info(bits, rate)?;
    match bits.take(2)? {
        1 => bits.skip(ics.groups * ics.bands as usize)?,
        3 => return Err(Fault::Invalid),
        _ => {}
    }
    bits.skip(8)?;
    sections(bits, &ics)
}

fn ics_info(bits: &mut Bits, rate: u32) -> Parse<Ics> {
    if bits.flag()? {
        return Err(Fault::Invalid);
    }
    let short = bits.take(2)? == EIGHT_SHORT;
    bits.skip(1)?;
    let (width, limits) = if short {
        (4, &SHORT_BANDS)
    } else {
        (6, &LONG_BANDS)
    };
    let bands = bits.take(width)?;
    if limits
        .get(rate as usize)
        .is_some_and(|&limit| bands > limit)
    {
        return Err(Fault::Invalid);
    }
    let groups = if short {
        8 - bits.take(7)?.count_ones() as usize
    } else if bits.flag()? {
        return Err(Fault::Invalid);
    } else {
        1
    };
    Ok(Ics {
        short,
        bands,
        groups,
    })
}

fn sections(bits: &mut Bits, ics: &Ics) -> Parse {
    let (width, escape) = if ics.short { (3, 7) } else { (5, 31) };
    for _ in 0..ics.groups {
        let mut covered = 0;
        while covered < ics.bands {
            if bits.take(4)? == RESERVED_CODEBOOK {
                return Err(Fault::Invalid);
            }
            loop {
                let step = bits.take(width)?;
                covered += step;
                if covered > ics.bands {
                    return Err(Fault::Invalid);
                }
                if step != escape {
                    break;
                }
            }
        }
    }
    Ok(())
}

fn data_stream(bits: &mut Bits) -> Parse {
    bits.skip(4)?;
    let aligned = bits.flag()?;
    let mut count = bits.take(8)?;
    if count == 255 {
        count += bits.take(8)?;
    }
    if aligned {
        bits.align();
    }
    bits.skip(count as usize * 8)
}

fn fill(bits: &mut Bits) -> Parse {
    let mut count = bits.take(4)?;
    if count == 15 {
        count = count + bits.take(8)? - 1;
    }
    bits.skip(count as usize * 8)
}

fn program_config(bits: &mut Bits) -> Parse {
    bits.skip(6)?;
    if bits.take(4)? > MAX_RATE_INDEX {
        return Err(Fault::Invalid);
    }
    let [front, side, back] = [bits.take(4)?, bits.take(4)?, bits.take(4)?];
    let [lfe, assoc, cc] = [bits.take(2)?, bits.take(3)?, bits.take(4)?];
    for width in [4, 4, 3] {
        if bits.flag()? {
            bits.skip(width)?;
        }
    }
    bits.skip(5 * (front + side + back + cc) as usize + 4 * (lfe + assoc) as usize)?;
    bits.align();
    let comment = bits.take(8)?;
    bits.skip(comment as usize * 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Writer {
        bytes: Vec<u8>,
        used: usize,
    }

    impl Writer {
        fn put(&mut self, value: u32, width: usize) -> &mut Self {
            for i in (0..width).rev() {
                if self.used.is_multiple_of(8) {
                    self.bytes.push(0);
                }
                *self.bytes.last_mut().unwrap() |= ((value >> i & 1) as u8) << (7 - self.used % 8);
                self.used += 1;
            }
            self
        }

        fn frame(&self) -> Vec<u8> {
            let mut bytes = self.bytes.clone();
            bytes.resize(bytes.len().max(24), 0x55);
            bytes
        }
    }

    fn asc(channels: u32) -> Asc {
        Asc::new(2, 7, channels)
    }

    fn long_ics(w: &mut Writer, bands: u32) {
        w.put(0, 1).put(0, 2).put(1, 1).put(bands, 6).put(0, 1);
    }

    fn mono(bands: u32, sections: &[(u32, &[u32])]) -> Writer {
        let mut w = Writer::default();
        w.put(SCE, 3).put(0, 4).put(120, 8);
        long_ics(&mut w, bands);
        for &(codebook, steps) in sections {
            w.put(codebook, 4);
            for &step in steps {
                w.put(step, 5);
            }
        }
        w
    }

    fn short_header(w: &mut Writer, bands: u32, grouping: u32) {
        w.put(SCE, 3).put(0, 4).put(120, 8);
        w.put(0, 1)
            .put(2, 2)
            .put(0, 1)
            .put(bands, 4)
            .put(grouping, 7);
    }

    #[test]
    fn a_plain_mono_frame_is_plausible() {
        assert!(plausible(
            &mono(10, &[(5, &[4]), (1, &[6])]).frame(),
            &asc(1)
        ));
    }

    #[test]
    fn the_reserved_bit_must_be_clear() {
        let mut w = Writer::default();
        w.put(SCE, 3)
            .put(0, 4)
            .put(120, 8)
            .put(1, 1)
            .put(0, 2)
            .put(1, 1);
        w.put(10, 6).put(0, 1).put(5, 4).put(10, 5);
        assert!(!plausible(&w.frame(), &asc(1)));
    }

    #[test]
    fn long_windows_cannot_use_prediction_in_aac_lc() {
        let mut w = Writer::default();
        w.put(SCE, 3)
            .put(0, 4)
            .put(120, 8)
            .put(0, 1)
            .put(0, 2)
            .put(1, 1);
        w.put(10, 6).put(1, 1).put(5, 4).put(10, 5);
        assert!(!plausible(&w.frame(), &asc(1)));
    }

    #[test]
    fn the_band_count_is_limited_by_the_sampling_rate() {
        assert!(plausible(&mono(47, &[(1, &[31, 16])]).frame(), &asc(1)));
        assert!(!plausible(&mono(48, &[(1, &[31, 17])]).frame(), &asc(1)));
        let at_8k = Asc::new(2, 11, 1);
        assert!(plausible(&mono(40, &[(1, &[31, 9])]).frame(), &at_8k));
        assert!(!plausible(&mono(41, &[(1, &[31, 10])]).frame(), &at_8k));
        let explicit = Asc::new(2, 15, 1);
        assert!(plausible(
            &mono(63, &[(1, &[31, 31, 1])]).frame(),
            &explicit
        ));
    }

    #[test]
    fn sections_must_fill_the_bands_exactly_and_avoid_the_reserved_codebook() {
        assert!(!plausible(
            &mono(10, &[(5, &[4]), (12, &[6])]).frame(),
            &asc(1)
        ));
        assert!(!plausible(
            &mono(10, &[(5, &[4]), (1, &[7])]).frame(),
            &asc(1)
        ));
        assert!(plausible(
            &mono(10, &[(5, &[4]), (13, &[0]), (14, &[6])]).frame(),
            &asc(1)
        ));
        assert!(plausible(&mono(40, &[(1, &[31, 9])]).frame(), &asc(1)));
        assert!(!plausible(&mono(40, &[(1, &[31, 10])]).frame(), &asc(1)));
    }

    #[test]
    fn short_windows_use_groups_and_three_bit_section_lengths() {
        let group = |w: &mut Writer, last: u32| {
            w.put(1, 4).put(7, 3).put(7, 3).put(last, 3);
        };
        let mut w = Writer::default();
        short_header(&mut w, 14, 0b1101101);
        (0..3).for_each(|_| group(&mut w, 0));
        assert!(plausible(&w.frame(), &asc(1)));
        let mut w = Writer::default();
        short_header(&mut w, 14, 0b1101101);
        group(&mut w, 0);
        group(&mut w, 1);
        assert!(!plausible(&w.frame(), &asc(1)));
        let mut w = Writer::default();
        short_header(&mut w, 14, 0b1111111);
        group(&mut w, 0);
        assert!(plausible(&w.frame(), &asc(1)));
        let mut w = Writer::default();
        short_header(&mut w, 13, 0);
        assert!(!plausible(&w.frame(), &Asc::new(2, 0, 1)));
    }

    #[test]
    fn the_first_channel_element_must_match_the_channel_configuration() {
        let pair = |tag: u32| {
            let mut w = Writer::default();
            w.put(CPE, 3).put(tag, 4).put(1, 1);
            long_ics(&mut w, 10);
            w.put(2, 2).put(100, 8).put(1, 4).put(10, 5);
            w
        };
        assert!(plausible(&pair(0).frame(), &asc(2)));
        assert!(plausible(&pair(3).frame(), &asc(2)));
        assert!(plausible(&pair(0).frame(), &asc(1)));
        assert!(!plausible(&pair(0).frame(), &asc(3)));
        assert!(plausible(&pair(0).frame(), &asc(0)));
        assert!(!plausible(&mono(10, &[(1, &[10])]).frame(), &asc(2)));
        assert!(plausible(&mono(10, &[(1, &[10])]).frame(), &asc(6)));
        let mut lfe = Writer::default();
        lfe.put(3, 3).put(0, 4).put(100, 8);
        long_ics(&mut lfe, 4);
        lfe.put(1, 4).put(4, 5);
        assert!(!plausible(&lfe.frame(), &asc(6)));
        assert!(plausible(&lfe.frame(), &asc(0)));
    }

    #[test]
    fn a_pair_cannot_signal_the_reserved_mid_side_mode() {
        for (mask, ok) in [(0, true), (1, true), (2, true), (3, false)] {
            let mut w = Writer::default();
            w.put(CPE, 3).put(0, 4).put(1, 1);
            long_ics(&mut w, 3);
            w.put(mask, 2);
            if mask == 1 {
                w.put(0b101, 3);
            }
            w.put(100, 8).put(1, 4).put(3, 5);
            assert_eq!(plausible(&w.frame(), &asc(2)), ok, "mask {mask}");
        }
    }

    #[test]
    fn a_pair_without_a_common_window_has_its_own_header() {
        let mut w = Writer::default();
        w.put(CPE, 3).put(0, 4).put(0, 1).put(100, 8);
        long_ics(&mut w, 5);
        w.put(1, 4).put(5, 5);
        assert!(plausible(&w.frame(), &asc(2)));
        let mut w = Writer::default();
        w.put(CPE, 3).put(0, 4).put(0, 1).put(100, 8).put(1, 1);
        assert!(!plausible(&w.frame(), &asc(2)));
    }

    #[test]
    fn fill_data_and_program_config_elements_are_skipped() {
        let mut w = Writer::default();
        w.put(FIL, 3).put(15, 4).put(14, 8);
        for _ in 0..28 {
            w.put(0x41, 8);
        }
        let mut with_fill = Writer {
            bytes: w.bytes.clone(),
            used: w.used,
        };
        with_fill.put(SCE, 3).put(0, 4).put(100, 8);
        long_ics(&mut with_fill, 6);
        with_fill.put(1, 4).put(6, 5);
        assert!(plausible(&with_fill.frame(), &asc(1)));
        let mut broken = Writer {
            bytes: w.bytes.clone(),
            used: w.used,
        };
        broken.put(SCE, 3).put(0, 4).put(100, 8).put(1, 1);
        broken.put(0, 8);
        assert!(!plausible(&broken.frame(), &asc(1)));
        let mut data = Writer::default();
        data.put(DSE, 3).put(0, 4).put(1, 1).put(3, 8);
        data.put(0xabcdef, 24);
        data.put(SCE, 3).put(0, 4).put(100, 8);
        long_ics(&mut data, 6);
        data.put(1, 4).put(6, 5);
        assert!(plausible(&data.frame(), &asc(1)));
        let mut pce = Writer::default();
        pce.put(PCE, 3)
            .put(0, 4)
            .put(1, 2)
            .put(7, 4)
            .put(1, 4)
            .put(0, 4)
            .put(0, 4);
        pce.put(0, 2).put(0, 3).put(0, 4).put(0, 3);
        pce.put(0b1_0000, 5);
        pce.put(0, 6).put(0, 8);
        pce.put(SCE, 3).put(0, 4).put(100, 8);
        long_ics(&mut pce, 6);
        pce.put(1, 4).put(6, 5);
        assert!(plausible(&pce.frame(), &asc(0)));
        let full = |reserved: u32, fills: usize| {
            let mut w = Writer::default();
            for _ in 0..fills {
                w.put(FIL, 3).put(0, 4);
            }
            w.put(PCE, 3).put(2, 4).put(1, 2).put(7, 4);
            w.put(1, 4)
                .put(1, 4)
                .put(1, 4)
                .put(1, 2)
                .put(0, 3)
                .put(1, 4);
            w.put(1, 1)
                .put(3, 4)
                .put(1, 1)
                .put(5, 4)
                .put(1, 1)
                .put(0b101, 3);
            w.put(0b1_0001, 5).put(0b0_0010, 5).put(0b1_0100, 5);
            w.put(0b0111, 4).put(0b1_0011, 5);
            w.put(0, (8 - w.used % 8) % 8).put(2, 8).put(0x6869, 16);
            w.put(SCE, 3)
                .put(2, 4)
                .put(100, 8)
                .put(reserved, 1)
                .put(0, 2);
            w.put(1, 1).put(6, 6).put(0, 1).put(1, 4).put(6, 5);
            w
        };
        for fills in [0, 7] {
            assert!(plausible(&full(0, fills).frame(), &asc(0)), "{fills}");
            assert!(!plausible(&full(1, fills).frame(), &asc(0)), "{fills}");
        }
        let mut bad_rate = Writer::default();
        bad_rate.put(PCE, 3).put(0, 6).put(14, 4).put(0, 32);
        assert!(!plausible(&bad_rate.frame(), &asc(0)));
    }

    #[test]
    fn an_empty_frame_and_cut_off_frames_are_judged_by_what_is_there() {
        let mut end = Writer::default();
        end.put(END, 3);
        assert!(!plausible(&end.frame(), &asc(1)));
        assert!(plausible(&[0x00; 16][..2], &asc(1)));
        assert!(plausible(&[], &asc(1)));
        assert!(plausible(&mono(40, &[(1, &[31, 9])]).frame()[..5], &asc(1)));
    }

    #[test]
    fn every_prefix_of_every_frame_is_handled() {
        let frame = mono(10, &[(5, &[4]), (1, &[6])]).frame();
        for len in 0..=frame.len() {
            for channels in 0..16 {
                plausible(&frame[..len], &asc(channels));
            }
        }
        let mut noise = 0x9e37_79b9u32;
        for _ in 0..20_000 {
            let frame: Vec<u8> = (0..24)
                .map(|_| {
                    noise ^= noise << 13;
                    noise ^= noise >> 17;
                    noise ^= noise << 5;
                    noise as u8
                })
                .collect();
            plausible(&frame, &asc(noise % 16));
        }
    }
}
