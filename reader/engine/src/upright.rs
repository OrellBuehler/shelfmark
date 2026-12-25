use std::collections::HashMap;

use anyrender::Glyph;
use blitz_dom::{BaseDocument, Node};
use kurbo::{Affine, Point};
use peniko::{Color, FontData};
use skrifa::raw::TableProvider;
use skrifa::raw::tables::gsub::{SingleSubst, SubstitutionSubtables};
use skrifa::{FontRef, Tag};
use unicode_vo::{Orientation, char_orientation};

use crate::turn::Turn;

pub const CENTER: f64 = 0.38;
pub const SIDEWAYS: f32 = 0.998;

#[derive(Clone, Copy)]
struct Upended {
    glyph: u32,
    advance: f32,
}

#[derive(Default)]
pub struct Upright {
    pub turn: Option<Turn>,
    fonts: HashMap<(u64, u32), HashMap<u32, Upended>>,
}

pub fn counter(turn: Option<Turn>) -> Affine {
    match turn {
        None => Affine::IDENTITY,
        Some(Turn::RightToLeft) => Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, 0.0]),
        Some(Turn::LeftToRight) => Affine::new([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]),
    }
}

pub fn is_sideways(color: Color) -> bool {
    (color.components[3] - SIDEWAYS).abs() < 0.0005
}

fn single(subtable: &SingleSubst, turned: &mut HashMap<u32, u32>) -> Option<()> {
    match subtable {
        SingleSubst::Format1(table) => {
            let delta = table.delta_glyph_id();
            for glyph in table.coverage().ok()?.iter() {
                let glyph = glyph.to_u32();
                turned
                    .entry(glyph)
                    .or_insert((glyph as u16).wrapping_add_signed(delta) as u32);
            }
        }
        SingleSubst::Format2(table) => {
            let glyphs = table.coverage().ok()?;
            for (from, to) in glyphs.iter().zip(table.substitute_glyph_ids()) {
                turned.entry(from.to_u32()).or_insert(to.get().to_u16() as u32);
            }
        }
        _ => {}
    }
    Some(())
}

fn alternates(font: &FontRef) -> Option<HashMap<u32, u32>> {
    let table = font.gsub().ok()?;
    let (features, lookups) = (table.feature_list().ok()?, table.lookup_list().ok()?);
    let mut turned = HashMap::new();
    for record in features.feature_records() {
        if ![Tag::new(b"vert"), Tag::new(b"vrt2")].contains(&record.feature_tag()) {
            continue;
        }
        let feature = record.feature(features.offset_data()).ok()?;
        for index in feature.lookup_list_indices() {
            let Ok(SubstitutionSubtables::Single(subtables)) =
                lookups.lookups().get(index.get() as usize).ok()?.subtables()
            else {
                continue;
            };
            for subtable in subtables.iter().flatten() {
                single(&subtable, &mut turned);
            }
        }
    }
    Some(turned)
}

impl Upright {
    pub fn read(doc: &BaseDocument, turn: Option<Turn>) -> Self {
        let mut found = Self {
            turn,
            fonts: HashMap::new(),
        };
        if turn.is_none() {
            return found;
        }
        let mut alternates_of = HashMap::new();
        let mut nodes = vec![doc.root_element().id];
        while let Some(node) = nodes.pop().and_then(|id| doc.get_node(id)) {
            nodes.extend(node.layout_children.borrow().iter().flatten());
            found.add(node, &mut alternates_of);
            if let Some(text) = node.element_data().and_then(|e| e.inline_layout_data.as_deref()) {
                nodes.extend(text.boxes_in_document_order().map(|(_, child)| child));
            }
        }
        found
    }

    fn add(&mut self, node: &Node, alternates_of: &mut HashMap<(u64, u32), HashMap<u32, u32>>) {
        let Some(text) = node.element_data().and_then(|e| e.inline_layout_data.as_deref()) else {
            return;
        };
        for run in text.layout.lines().flat_map(|line| line.runs()) {
            let font = run.font();
            let key = (font.data.id(), font.index);
            let turned = alternates_of.entry(key).or_insert_with(|| {
                let font = FontRef::from_index(font.data.as_ref(), font.index).ok();
                font.and_then(|font| alternates(&font)).unwrap_or_default()
            });
            let known = self.fonts.entry(key).or_default();
            for cluster in run.clusters() {
                let Some(c) = text.text[cluster.text_range()].chars().next() else {
                    continue;
                };
                let orientation = char_orientation(c);
                if orientation == Orientation::Rotated && !cluster.is_emoji() {
                    continue;
                }
                for glyph in cluster.glyphs() {
                    let alternate = turned.get(&glyph.id).copied();
                    if alternate.is_none() && orientation == Orientation::TransformedOrRotated {
                        continue;
                    }
                    known.entry(glyph.id).or_insert(Upended {
                        glyph: alternate.unwrap_or(glyph.id),
                        advance: glyph.advance / run.font_size(),
                    });
                }
            }
        }
    }

    pub fn sort(
        &self,
        font: &FontData,
        size: f32,
        sideways: bool,
        glyphs: impl Iterator<Item = Glyph>,
    ) -> Vec<(Affine, Vec<Glyph>)> {
        let known = self.fonts.get(&(font.data.id(), font.index)).filter(|_| !sideways);
        let size = size as f64;
        let upright = counter(self.turn);
        let tilted = match self.turn {
            Some(Turn::LeftToRight) => Affine::FLIP_Y,
            _ => Affine::IDENTITY,
        };
        let mut sorted = [(upright, Vec::new()), (tilted, Vec::new())];
        for glyph in glyphs {
            let upended = known.and_then(|known| known.get(&glyph.id));
            let (turned, line) = &mut sorted[upended.is_none() as usize];
            let advance = upended.map_or(0.0, |upended| upended.advance as f64);
            let center = Point::new(advance * size / 2.0, -CENTER * size).to_vec2();
            let place = Point::new(glyph.x as f64, glyph.y as f64) + center;
            let place = turned.inverse() * place - center;
            line.push(Glyph {
                id: upended.map_or(glyph.id, |upended| upended.glyph),
                x: place.x as f32,
                y: place.y as f32,
            });
        }
        sorted.into_iter().filter(|(_, glyphs)| !glyphs.is_empty()).collect()
    }
}
