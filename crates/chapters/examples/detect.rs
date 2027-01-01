use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use shelfmark_chapters::*;

struct File(Ffmpeg, PathBuf, Speech, usize);

impl Ear for File {
    fn hear(&mut self, from: u64, to: u64) -> Result<Vec<Piece>> {
        self.3 += 1;
        let clip = self.0.clip(&self.1, from, to)?;
        let heard = self.2.hear(&clip)?;
        Ok(heard.into_iter().map(|p| Piece { start_ms: from + p.start_ms, end_ms: from + p.end_ms, text: p.text }).collect())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ffmpeg = Ffmpeg(PathBuf::from("/usr/bin/ffmpeg"));
    let path = PathBuf::from(&args[3]);
    let cancel = AtomicBool::new(false);
    let now = Instant::now();
    let sound = Sound { rate: 16_000, channels: 1, kbps: 64 };
    let loud = ffmpeg.measure(&[path.clone()], &sound, None, &cancel, &|_| {}).unwrap().loudness;
    let pauses = loud.pauses(350);
    println!("{} ms, {} pauses in {:?}", loud.length_ms(), pauses.len(), now.elapsed());
    let truth: Vec<u64> = args.get(5).map(|t| std::fs::read_to_string(t).unwrap().lines().map(|l| l.parse().unwrap()).collect()).unwrap_or_default();
    let tracks = if std::env::var("TRACKS").is_ok() { truth.clone() } else { Vec::new() };
    let speech = Speech::load(Path::new(&args[1]), Path::new(&args[2])).unwrap();
    let mut file = File(ffmpeg, path, speech, 0);
    let found = if args[4] == "-" {
        Headings { pauses: &pauses, tracks: &tracks, length_ms: loud.length_ms(), ear: &mut file, cancel: &cancel, progress: &|_, _| {} }.run().unwrap()
    } else {
        let text = Text::open(Path::new(&args[4])).unwrap();
        println!("{} words, {} chapters", text.len(), text.chapters.len());
        Search::new(&text, (&pauses, &tracks), loud.length_ms(), &mut file, &cancel, &|_, _| {}).run().unwrap().unwrap_or_default()
    };
    println!("{} calls, {:?}", file.3, now.elapsed());
    for f in found {
        let near = truth.iter().min_by_key(|t| t.abs_diff(f.start_ms));
        println!("{:>9} {:>7} {} {}", f.start_ms, near.map_or(0, |t| f.start_ms as i64 - *t as i64), f.sure, f.title);
    }
}
