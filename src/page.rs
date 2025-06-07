use lopdf::{Dictionary, Document, Object};

use crate::geom::Rect;
use crate::interp::num;

const US_LETTER: Rect = Rect { x0: 0.0, y0: 0.0, x1: 612.0, y1: 792.0 };

/// Look up an inheritable page attribute (MediaBox, CropBox, Resources, Rotate),
/// walking up the page tree.
pub fn inherited<'a>(doc: &'a Document, page: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    let mut node = page;
    for _ in 0..64 {
        if let Ok(v) = node.get(key) {
            return doc.dereference(v).ok().map(|(_, o)| o);
        }
        node = node.get(b"Parent").and_then(Object::as_reference).and_then(|id| doc.get_dictionary(id)).ok()?;
    }
    None
}

fn rect(o: Option<&Object>) -> Option<Rect> {
    let a = o?.as_array().ok()?;
    if a.len() != 4 {
        return None;
    }
    let v: Vec<f64> = a.iter().map(num).collect();
    Some(Rect::new(v[0], v[1], v[2], v[3]))
}

pub struct PageBoxes {
    pub media: Rect,
    pub crop: Rect,
}

impl PageBoxes {
    pub fn read(doc: &Document, page: &Dictionary) -> PageBoxes {
        let media = rect(inherited(doc, page, b"MediaBox")).unwrap_or(US_LETTER);
        // crop box is clipped to the media box, falls back to it
        let crop = rect(inherited(doc, page, b"CropBox")).and_then(|c| c.intersect(&media)).unwrap_or(media);
        PageBoxes { media, crop }
    }
}
