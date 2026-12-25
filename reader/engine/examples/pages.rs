use std::path::PathBuf;
use std::time::Instant;

use shelfmark_reader::{Book, Reader, Screen, Settings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let book = args
        .next()
        .ok_or("usage: pages <book.epub> <folder> [first page] [pages]")?;
    let folder = PathBuf::from(args.next().ok_or("no folder")?);
    let first: usize = args.next().map_or(Ok(0), |n| n.parse())?;
    let count: usize = args.next().map_or(Ok(8), |n| n.parse())?;
    std::fs::create_dir_all(&folder)?;

    let started = Instant::now();
    let book = Book::open(book)?;
    println!("opened in {:?}: {}", started.elapsed(), book.package.metadata.title);
    let screen = Screen {
        width: 1080,
        height: 2160,
        density: 2.75,
    };
    let reader = Reader::new(book, screen, Settings::default());
    let started = Instant::now();
    let mut page = Some(reader.first_page()?);
    println!("first page in {:?}", started.elapsed());
    let mut number = 0;
    while let Some(current) = page
        && number < first + count
    {
        if number >= first {
            let started = Instant::now();
            let pixels = reader.render(current, &[])?;
            println!("{number}: {current:?} {:?}", started.elapsed());
            let file = std::fs::File::create(folder.join(format!("{number:04}.png")))?;
            let mut encoder = png::Encoder::new(file, current.width, current.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&pixels)?;
        }
        number += 1;
        page = reader.next(current)?;
    }
    Ok(())
}
