use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crate::{Error, Result};

const FRAME_MS: u64 = 20;
const FRAMES_A_TURN: usize = 500;
const SILENCE: usize = 50;

#[derive(Clone)]
pub struct Ffmpeg(pub PathBuf);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub rate: u32,
    pub channels: u8,
    pub kbps: u32,
}

pub struct Measured {
    pub loudness: Loudness,
    pub starts_ms: Vec<u64>,
}

struct Running {
    child: Child,
    said: Option<JoinHandle<String>>,
}

fn last_line(mut from: ChildStderr) -> String {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n @ 1..) = from.read(&mut chunk) {
        kept.extend_from_slice(&chunk[..n]);
        let extra = kept.len().saturating_sub(2000);
        kept.drain(..extra);
    }
    let said = String::from_utf8_lossy(&kept);
    said.trim().lines().last().unwrap_or("it stopped early").to_string()
}

impl Running {
    fn start(mut command: Command) -> Result<Running> {
        let mut child = command.stderr(Stdio::piped()).spawn()?;
        let said = child.stderr.take().map(|from| std::thread::spawn(|| last_line(from)));
        Ok(Running { child, said })
    }

    fn finish(mut self) -> Result<()> {
        drop(self.child.stdin.take());
        let good = self.child.wait()?.success();
        let said = self.said.take().and_then(|said| said.join().ok());
        match good {
            true => Ok(()),
            false => Err(Error::Audio(said.unwrap_or_default())),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

fn level(frame: &[u8]) -> u8 {
    let samples = frame.chunks_exact(2);
    let power: f32 = samples.map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])).powi(2)).sum();
    (10.0 * (power / (frame.len() / 2) as f32).max(1.0).log10()) as u8
}

fn fill(from: &mut impl Read, turn: &mut [u8]) -> Result<usize> {
    let mut have = 0;
    while have < turn.len() {
        match from.read(&mut turn[have..])? {
            0 => break,
            n => have += n,
        }
    }
    Ok(have)
}

impl Ffmpeg {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.0);
        command.args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-y"]);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        command
    }

    pub fn works(&self) -> bool {
        let mut command = self.command();
        command.arg("-version").stderr(Stdio::null());
        command.status().is_ok_and(|status| status.success())
    }

    fn decode(&self, path: &Path, part: Option<(u64, u64)>, sound: &Sound) -> Result<Running> {
        let mut command = self.command();
        if let Some((from, to)) = part {
            command.args(["-ss", &seconds(from), "-t", &seconds(to.saturating_sub(from))]);
        }
        command.arg("-i").arg(path).args(["-map", "0:a:0", "-f", "s16le"]);
        command.args(["-ac", &sound.channels.to_string(), "-ar", &sound.rate.to_string(), "pipe:1"]);
        command.stdout(Stdio::piped());
        Running::start(command)
    }

    fn encode(&self, out: &Path, sound: &Sound) -> Result<Running> {
        let mut command = self.command();
        command.args(["-f", "s16le", "-ar", &sound.rate.to_string(), "-ac", &sound.channels.to_string()]);
        command.args(["-i", "pipe:0", "-c:a", "aac", "-b:a", &format!("{}k", sound.kbps)]);
        command.args(["-f", "ipod", "-brand", "M4B "]).arg(out);
        command.stdin(Stdio::piped());
        Running::start(command)
    }

    pub fn clip(&self, path: &Path, from_ms: u64, to_ms: u64) -> Result<Vec<f32>> {
        let sound = Sound {
            rate: crate::mel::RATE as u32,
            channels: 1,
            kbps: 0,
        };
        let mut running = self.decode(path, Some((from_ms, to_ms)), &sound)?;
        let mut bytes = Vec::new();
        if let Some(mut out) = running.child.stdout.take() {
            out.read_to_end(&mut bytes)?;
        }
        running.finish()?;
        let samples = bytes.chunks_exact(2);
        Ok(samples.map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect())
    }

    pub fn measure(
        &self,
        tracks: &[PathBuf],
        sound: &Sound,
        out: Option<&Path>,
        cancel: &AtomicBool,
        progress: &dyn Fn(u64),
    ) -> Result<Measured> {
        let mut encoder = out.map(|out| self.encode(out, sound)).transpose()?;
        let mut into: Option<ChildStdin> = encoder.as_mut().and_then(|encoder| encoder.child.stdin.take());
        let frame = sound.rate as usize / SILENCE * usize::from(sound.channels) * 2;
        let mut turn = vec![0u8; frame * FRAMES_A_TURN];
        let mut levels = Vec::new();
        let mut starts_ms = Vec::new();
        for track in tracks {
            starts_ms.push(levels.len() as u64 * FRAME_MS);
            let mut decoder = self.decode(track, None, sound)?;
            let Some(from) = decoder.child.stdout.take() else {
                continue;
            };
            let mut from = BufReader::with_capacity(1 << 16, from);
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                progress(levels.len() as u64 * FRAME_MS);
                let have = fill(&mut from, &mut turn)?;
                let whole = have.div_ceil(frame) * frame;
                turn[have..whole].fill(0);
                levels.extend(turn[..whole].chunks_exact(frame).map(level));
                if let Some(into) = &mut into
                    && into.write_all(&turn[..whole]).is_err()
                {
                    break;
                }
                if have < turn.len() {
                    break;
                }
            }
            decoder.finish()?;
        }
        drop(into);
        if let Some(encoder) = encoder {
            encoder.finish()?;
        }
        if let Some(out) = out {
            File::open(out)?.sync_all()?;
        }
        Ok(Measured {
            loudness: Loudness(levels),
            starts_ms,
        })
    }
}

pub struct Loudness(pub Vec<u8>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Pause {
    pub fn length(&self) -> u64 {
        self.end_ms - self.start_ms
    }
}

impl Loudness {
    pub fn length_ms(&self) -> u64 {
        self.0.len() as u64 * FRAME_MS
    }

    fn quiet(&self) -> u8 {
        let mut counts = [0usize; 256];
        self.0.iter().for_each(|level| counts[usize::from(*level)] += 1);
        let share = |part: f64| {
            let wanted = (self.0.len() as f64 * part) as usize;
            let mut seen = 0;
            let place = counts.iter().position(|count| {
                seen += count;
                seen > wanted
            });
            place.unwrap_or(0) as f64
        };
        let (floor, voice) = (share(0.03), share(0.75));
        (floor + (voice - floor) * 0.35) as u8
    }

    pub fn pauses(&self, shortest_ms: u64) -> Vec<Pause> {
        const BLIP: usize = 3;
        let quiet = self.quiet();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (at, level) in self.0.iter().enumerate() {
            if *level > quiet {
                continue;
            }
            match runs.last_mut() {
                Some((_, end)) if at - *end <= BLIP => *end = at + 1,
                _ => runs.push((at, at + 1)),
            }
        }
        let ms = |frame: usize| frame as u64 * FRAME_MS;
        let pauses = runs.into_iter().map(|(from, to)| Pause {
            start_ms: ms(from),
            end_ms: ms(to),
        });
        pauses.filter(|pause| pause.length() >= shortest_ms).collect()
    }
}
