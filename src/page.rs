use lopdf::{Dictionary, Document, Object};

use crate::geom::{Matrix, Rect};
use crate::obj::num;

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

impl std::str::FromStr for PageBox {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().trim_end_matches("box") {
            "media" => Ok(PageBox::Media),
            "crop" => Ok(PageBox::Crop),
            "bleed" => Ok(PageBox::Bleed),
            "trim" => Ok(PageBox::Trim),
            "art" | "artboard" => Ok(PageBox::Art),
            _ => Err(format!("unknown page box {s:?}")),
        }
    }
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

/// PDF user space -> SVG space for a page: flip y so the box's top left is the origin,
/// then apply /Rotate (clockwise, multiples of 90). Returns the matrix and output size.
pub fn base_matrix(vb: &Rect, rotate: i64) -> (Matrix, f64, f64) {
    let (w, h) = (vb.width(), vb.height());
    let flip = Matrix::new(1.0, 0.0, 0.0, -1.0, -vb.x0, vb.y1);
    match rotate.rem_euclid(360) {
        90 => (flip.then(&Matrix::new(0.0, 1.0, -1.0, 0.0, h, 0.0)), h, w),
        180 => (flip.then(&Matrix::new(-1.0, 0.0, 0.0, -1.0, w, h)), w, h),
        270 => (flip.then(&Matrix::new(0.0, -1.0, 1.0, 0.0, 0.0, w)), h, w),
        // anything that isn't a multiple of 90 is invalid, ignore it
        _ => (flip, w, h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation() {
        let r = Rect::new(0.0, 0.0, 200.0, 100.0);
        // pdf top-left corner is (0, 100)
        let (m, w, h) = base_matrix(&r, 0);
        assert_eq!((m.apply(0.0, 100.0), w, h), ((0.0, 0.0), 200.0, 100.0));
        // rotated 90 clockwise it ends up top right
        let (m, w, h) = base_matrix(&r, 90);
        assert_eq!((m.apply(0.0, 100.0), w, h), ((100.0, 0.0), 100.0, 200.0));
        let (m, _, _) = base_matrix(&r, 180);
        assert_eq!(m.apply(0.0, 100.0), (200.0, 100.0));
        let (m, w, h) = base_matrix(&r, -90);
        assert_eq!((m.apply(0.0, 100.0), w, h), ((0.0, 200.0), 100.0, 200.0));
    }
}
