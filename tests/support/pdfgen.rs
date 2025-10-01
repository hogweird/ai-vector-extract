//! Synthetic PDF builder shared by the tests and `examples/mkfixtures.rs`.
//! Everything is built from scratch, no files from the wild.
#![allow(dead_code)]

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

pub struct PageSpec {
    pub media: [i64; 4],
    pub crop: Option<[i64; 4]>,
    pub content: String,
    pub resources: Dictionary,
    /// anything else for the page dict: ArtBox, TrimBox, Rotate, ...
    pub extra: Dictionary,
}

impl PageSpec {
    pub fn new(media: [i64; 4], content: &str) -> PageSpec {
        PageSpec {
            media,
            crop: None,
            content: content.to_string(),
            resources: Dictionary::new(),
            extra: Dictionary::new(),
        }
    }

    pub fn with(mut self, key: &str, value: impl Into<Object>) -> PageSpec {
        self.extra.set(key, value);
        self
    }
}

pub fn rect(v: [i64; 4]) -> Object {
    arr(&v)
}

fn arr(v: &[i64]) -> Object {
    Object::Array(v.iter().map(|&x| Object::Integer(x)).collect())
}

/// Builds a document page by page. Streams have to be indirect objects,
/// so anything fancy in the resources goes through `add` first.
pub struct Builder {
    pub doc: Document,
    pages_id: ObjectId,
    kids: Vec<Object>,
    ocprops: Option<Dictionary>,
    /// mimic a PDF-compatible .ai: /PieceInfo /Illustrator on every page
    illustrator: Option<i64>,
}

impl Builder {
    pub fn new() -> Builder {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        Builder { doc, pages_id, kids: vec![], ocprops: None, illustrator: None }
    }

    /// Make the file look like Illustrator saved it with "Create PDF Compatible File".
    /// The private data is a few lines of made-up PostScript-ish text, real files carry
    /// the whole native document there (often compressed).
    pub fn illustrator(mut self, version: i64) -> Builder {
        self.illustrator = Some(version);
        self
    }

    fn piece_info(&mut self, version: i64) -> Dictionary {
        let meta = format!(
            "%!PS-Adobe-3.0 \r%%Creator: Adobe Illustrator(R) {version}.0\r%%AI8_CreatorVersion: {version}.0.0\r%%For: (fixture) ()\r%%Title: (synthetic.ai)\r%%EndComments\r"
        );
        let meta = self.doc.add_object(Stream::new(dictionary! {}, meta.into_bytes()));
        let private = format!(
            "%AI12_CompressedDataNone\r%%AI8_CreatorVersion: {version}.0.0\r%AI9_PrivateDataBegin\r(not real native data)\r%AI9_PrivateDataEnd\r"
        );
        let private = self.doc.add_object(Stream::new(dictionary! {}, private.into_bytes()));
        let private_dict = self.doc.add_object(dictionary! {
            "AIMetaData" => meta,
            "AIPrivateData1" => private,
            "ContainerVersion" => 12,
            "CreatorVersion" => version,
            "NumBlock" => 1,
            "RoundtripStreamType" => 1,
            "RoundtripVersion" => version,
        });
        dictionary! {
            "Illustrator" => dictionary! {
                "LastModified" => Object::string_literal("D:20250614103000+02'00'"),
                "Private" => private_dict,
            }
        }
    }

    /// register optional content groups in the catalog, (id, visible)
    pub fn ocgs(&mut self, groups: &[(ObjectId, bool)]) {
        let all: Vec<Object> = groups.iter().map(|g| g.0.into()).collect();
        let off: Vec<Object> = groups.iter().filter(|g| !g.1).map(|g| g.0.into()).collect();
        self.ocprops = Some(dictionary! {
            "OCGs" => all.clone(),
            "D" => dictionary! { "Order" => all, "OFF" => off },
        });
    }

    pub fn add<T: Into<Object>>(&mut self, o: T) -> ObjectId {
        self.doc.add_object(o)
    }

    pub fn page(&mut self, p: PageSpec) -> ObjectId {
        let content_id = self.doc.add_object(Stream::new(dictionary! {}, p.content.into_bytes()));
        let mut page = dictionary! {
            "Type" => "Page",
            "Parent" => self.pages_id,
            "MediaBox" => arr(&p.media),
            "Contents" => content_id,
            "Resources" => p.resources,
        };
        if let Some(c) = p.crop {
            page.set("CropBox", arr(&c));
        }
        page.extend(&p.extra);
        if let Some(v) = self.illustrator {
            let pi = self.piece_info(v);
            page.set("PieceInfo", pi);
        }
        let id = self.doc.add_object(page);
        self.kids.push(Object::Reference(id));
        id
    }

    pub fn finish(mut self) -> Vec<u8> {
        let count = self.kids.len() as i64;
        self.doc.objects.insert(
            self.pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => self.kids, "Count" => count }),
        );
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => self.pages_id };
        if let Some(oc) = self.ocprops.take() {
            catalog.set("OCProperties", oc);
        }
        let catalog = self.doc.add_object(catalog);
        self.doc.trailer.set("Root", catalog);
        let mut buf = vec![];
        self.doc.save_to(&mut buf).unwrap();
        buf
    }
}

pub fn build(pages: Vec<PageSpec>) -> Vec<u8> {
    let mut b = Builder::new();
    for p in pages {
        b.page(p);
    }
    b.finish()
}

pub fn shapes() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 200, 100],
        "
            1 0 0 rg 10 10 m 60 10 l 60 60 l h f
            0 0 1 RG 2 w 70 20 m 80 90 120 90 130 20 c S
            0 g 140 10 m 150 60 190 60 v f
            0.5 g 140 70 m 190 90 190 70 y f
        ",
    )])
}

pub fn transforms() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 300, 300],
        "
            q 1 0 0 1 150 150 cm
              q 0.7071 0.7071 -0.7071 0.7071 0 0 cm 0 0.5 0 rg -50 -50 100 100 re f Q
              q 2 0 0 0.5 0 0 cm 1 0 0 RG 1 w -40 0 m 40 0 l S Q
            Q
        ",
    )])
}

/// media box with a negative origin and a crop box inside it
pub fn cropped() -> Vec<u8> {
    let mut p = PageSpec::new([-50, -50, 250, 250], "0 0 1 rg 0 0 100 100 re f");
    p.crop = Some([0, 0, 200, 150]);
    build(vec![p])
}

pub fn strokes() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 200, 200],
        "
            8 w 1 J 1 j 20 20 m 100 20 l 100 60 l S
            2 J 2 j 20 80 m 100 80 l S
            0 J 0 j 1 w [6 3] 0 d 20 120 m 180 120 l S
            [] 0 d q 2 0 0 2 0 0 cm 0.5 w 10 80 m 90 80 l S Q
            [4 2] 3 d 20 150 m 180 150 l S
            [] 0 d 0 w 20 170 m 180 170 l S
            1 w [0 0] 0 d 20 180 m 180 180 l S [3 -1] 0 d 20 190 m 180 190 l S
        ",
    )])
}

pub fn painting() -> Vec<u8> {
    // two concentric squares per op so the fill rule matters
    let sq = |x: i64| {
        format!(
            "{x} 10 m {} 10 l {} 50 l {x} 50 l h {} 20 m {} 20 l {} 40 l {} 40 l h",
            x + 40,
            x + 40,
            x + 10,
            x + 30,
            x + 30,
            x + 10
        )
    };
    let content = format!(
        "1 0 0 rg 0 0 1 RG 2 w {} f* {} B {} B* {} b {} b* 10 60 m 50 60 l 50 90 l s",
        sq(10),
        sq(60),
        sq(110),
        sq(160),
        sq(210)
    );
    build(vec![PageSpec::new([0, 0, 260, 100], &content)])
}

/// curves that depend on the current point after h / re
pub fn current_point() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 100, 100],
        "10 10 m 50 10 l 50 50 l h 90 90 90 10 v S 20 20 10 10 re 60 60 80 20 v S",
    )])
}

pub fn clipping() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 200, 200],
        "
            q 20 20 100 100 re W n
              1 0 0 rg 0 0 200 200 re f
              q 60 60 100 100 re W* n 0 0 1 rg 0 0 200 200 re f Q
            Q
            0 g 150 150 40 40 re f
        ",
    )])
}

pub fn colours() -> Vec<u8> {
    let mut p = PageSpec::new(
        [0, 0, 300, 50],
        "
            0 0 0 1 k 0 0 50 50 re f
            1 0 0 0 k 50 0 50 50 re f
            /DeviceRGB cs 0 1 0 sc 100 0 50 50 re f
            /CS0 cs 0.25 scn 150 0 50 50 re f
            /CS1 cs 100 0 0 scn 200 0 50 50 re f
            /Nope cs 250 0 50 50 re f
            /CS2 CS 1 SCN 4 w 10 25 m 290 25 l S
        ",
    );
    let mut b = Builder::new();
    let icc = b.add(Stream::new(dictionary! { "N" => 1 }, vec![]));
    let mut cs = Dictionary::new();
    cs.set("CS0", Object::Array(vec!["ICCBased".into(), icc.into()]));
    cs.set(
        "CS1",
        Object::Array(vec![
            "Lab".into(),
            dictionary! { "WhitePoint" => vec![0.9505.into(), 1.into(), 1.089.into()] }.into(),
        ]),
    );
    let palette = Object::String(vec![255, 0, 0, 255, 128, 0], lopdf::StringFormat::Hexadecimal);
    cs.set("CS2", Object::Array(vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), palette]));
    p.resources.set("ColorSpace", cs);
    b.page(p);
    b.finish()
}

/// Illustrator-style layers: one OCG per layer, content wrapped in /OC BDC .. EMC
pub fn layers() -> Vec<u8> {
    layers_in(Builder::new())
}

/// same artwork, saved "by Illustrator"
pub fn layers_ai() -> Vec<u8> {
    layers_in(Builder::new().illustrator(24))
}

fn layers_in(mut b: Builder) -> Vec<u8> {
    let bg = b.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Background") });
    let art = b.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Art & Stuff") });
    let mut p = PageSpec::new(
        [0, 0, 200, 200],
        "
            /OC /MC0 BDC 0.9 g 0 0 200 200 re f EMC
            /OC /MC1 BDC
              /Artifact BMC 1 0 0 rg 50 50 100 100 re f EMC
              /Span << /ActualText (x) >> BDC 0 1 0 rg 60 60 10 10 re f EMC
              0 1 0 rg 70 70 10 10 re f
            EMC
            /OC /MC2 BDC 0 g 0 0 m 200 200 l S EMC
            0 0 1 rg 10 10 20 20 re f
        ",
    );
    let hidden = b.add(dictionary! { "Type" => "OCG", "Name" => Object::String(vec![0xfe, 0xff, 0, b'G', 0, b'u', 0, b'i', 0x04, 0x34], lopdf::StringFormat::Hexadecimal) });
    p.resources.set("Properties", dictionary! { "MC0" => bg, "MC1" => art, "MC2" => hidden });
    b.page(p);
    b.ocgs(&[(bg, true), (art, true), (hidden, false)]);
    b.finish()
}

/// what Illustrator writes when PDF compatibility is off: a wrapper with one text page
pub fn placeholder_ai() -> Vec<u8> {
    let mut b = Builder::new().illustrator(27);
    b.page(PageSpec::new(
        [0, 0, 612, 792],
        "BT /F1 12 Tf 30 750 Td (This is an Illustrator file that was saved without PDF Content.) Tj ET",
    ));
    b.finish()
}

/// pre-PDF .ai files are just PostScript
pub fn postscript_ai() -> Vec<u8> {
    b"%!PS-Adobe-3.0\n%%Creator: Adobe Illustrator(TM) 8.0\n%%BoundingBox: 0 0 100 100\n%%EndComments\n0 0 moveto 100 100 lineto stroke\n%%EOF\n".to_vec()
}

/// three artboards of different sizes, like a multi-artboard .ai
pub fn artboards_ai() -> Vec<u8> {
    let mut b = Builder::new().illustrator(28);
    b.page(PageSpec::new([0, 0, 400, 300], "1 0 0 rg 50 50 300 200 re f"));
    b.page(PageSpec::new([0, 0, 100, 100], "0 1 0 rg 0 0 m 100 0 l 50 100 l h f"));
    b.page(PageSpec::new([0, 0, 1920, 1080], "0 0 1 RG 20 w 100 100 m 1820 980 l S"));
    b.finish()
}

/// artboard smaller than the page, with bleed and trim around it
pub fn boxes_ai() -> Vec<u8> {
    let mut b = Builder::new().illustrator(28);
    b.page(
        PageSpec::new([0, 0, 500, 500], "0 0 1 rg 100 100 300 300 re f")
            .with("BleedBox", rect([40, 40, 460, 460]))
            .with("TrimBox", rect([50, 50, 450, 450]))
            .with("ArtBox", rect([100, 100, 400, 400])),
    );
    b.finish()
}

pub fn rotated() -> Vec<u8> {
    build(vec![PageSpec::new([0, 0, 200, 100], "1 0 0 rg 0 0 50 100 re f").with("Rotate", 90)])
}

/// a form drawn twice with different matrices, plus one that draws itself
pub fn forms() -> Vec<u8> {
    let mut b = Builder::new();
    let star = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => rect([0, 0, 20, 20]),
            "Resources" => dictionary! {},
        },
        b"1 0 0 rg 0 0 m 20 0 l 10 20 l h f".to_vec(),
    ));
    let looped = b.doc.new_object_id();
    b.doc.objects.insert(
        looped,
        Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => rect([0, 0, 10, 10]),
                "Resources" => dictionary! { "XObject" => dictionary! { "Me" => looped } },
            },
            b"0 0 1 rg 0 0 5 5 re f /Me Do".to_vec(),
        )
        .into(),
    );
    let mut p = PageSpec::new([0, 0, 100, 100], "/Fm0 Do q 2 0 0 2 50 50 cm /Fm0 Do Q /Loop Do");
    p.resources.set("XObject", dictionary! { "Fm0" => star, "Loop" => looped });
    b.page(p);
    b.finish()
}

pub fn extgstate() -> Vec<u8> {
    let mut p = PageSpec::new(
        [0, 0, 100, 100],
        "/GS0 gs 1 0 0 rg 0 0 1 RG 10 10 80 80 re B /GS1 gs 10 50 m 90 50 l S
         /GS2 gs 0 0 10 10 re f /GS3 gs 10 0 10 10 re f /GS4 gs 20 0 10 10 re f",
    );
    p.resources.set(
        "ExtGState",
        dictionary! {
            "GS0" => dictionary! { "Type" => "ExtGState", "ca" => 0.5, "CA" => 0.25, "LW" => 4 },
            "GS1" => dictionary! { "LC" => 1, "D" => vec![vec![2.into(), 2.into()].into(), 0.into()] },
            "GS2" => dictionary! { "BM" => "Multiply" },
            "GS3" => dictionary! { "BM" => vec!["Bogus".into(), "Screen".into()] },
            "GS4" => dictionary! { "BM" => "Normal" },
        },
    );
    build(vec![p])
}

pub fn deflate(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
    z.write_all(data).unwrap();
    z.finish().unwrap()
}

/// a 2x2 rgb image and a 3x1 gray one, raw samples
pub fn images() -> Vec<u8> {
    let mut b = Builder::new();
    let rgb = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => 2, "Height" => 2, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB",
        },
        vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255],
    ));
    let gray = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => 3, "Height" => 1, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray",
        },
        vec![0, 128, 255],
    ));
    // same 2x2 picture, deflated with the png "up" predictor on every row
    let rows = [[2u8, 255, 0, 0, 0, 255, 0], [2, 0, 0, 255, 255, 255, 255]];
    let mut up = rows.concat();
    for i in 1..7 {
        up[7 + i] = rows[1][i].wrapping_sub(rows[0][i]);
    }
    let flated = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => 2, "Height" => 2, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB",
            "Filter" => "FlateDecode",
            "DecodeParms" => dictionary! { "Predictor" => 15, "Colors" => 3, "Columns" => 2 },
        },
        deflate(&up),
    ));
    let mut p = PageSpec::new(
        [0, 0, 200, 100],
        "q 80 0 0 80 10 10 cm /Im0 Do Q q 90 0 0 30 100 60 cm /Im1 Do Q q 40 0 0 40 150 10 cm /Im0 Do Q q 10 0 0 10 0 0 cm /Im2 Do Q",
    );
    p.resources.set("XObject", dictionary! { "Im0" => rgb, "Im1" => gray, "Im2" => flated });
    b.page(p);
    b.finish()
}

/// jpeg passthrough (just the header bytes, nobody decodes it here), an image with
/// a soft mask, a 1-bit stencil mask and a 2-bit gray image with /Decode [1 0]
pub fn image_masks() -> Vec<u8> {
    let mut b = Builder::new();
    let jpeg = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "Filter" => "DCTDecode",
        },
        vec![0xff, 0xd8, 0xff, 0xd9],
    ));
    let smask = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray",
        },
        vec![255, 0],
    ));
    let masked = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "SMask" => smask,
        },
        vec![255, 0, 0, 0, 0, 255],
    ));
    let stencil = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 8, "Height" => 2,
            "ImageMask" => true, "BitsPerComponent" => 1,
        },
        vec![0b0101_0101, 0b1010_1010],
    ));
    let twobit = b.add(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 1,
            "BitsPerComponent" => 2, "ColorSpace" => "DeviceGray", "Decode" => vec![1.into(), 0.into()],
        },
        vec![0b0001_1011],
    ));
    let mut p = PageSpec::new(
        [0, 0, 100, 100],
        "q 10 0 0 10 0 0 cm /J Do Q q 10 0 0 10 20 0 cm /M Do Q 1 0 0 rg q 10 0 0 10 40 0 cm /S Do Q q 10 0 0 10 60 0 cm /T Do Q",
    );
    p.resources.set("XObject", dictionary! { "J" => jpeg, "M" => masked, "S" => stencil, "T" => twobit });
    b.page(p);
    b.finish()
}

fn simple_font(base: &str) -> Dictionary {
    dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" }
}

/// every glyph 500 units wide, so advances are easy to check by hand
fn fixed_width_font(base: &str) -> Dictionary {
    let mut f = simple_font(base);
    f.set("FirstChar", 32);
    f.set("Widths", vec![Object::Integer(500); 95]);
    f
}

pub fn text() -> Vec<u8> {
    let mut p = PageSpec::new(
        [0, 0, 300, 200],
        "
            BT /F1 24 Tf 20 150 Td (Hello <world>) Tj 0 -30 Td 0 0 1 rg (second line) Tj ET
            BT /F2 12 Tf 14 TL 1 0 0 1 20 80 Tm (ABCDEF) Tj T* (caf\\351 \\223quoted\\224) Tj ET
            BT /F1 10 Tf 200 150 Td 12 TL [(Wo) 80 (rd) -600 (gap)] TJ (next) ' 1 Tr 50 Tz 3 Ts (outlined) Tj 3 Tr (hidden) Tj ET
            BT 0 Tr 100 Tz 0 Ts /F3 10 Tf 20 20 Td (abcd) Tj (efg) Tj 2 Tc 4 Tw (h i) Tj [(j) -1000 (k)] TJ (end) Tj ET
            BT /F4 10 Tf 20 5 Td (\\001\\002) Tj ET
        ",
    );
    let mut diff = fixed_width_font("Custom");
    diff.set(
        "Encoding",
        dictionary! { "Type" => "Encoding", "Differences" => vec![1.into(), "Euro".into(), "uni2192".into()] },
    );
    diff.set("FirstChar", 0);
    p.resources.set(
        "Font",
        dictionary! {
            "F1" => simple_font("Helvetica-Bold"),
            "F2" => simple_font("ABCDEF+Garamond-Italic"),
            "F3" => fixed_width_font("Mono"),
            "F4" => diff,
        },
    );
    build(vec![p])
}

pub fn shadings() -> Vec<u8> {
    let red_blue = dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into(), 0.into(), 0.into()], "C1" => vec![0.into(), 0.into(), 1.into()], "N" => 1 };
    let axial = dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceRGB",
        "Coords" => vec![0.into(), 0.into(), 100.into(), 0.into()],
        "Function" => red_blue, "Extend" => vec![true.into(), true.into()],
    };
    let radial = dictionary! {
        "ShadingType" => 3, "ColorSpace" => "DeviceGray",
        "Coords" => vec![150.into(), 50.into(), 5.into(), 150.into(), 50.into(), 40.into()],
        "Function" => dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into()], "C1" => vec![0.into()], "N" => 1 },
    };
    let pattern = dictionary! {
        "PatternType" => 2, "Shading" => axial.clone(),
        "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 50.into(), 0.into()],
    };
    let mut p = PageSpec::new(
        [0, 0, 200, 100],
        "q 0 0 100 100 re W n /Sh0 sh Q q 100 0 100 100 re W n /Sh1 sh Q
         /Pattern cs /P0 scn 10 10 30 30 re f 0 g 50 10 30 30 re f
         /Pattern CS /P0 SCN 5 w 0 95 m 200 95 l S",
    );
    p.resources.set("Shading", dictionary! { "Sh0" => axial, "Sh1" => radial });
    p.resources.set("Pattern", dictionary! { "P0" => pattern });
    build(vec![p])
}

/// red -> green -> blue through a stitching function, and a squared gray ramp
pub fn stitched_shading() -> Vec<u8> {
    let f = |c0: [i64; 3], c1: [i64; 3]| {
        let v = |c: [i64; 3]| c.iter().map(|&x| Object::Integer(x)).collect::<Vec<_>>();
        dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => v(c0), "C1" => v(c1), "N" => 1 }
    };
    let stitch = dictionary! {
        "FunctionType" => 3, "Domain" => vec![0.into(), 1.into()],
        "Functions" => vec![f([1, 0, 0], [0, 1, 0]).into(), f([0, 1, 0], [0, 0, 1]).into()],
        "Bounds" => vec![0.25.into()],
        "Encode" => vec![0.into(), 1.into(), 0.into(), 1.into()],
    };
    let rgb = dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Extend" => vec![true.into(), true.into()],
        "Coords" => vec![0.into(), 0.into(), 100.into(), 0.into()], "Function" => stitch,
    };
    let squared = dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceGray", "Extend" => vec![true.into(), true.into()],
        "Coords" => vec![0.into(), 0.into(), 100.into(), 0.into()],
        "Function" => dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![0.into()], "C1" => vec![1.into()], "N" => 2 },
    };
    let mut p = PageSpec::new([0, 0, 100, 100], "/A sh /B sh");
    p.resources.set("Shading", dictionary! { "A" => rgb, "B" => squared });
    build(vec![p])
}

/// Identity-H Type0 font with a ToUnicode cmap and CID widths, the way most
/// tools embed text these days
pub fn cid_text() -> Vec<u8> {
    let mut b = Builder::new();
    let cmap = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap
1 begincodespacerange <0000> <FFFF> endcodespacerange
2 beginbfchar <0001> <0048> <0002> <0069> endbfchar
1 beginbfrange <0003> <0005> <03B1> endbfrange
endcmap end end";
    let to_unicode =
        b.add(Stream::new(dictionary! { "Filter" => "FlateDecode" }, deflate(cmap)).with_compression(false));
    let descendant = b.add(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "ABCDEF+SourceSans-Regular",
        "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
        "DW" => 1000,
        "W" => vec![1.into(), vec![600.into(), 300.into()].into(), 3.into(), 5.into(), 500.into()],
    });
    let font = b.add(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "ABCDEF+SourceSans-Regular",
        "Encoding" => "Identity-H", "DescendantFonts" => vec![descendant.into()], "ToUnicode" => to_unicode,
    });
    let mut p = PageSpec::new([0, 0, 200, 100], "BT /F1 10 Tf 10 50 Td <00010002> Tj <000300040005> Tj <0009> Tj ET");
    p.resources.set("Font", dictionary! { "F1" => font });
    b.page(p);
    b.finish()
}

/// simple font whose ToUnicode disagrees with its encoding (ligatures, mostly)
pub fn to_unicode_simple() -> Vec<u8> {
    let mut b = Builder::new();
    let cmap = b"begincmap 1 beginbfchar <41> <00660066> endbfchar endcmap";
    let tu = b.add(Stream::new(dictionary! {}, cmap.to_vec()));
    let mut f = fixed_width_font("Lig");
    f.set("ToUnicode", tu);
    let mut p = PageSpec::new([0, 0, 100, 50], "BT /F1 10 Tf 5 20 Td (AB) Tj ET");
    p.resources.set("Font", dictionary! { "F1" => f });
    b.page(p);
    b.finish()
}

/// spot colours: a Separation with an exponential tint transform, a DeviceN of two
/// inks, and /All (registration)
pub fn spot_colours() -> Vec<u8> {
    let pantone = Object::Array(vec![
        "Separation".into(),
        "PANTONE_Orange_021_C".into(),
        "DeviceCMYK".into(),
        dictionary! {
            "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![0.into(), 0.into(), 0.into(), 0.into()],
            "C1" => vec![0.into(), 0.5.into(), 1.into(), 0.into()], "N" => 1,
        }
        .into(),
    ]);
    // two inks into rgb: (a, b) -> (a, b, 0) via a pair of 1-in functions isn't allowed for
    // DeviceN (needs n inputs), so use an array of functions that only read the first input
    let duo = Object::Array(vec![
        "DeviceN".into(),
        vec!["Cyan".into(), "Spot".into()].into(),
        "DeviceRGB".into(),
        vec![
            dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into()], "C1" => vec![0.into()], "N" => 1 }.into(),
            dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into()], "C1" => vec![1.into()], "N" => 1 }.into(),
            dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into()], "C1" => vec![1.into()], "N" => 1 }.into(),
        ]
        .into(),
    ]);
    let all = Object::Array(vec!["Separation".into(), "All".into(), "DeviceCMYK".into(), dictionary! {}.into()]);
    let mut b = Builder::new();
    // same orange, as a type 4 function, the way Illustrator writes it
    let ps = b.add(Stream::new(
        dictionary! {
            "FunctionType" => 4, "Domain" => vec![0.into(), 1.into()],
            "Range" => vec![0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()],
        },
        b"{dup 0 mul exch dup 0.5 mul exch dup 1 mul exch 0 mul}".to_vec(),
    ));
    let ps_spot = Object::Array(vec!["Separation".into(), "Orange".into(), "DeviceCMYK".into(), ps.into()]);
    let mut p = PageSpec::new(
        [0, 0, 200, 50],
        "/CS0 cs 1 scn 0 0 50 50 re f /CS1 cs 1 0.5 scn 50 0 50 50 re f /CS2 cs 0.5 scn 100 0 50 50 re f
         /CS3 cs 0.5 scn 150 0 50 50 re f",
    );
    p.resources.set("ColorSpace", dictionary! { "CS0" => pantone, "CS1" => duo, "CS2" => all, "CS3" => ps_spot });
    b.page(p);
    b.finish()
}

/// inline images: raw gray, AHx+Fl filtered rgb (lopdf's parser gives up on that one),
/// and a stencil mask, between normal path operators
pub fn inline_images() -> Vec<u8> {
    let hex: String = deflate(&[255, 0, 0, 0, 0, 255]).iter().map(|b| format!("{b:02x}")).collect();
    let mut content: Vec<u8> = vec![];
    content.extend_from_slice(b"1 0 0 rg 0 0 10 10 re f\n");
    content.extend_from_slice(b"q 20 0 0 20 10 10 cm BI /W 2 /H 2 /BPC 8 /CS /G ID ");
    content.extend_from_slice(&[0x00, 0x40, 0x80, 0xff]);
    content.extend_from_slice(b" EI Q\n");
    content.extend_from_slice(
        format!("q 20 0 0 20 40 10 cm BI /W 2 /H 1 /BPC 8 /CS /RGB /F [/AHx /Fl] ID {hex}> EI Q\n").as_bytes(),
    );
    content.extend_from_slice(b"0 0 1 rg q 20 0 0 20 70 10 cm BI /IM true /W 8 /H 1 /D [1 0] ID ");
    content.push(0xaa);
    content.extend_from_slice(b" EI Q\n0 g 90 0 10 10 re f");

    let mut b = Builder::new();
    let id = b.page(PageSpec::new([0, 0, 100, 50], ""));
    let cid = b.doc.get_dictionary(id).unwrap().get(b"Contents").unwrap().as_reference().unwrap();
    b.doc.objects.insert(cid, Stream::new(dictionary! {}, content).into());
    b.finish()
}

/// circle as four beziers, the usual 0.5523 kappa
fn circle(cx: f64, cy: f64, r: f64) -> String {
    let k = 0.5523 * r;
    format!(
        "{} {} m {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c h",
        cx + r,
        cy,
        cx + r,
        cy + k,
        cx + k,
        cy + r,
        cx,
        cy + r,
        cx - k,
        cy + r,
        cx - r,
        cy + k,
        cx - r,
        cy,
        cx - r,
        cy - k,
        cx - k,
        cy - r,
        cx,
        cy - r,
        cx + k,
        cy - r,
        cx + r,
        cy - k,
        cx + r,
        cy
    )
}

/// The README picture: two artboards, a few layers (one hidden), gradients,
/// transparency, a dashed stroke, clipping and some text.
pub fn demo_ai() -> Vec<u8> {
    let mut b = Builder::new().illustrator(28);
    let names = ["Sky", "Sun", "Mountains", "Trail", "Title", "Guides"];
    let ocgs: Vec<ObjectId> =
        names.iter().map(|n| b.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(*n) })).collect();
    let mut props = Dictionary::new();
    for (i, id) in ocgs.iter().enumerate() {
        props.set(format!("MC{i}"), *id);
    }
    let f = |c0: [f64; 3], c1: [f64; 3]| {
        let v = |c: [f64; 3]| c.iter().map(|&x| Object::Real(x as f32)).collect::<Vec<_>>();
        dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => v(c0), "C1" => v(c1), "N" => 1 }
    };
    let sky = dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Extend" => vec![true.into(), true.into()],
        "Coords" => vec![0.into(), 300.into(), 0.into(), 60.into()],
        "Function" => f([0.16, 0.31, 0.55], [0.98, 0.72, 0.48]),
    };
    let glow = dictionary! {
        "PatternType" => 2,
        "Shading" => dictionary! {
            "ShadingType" => 3, "ColorSpace" => "DeviceRGB", "Extend" => vec![true.into(), false.into()],
            "Coords" => vec![290.into(), 190.into(), 0.into(), 290.into(), 190.into(), 42.into()],
            "Function" => f([1.0, 0.93, 0.62], [1.0, 0.62, 0.25]),
        },
    };
    let sun = circle(290.0, 190.0, 42.0);
    let content = format!(
        "/OC /MC0 BDC q 0 0 400 300 re W n /Sky sh Q EMC
/OC /MC1 BDC /Pattern cs /Glow scn {sun} f EMC
/OC /MC2 BDC
  /Fade gs 0.29 0.33 0.52 rg 0 0 m 0 120 l 70 190 l 120 150 l 190 215 l 270 120 l 330 160 l 400 100 l 400 0 l h f
  /Solid gs 0.13 0.16 0.29 rg 0 0 m 0 80 l 60 110 100 95 140 120 c 180 145 230 90 280 105 c 330 120 360 70 400 85 c 400 0 l h f
EMC
/OC /MC3 BDC 0.98 0.85 0.6 RG 2.5 w 1 J 1 j [0.1 7] 0 d 40 40 m 120 60 160 30 230 70 c 270 92 300 80 330 100 c S EMC
/OC /MC4 BDC BT /F1 30 Tf 1 1 1 rg 24 254 Td (aivx) Tj /F2 11 Tf 0.95 0.95 0.95 rg 2 -16 Td (artboards, layers, paths) Tj ET EMC
/OC /MC5 BDC 1 0 1 RG 0.5 w [] 0 d 133.3 0 m 133.3 300 l S 266.7 0 m 266.7 300 l S 0 100 m 400 100 l S 0 200 m 400 200 l S EMC"
    );
    let mut p1 = PageSpec::new([0, 0, 400, 300], &content).with("ArtBox", rect([0, 0, 400, 300]));
    p1.resources.set("Properties", props.clone());
    p1.resources.set("Shading", dictionary! { "Sky" => sky });
    p1.resources.set("Pattern", dictionary! { "Glow" => glow });
    p1.resources
        .set("ExtGState", dictionary! { "Fade" => dictionary! { "ca" => 0.85 }, "Solid" => dictionary! { "ca" => 1 } });
    p1.resources.set("Font", dictionary! { "F1" => simple_font("Helvetica-Bold"), "F2" => simple_font("Helvetica") });
    b.page(p1);

    // second artboard: a badge, stripes clipped to a hexagon
    let hex = "100 180 m 169.3 140 l 169.3 60 l 100 20 l 30.7 60 l 30.7 140 l h";
    let mut stripes = String::new();
    for i in 0..12 {
        let x = i * 20 - 40;
        stripes.push_str(&format!("{} 0 m {} 0 l {} 200 l {} 200 l h ", x, x + 10, x + 60, x + 50));
    }
    let content2 = format!(
        "/OC /MC2 BDC 0.13 0.16 0.29 rg {hex} f q {hex} W n 0.98 0.72 0.48 rg {stripes} f Q
         0.98 0.85 0.6 RG 6 w 2 j {hex} S EMC"
    );
    let mut p2 = PageSpec::new([0, 0, 200, 200], &content2);
    p2.resources.set("Properties", props);
    b.page(p2);
    let mut vis: Vec<(ObjectId, bool)> = ocgs.iter().map(|&id| (id, true)).collect();
    vis[5].1 = false;
    b.ocgs(&vis);
    b.finish()
}

/// two layers whose names only differ in punctuation
pub fn similar_layer_names() -> Vec<u8> {
    let mut b = Builder::new();
    let a = b.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Art & Stuff") });
    let c = b.add(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Art + Stuff") });
    let mut p = PageSpec::new([0, 0, 50, 50], "/OC /A BDC 0 0 10 10 re f EMC /OC /B BDC 1 0 0 rg 20 20 10 10 re f EMC");
    p.resources.set("Properties", dictionary! { "A" => a, "B" => c });
    b.page(p);
    b.ocgs(&[(a, true), (c, true)]);
    b.finish()
}
