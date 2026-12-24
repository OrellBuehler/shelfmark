use std::path::PathBuf;
use std::time::{Duration, Instant};

use shelfmark_reader::{Book, Error, Locator, Place, Reader, Screen, Settings};

const SCREEN: Screen = Screen {
    width: 540,
    height: 1080,
    density: 1.5,
};

fn check(path: &PathBuf, folder: Option<&PathBuf>) -> Result<String, String> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let started = Instant::now();
    let book = Book::open(path).map_err(|e| e.to_string())?;
    let opened = started.elapsed();
    let reader = Reader::new(book.clone(), SCREEN, Settings::default());
    let mut problems = Vec::new();
    let mut slowest = (Duration::ZERO, 0);
    let mut pages = 0;
    let mut painting = Duration::ZERO;
    let mut painted = 0;
    for (section, entry) in book.package.sections.iter().enumerate() {
        let started = Instant::now();
        let first = match reader.page(section, 0) {
            Ok(page) => page,
            Err(Error::Broken(_)) => {
                problems.push(format!("{} breaks the engine", entry.href));
                continue;
            }
            Err(error) => {
                problems.push(format!("{}: {error}", entry.href));
                continue;
            }
        };
        if started.elapsed() > slowest.0 {
            slowest = (started.elapsed(), section);
        }
        let mut end = 0;
        for index in 0..first.count {
            let page = reader.page(section, index).map_err(|e| e.to_string())?;
            if page.start != end {
                problems.push(format!(
                    "{} page {index} starts at {} not {end}",
                    entry.href, page.start
                ));
            }
            end = page.end;
            let place = Place {
                section,
                offset: page.start,
            };
            let found = reader.page_of(place).map_err(|e| e.to_string())?;
            if found.start != page.start {
                problems.push(format!("{} page {index} isn't found again", entry.href));
            }
            if index % 10 == 0 {
                let position = reader
                    .position(section, page.start..page.start)
                    .map_err(|e| e.to_string())?;
                let located = reader.locate(&Locator {
                    cfi: Some(position.cfi.clone()),
                    ..Default::default()
                });
                if located != Some(place) {
                    problems.push(format!(
                        "{} {} gives {located:?} not {place:?}",
                        entry.href, position.cfi
                    ));
                }
            }
            if index < 2 || index == first.count - 1 {
                let started = Instant::now();
                let pixels = reader.render(page, &[]).map_err(|e| e.to_string())?;
                painting += started.elapsed();
                painted += 1;
                let blank = pixels.as_chunks::<4>().0.iter().all(|p| p == &pixels[..4]);
                if blank
                    && !reader
                        .text(section, page.start..page.end)
                        .unwrap_or_default()
                        .is_empty()
                {
                    problems.push(format!("{} page {index} is blank", entry.href));
                }
                if let Some(folder) = folder.filter(|_| section < 3 && index < 2) {
                    let file = std::fs::File::create(folder.join(format!("{name}-{section}-{index}.png")))
                        .map_err(|e| e.to_string())?;
                    let mut encoder = png::Encoder::new(file, SCREEN.width, SCREEN.height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder
                        .write_header()
                        .and_then(|mut writer| writer.write_image_data(&pixels))
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        pages += first.count;
    }
    for (_, link) in book.contents() {
        if let Some(href) = &link.href
            && reader.open(href).is_none()
        {
            problems.push(format!("the contents entry {href} leads nowhere"));
        }
    }
    let summary = format!(
        "{name}: {} parts, {pages} pages, {} contents entries, opened in {opened:.0?}, slowest part {} in {:.0?}, page drawn in {:.1?}",
        book.package.sections.len(),
        book.contents().len(),
        slowest.1,
        slowest.0,
        painting / painted.max(1),
    );
    match problems.is_empty() {
        true => Ok(summary),
        false => Err(format!("{summary}\n    {}", problems.join("\n    "))),
    }
}

fn main() {
    let mut folder = None;
    let mut books = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--pictures" {
            folder = args.next().map(PathBuf::from);
        } else {
            books.push(PathBuf::from(arg));
        }
    }
    if let Some(folder) = &folder {
        std::fs::create_dir_all(folder).expect("a folder for the pictures");
    }
    let mut failed = 0;
    for book in &books {
        match check(book, folder.as_ref()) {
            Ok(summary) => println!("ok   {summary}"),
            Err(problem) => {
                failed += 1;
                println!("FAIL {}: {problem}", book.display());
            }
        }
    }
    println!("{} books, {failed} with problems", books.len());
    std::process::exit(i32::from(failed > 0));
}
