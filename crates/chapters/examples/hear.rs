use std::path::{Path, PathBuf};
use std::time::Instant;

use shelfmark_chapters::{Ffmpeg, Speech};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ffmpeg = Ffmpeg(PathBuf::from("ffmpeg"));
    let mut speech = Speech::load(Path::new(&args[1]), Path::new(&args[2])).unwrap();
    for at in &args[4..] {
        let at: u64 = at.parse().unwrap();
        let clip = ffmpeg.clip(Path::new(&args[3]), at * 1000, at * 1000 + 30_000).unwrap();
        let now = Instant::now();
        let heard = speech.hear(&clip).unwrap();
        println!("-- {at}s in {:?}", now.elapsed());
        for piece in heard {
            println!("{:>6} {:>6} {}", piece.start_ms, piece.end_ms, piece.text);
        }
    }
}
