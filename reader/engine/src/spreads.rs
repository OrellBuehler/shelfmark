use crate::package::{Package, PageSpread, SectionKind, Spreads};
use crate::settings::{Screen, Settings};

const SMALLEST: f32 = 0.75;
const LINE: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seat {
    Whole,
    Middle,
    Half { right: bool, partner: Option<usize> },
    Columns { right: bool },
}

pub fn plan(package: &Package) -> Vec<Seat> {
    let rtl = package.right_to_left();
    let mut seats = vec![Seat::Whole; package.sections.len()];
    let mut waiting: Option<usize> = None;
    let mut cover = true;
    for (index, section) in package.sections.iter().enumerate() {
        let side = match section.spread {
            PageSpread::Left => Some(false),
            PageSpread::Right => Some(true),
            _ => None,
        };
        let is_text = !section.fixed && section.kind != SectionKind::Image;
        if is_text {
            seats[index] = Seat::Columns {
                right: side.unwrap_or(rtl),
            };
        }
        if !section.linear {
            continue;
        }
        let is_cover = std::mem::replace(&mut cover, false);
        if !section.fixed || section.spread == PageSpread::Center {
            waiting = None;
            continue;
        }
        if let Some(right) = side {
            seats[index] = Seat::Half { right, partner: None };
        }
        if side.map_or(waiting.is_none() && !is_cover, |right| right == rtl) {
            waiting = Some(index);
        } else if let Some(first) = waiting.take() {
            seats[first] = Seat::Half {
                right: rtl,
                partner: Some(index),
            };
            seats[index] = Seat::Half {
                right: !rtl,
                partner: Some(first),
            };
        }
    }
    seats
}

pub fn half(screen: Screen) -> Screen {
    Screen {
        width: (screen.width / 2).max(1),
        ..screen
    }
}

pub fn fits(spreads: Spreads, screen: Screen, size: impl FnOnce() -> Option<(f32, f32)>) -> bool {
    let landscape = screen.width > screen.height;
    match spreads {
        Spreads::Never => false,
        Spreads::Always => true,
        Spreads::Landscape => landscape,
        Spreads::Auto => {
            landscape
                && size().is_some_and(|(width, height)| {
                    let scale = |screen: Screen| (screen.width as f32 / width).min(screen.height as f32 / height);
                    scale(half(screen)) >= SMALLEST * scale(screen)
                })
        }
    }
}

pub fn fits_text(spreads: Spreads, screen: Screen, settings: &Settings) -> bool {
    let margins = settings.margins.left + settings.margins.right;
    let column = half(screen).width as f32 / screen.density.max(0.1) - margins;
    spreads != Spreads::Never && screen.width > screen.height && column >= LINE * settings.font_size
}
