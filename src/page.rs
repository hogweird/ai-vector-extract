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

/// Which page box becomes the SVG viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageBox {
    Media,
    #[default]
    Crop,
    Bleed,
    Trim,
    /// Illustrator puts the artboard bounds here
    Art,
}

pub struct PageBoxes {
    pub media: Rect,
    pub crop: Rect,
    pub bleed: Rect,
    pub trim: Rect,
    pub art: Rect,
}

impl PageBoxes {
    pub fn read(doc: &Document, page: &Dictionary) -> PageBoxes {
        let media = rect(inherited(doc, page, b"MediaBox")).unwrap_or(US_LETTER);
        // crop box is clipped to the media box, falls back to it
        let crop = rect(inherited(doc, page, b"CropBox")).and_then(|c| c.intersect(&media)).unwrap_or(media);
        // the other three are not inheritable and default to the crop box
        let other = |key: &[u8]| {
            rect(page.get(key).ok().and_then(|o| doc.dereference(o).ok()).map(|(_, o)| o))
                .and_then(|r| r.intersect(&crop))
                .unwrap_or(crop)
        };
        PageBoxes { media, crop, bleed: other(b"BleedBox"), trim: other(b"TrimBox"), art: other(b"ArtBox") }
    }

    pub fn get(&self, which: PageBox) -> Rect {
        match which {
            PageBox::Media => self.media,
            PageBox::Crop => self.crop,
            PageBox::Bleed => self.bleed,
            PageBox::Trim => self.trim,
            PageBox::Art => self.art,
        }
    }
}
