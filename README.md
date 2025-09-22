# ai-vector-extract

`aivx` pulls the vector artwork out of Adobe Illustrator files and PDFs and writes it
as SVG: one file per artboard, Illustrator layers as `<g>` groups (Inkscape sees them
as layers).

![example output](docs/example.svg)

That picture is `aivx` output: `docs/example.svg` is artboard 1 of a synthetic
Illustrator file made by the test fixture generator (`cargo run --example mkfixtures`,
then `aivx target/fixtures/demo.ai -o out/`). It has six layers, one of them hidden
(the guides), a linear and a radial gradient, transparency, a dashed stroke and text.
Artboard 2 is [docs/example-2.svg](docs/example-2.svg), stripes clipped to a hexagon.

It only reads `.ai` files saved with **"Create PDF Compatible File"** (the default).
Those are PDFs with Illustrator's native data hanging off each page; `aivx` ignores the
native part and interprets the PDF content streams, which is what every other viewer
does. Files saved without PDF compatibility, and the PostScript-based `.ai` files from
Illustrator 8 and older, are refused with an error that says so.

## Build

Rust 1.88 or newer.

    cargo build --release
    ./target/release/aivx --help

## Usage

    aivx drawing.ai -o out/                 # every artboard -> out/drawing-1.svg, drawing-2.svg, ...
    aivx drawing.ai -o out/ -p 2-3          # only some artboards
    aivx drawing.ai -o out/ --split-layers  # out/drawing-1-Background.svg, ...
    aivx drawing.ai --info                  # artboards, page boxes, layers (--json for JSON)
    aivx poster.pdf --box trim              # crop to the trim box instead of the crop box

Options:

    -o, --out <OUT>              output directory [default: .]
    -p, --pages <PAGES>          pages/artboards to convert, 1-based: "1", "2-4", "1,3,5-"
        --box <PAGE_BOX>         page box used as the svg viewport [default: crop]
                                 [possible values: media, crop, bleed, trim, art]
        --layer <LAYER>          only this layer
        --split-layers           one svg per artboard and layer
        --no-text                leave text out
        --no-images              leave images out
        --precision <PRECISION>  decimals in coordinates [default: 3]
        --info                   print what's in the file and exit
        --json                   with --info: print JSON

As a library:

```rust
let doc = aivx::Doc::from_bytes(&std::fs::read("drawing.ai")?)?;
let svg = doc.render(0, &aivx::Options { page_box: aivx::PageBox::Art, ..Default::default() })?;
```

## In the browser

There is a wasm build with a bare-bones page in `web/`. It needs the
`wasm32-unknown-unknown` target and `wasm-bindgen-cli` **0.2.100** (it has to match the
`wasm-bindgen` crate version exactly):

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.100
    ./web/build.sh
    python3 -m http.server -d web 8000     # any static server works

Then open http://localhost:8000 and drop a file on it. Nothing is uploaded anywhere.

From JS:

```js
import init, { Document } from "./pkg/aivx_wasm.js";
await init();
const doc = new Document(bytes);              // Uint8Array
const info = JSON.parse(doc.info());          // artboards, layers
const svg = doc.convert(0, '{"box": "art"}'); // artboard 0
doc.free();
```

The wasm file is ~950 KB, most of it lopdf. The page is minimal on purpose.

## What works

- paths (`m l c v y h re`), fill/stroke/clip with both fill rules, nested clips
- line width (0 = hairline), caps, joins, miter limit, dashes, ExtGState opacity and blend modes
- strokes under skewed or non-uniform transforms keep their shape
- DeviceGray/RGB/CMYK, ICCBased (by component count), Lab, Indexed,
  Separation/DeviceN spot colours through their tint transforms
- PDF functions: sampled, exponential, stitching, PostScript calculator
- optional content groups -> layers, hidden layers get `display:none`
- artboards from page boxes (media/crop/bleed/trim/art), `/Rotate`
- form XObjects, images (raw, Flate/LZW/ASCII/RunLength with predictors, JPEG passthrough,
  soft masks, colour key masks, stencil masks) and inline images
- axial/radial shadings and shading patterns -> SVG gradients
- text as `<text>` in a similar system font, positioned with the font's widths;
  simple fonts and Type0 with ToUnicode

## What doesn't

- glyph outlines: text is approximate, and Type0 fonts without ToUnicode come out as `�`
- tiling patterns (drawn flat gray), mesh shadings, soft masks on groups, knockout groups
- CMYK is converted naively, no ICC profiles
- encrypted files

## Untrusted input

PDFs are a classic malware carrier. `aivx` is plain safe Rust on top of lopdf, never
executes anything from the file, and has limits (`aivx::Limits`) on decoded stream size
(256 MB, so deflate bombs stop early), operators per page, image size and form XObject
nesting. Reference loops between forms are cut.

## Layout

    src/            library + the aivx binary (src/main.rs)
    wasm/           wasm-bindgen wrapper
    web/            the browser page and its build script
    tests/support/  pdfgen.rs: the synthetic fixture generator
    examples/       mkfixtures: writes the fixtures to disk

## Tests

Every test document is generated by `tests/support/pdfgen.rs` (lopdf's object model plus
a bit of raw content stream text), including the fake `.ai` files with an Illustrator
`/PieceInfo` dictionary. There are no third-party PDFs or `.ai` files in this repo.

    cargo test --workspace
    cargo run --example mkfixtures target/fixtures   # to look at them

## License

MIT
