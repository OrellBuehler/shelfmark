use std::f32::consts::PI;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

pub const RATE: usize = 16_000;
pub const SECONDS: usize = 30;
pub const BANDS: usize = 80;
pub const FRAMES: usize = SECONDS * RATE / HOP;
const HOP: usize = 160;
const SIZE: usize = 400;
const BINS: usize = SIZE / 2 + 1;

pub struct Mel {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    filters: Vec<Vec<(usize, f32)>>,
}

fn hertz(mel: f32) -> f32 {
    match mel < 15.0 {
        true => mel * 200.0 / 3.0,
        false => 1000.0 * ((mel - 15.0) * 6.4f32.ln() / 27.0).exp(),
    }
}

fn mels(hertz: f32) -> f32 {
    match hertz < 1000.0 {
        true => hertz * 3.0 / 200.0,
        false => 15.0 + (hertz / 1000.0).ln() * 27.0 / 6.4f32.ln(),
    }
}

fn filters() -> Vec<Vec<(usize, f32)>> {
    let top = mels(RATE as f32 / 2.0);
    let edge = |n: usize| hertz(top * n as f32 / (BANDS + 1) as f32);
    (0..BANDS)
        .map(|band| {
            let (low, middle, high) = (edge(band), edge(band + 1), edge(band + 2));
            (0..BINS)
                .filter_map(|bin| {
                    let at = (bin * RATE) as f32 / SIZE as f32;
                    let weight = ((at - low) / (middle - low)).min((high - at) / (high - middle));
                    (weight > 0.0).then(|| (bin, weight * 2.0 / (high - low)))
                })
                .collect()
        })
        .collect()
}

impl Mel {
    pub fn new() -> Mel {
        let wave = |n: usize| 0.5 - 0.5 * (2.0 * PI * n as f32 / SIZE as f32).cos();
        Mel {
            fft: RealFftPlanner::new().plan_fft_forward(SIZE),
            window: (0..SIZE).map(wave).collect(),
            filters: filters(),
        }
    }

    pub fn of(&self, samples: &[f32]) -> Vec<f32> {
        let mut padded = vec![0.0; SECONDS * RATE + SIZE];
        let kept = samples.len().min(SECONDS * RATE);
        padded[SIZE / 2..SIZE / 2 + kept].copy_from_slice(&samples[..kept]);
        for n in 0..SIZE / 2 {
            padded[n] = padded[SIZE - n];
        }
        let mut out = vec![0.0f32; BANDS * FRAMES];
        let mut buffer = self.fft.make_input_vec();
        let mut spectrum = self.fft.make_output_vec();
        for frame in 0..FRAMES {
            let from = &padded[frame * HOP..];
            for (to, (sample, window)) in buffer.iter_mut().zip(from.iter().zip(&self.window)) {
                *to = sample * window;
            }
            if self.fft.process(&mut buffer, &mut spectrum).is_err() {
                continue;
            }
            for (band, filter) in self.filters.iter().enumerate() {
                let power = filter.iter().map(|(bin, weight)| spectrum[*bin].norm_sqr() * weight);
                out[band * FRAMES + frame] = power.sum::<f32>().max(1e-10).log10();
            }
        }
        let floor = out.iter().copied().fold(f32::MIN, f32::max) - 8.0;
        out.iter_mut().for_each(|value| *value = (value.max(floor) + 4.0) / 4.0);
        out
    }
}
