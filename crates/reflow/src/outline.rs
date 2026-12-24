use std::collections::{HashMap, HashSet};

use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::{
    Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, String as Bytes,
};

const DEEPEST: u8 = 6;
const SIGNS: &str = "•†‡…—–ƒ⁄‹›−‰„“”‘’‚™ﬁﬂŁŒŠŸŽıłœšž";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub(crate) title: String,
    pub(crate) level: u8,
    pub(crate) sheet: usize,
    pub(crate) height: Option<f32>,
}

struct Reader<'a> {
    pdf: &'a Pdf,
    pages: HashMap<ObjectIdentifier, usize>,
    names: HashMap<Vec<u8>, Object<'a>>,
    marks: Vec<Mark>,
    seen: HashSet<ObjectIdentifier>,
}

fn decoded(bytes: &[u8]) -> String {
    let wide = |from: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| from([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match bytes {
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes
            .iter()
            .map(|&byte| match byte {
                0x80..=0x9f => SIGNS.chars().nth(usize::from(byte - 0x80)).unwrap_or(' '),
                0xa0 => '€',
                _ => char::from(byte),
            })
            .collect(),
    };
    let text: String = text
        .chars()
        .filter(|c| *c != '\u{ad}')
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl<'a> Reader<'a> {
    fn named(&mut self, tree: &Dict<'a>, depth: u8) {
        if let Some(names) = tree.get::<Array>("Names") {
            let mut names = names.iter::<Object>();
            while let (Some(name), Some(place)) = (names.next(), names.next()) {
                if let Some(name) = name.into_string() {
                    self.names.insert(name.as_bytes().to_vec(), place);
                }
            }
        }
        let kids = tree.get::<Array>("Kids").filter(|_| depth < DEEPEST);
        for kid in kids.iter().flat_map(|kids| kids.iter::<Dict>()) {
            self.named(&kid, depth + 1);
        }
    }

    fn height(&self, sheet: usize, place: &Array<'a>) -> Option<f32> {
        let mut parts = place.iter::<Object>().skip(1);
        let skipped = match parts.next()?.into_name()?.as_str() {
            "FitH" | "FitBH" => 0,
            "XYZ" => 1,
            "FitR" => 3,
            _ => return None,
        };
        let top = parts.nth(skipped)?.into_f32()?;
        let page = self.pdf.pages().get(sheet)?;
        let [_, b, _, d, _, f] = page.initial_transform(true).as_coeffs();
        let height = f64::from(page.render_dimensions().1);
        (b == 0.0).then(|| ((d * f64::from(top) + f) / height) as f32)
    }

    fn place(&self, place: Object<'a>, depth: u8) -> Option<(usize, Option<f32>)> {
        let named = |name: &[u8]| {
            let place = self.names.get(name).filter(|_| depth == 0)?;
            self.place(place.clone(), 1)
        };
        match place {
            Object::Array(place) => {
                let sheet = match place.raw_iter().next()? {
                    MaybeRef::Ref(page) => *self.pages.get(&page.into())?,
                    MaybeRef::NotRef(page) => usize::try_from(page.into_i32()?).ok()?,
                };
                Some((sheet, self.height(sheet, &place)))
            }
            Object::Dict(place) => self.place(place.get::<Object>("D")?, depth),
            Object::String(name) => named(name.as_bytes()),
            Object::Name(name) => named(name.as_str().as_bytes()),
            _ => None,
        }
    }

    fn walk(&mut self, parent: &Dict<'a>, level: u8) {
        let mut next = parent.get::<Dict>("First");
        while let Some(item) = next {
            if !item.obj_id().is_some_and(|id| self.seen.insert(id)) {
                return;
            }
            let action = item.get::<Dict>("A");
            let action = action.filter(|action| {
                action
                    .get::<Name>("S")
                    .is_some_and(|kind| kind.as_str() == "GoTo")
            });
            let place = item.get::<Object>("Dest");
            let place = place.or_else(|| action?.get::<Object>("D"));
            let title = item.get::<Bytes>("Title");
            let title = title.map_or(String::new(), |bytes| decoded(bytes.as_bytes()));
            if let Some((sheet, height)) = place.and_then(|place| self.place(place, 0))
                && !title.is_empty()
            {
                self.marks.push(Mark {
                    title,
                    level,
                    sheet,
                    height,
                });
            }
            if level < DEEPEST {
                self.walk(&item, level + 1);
            }
            next = item.get::<Dict>("Next");
        }
    }
}

pub(crate) fn outline(pdf: &Pdf) -> Vec<Mark> {
    let xref = pdf.xref();
    let Some(root) = xref.get::<Dict>(xref.root_id()) else {
        return Vec::new();
    };
    let Some(outlines) = root.get::<Dict>("Outlines") else {
        return Vec::new();
    };
    let pages = pdf.pages().iter().enumerate();
    let mut reader = Reader {
        pdf,
        pages: pages
            .filter_map(|(index, page)| Some((page.raw().obj_id()?, index)))
            .collect(),
        names: HashMap::new(),
        marks: Vec::new(),
        seen: HashSet::new(),
    };
    if let Some(places) = root.get::<Dict>("Dests") {
        for name in places.keys() {
            if let Some(place) = places.get::<Object>(&*name) {
                reader
                    .names
                    .insert(name.as_str().as_bytes().to_vec(), place);
            }
        }
    }
    let names = root.get::<Dict>("Names");
    if let Some(tree) = names.and_then(|names| names.get::<Dict>("Dests")) {
        reader.named(&tree, 0);
    }
    reader.walk(&outlines, 1);
    let mut marks = reader.marks;
    let top = marks.iter().filter(|mark| mark.level == 1).count();
    if top == 1 && marks.len() > 2 {
        marks.retain(|mark| mark.level > 1);
        marks.iter_mut().for_each(|mark| mark.level -= 1);
    }
    marks.sort_by_key(|mark| mark.sheet);
    marks
}
