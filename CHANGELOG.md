# Changelog

## 0.2.1 - 2025-10-03

- lopdf 0.38; the wasm build uses lopdf's `wasm_js` feature instead of a hand-written getrandom backend
- line width 0 is a hairline instead of invisible
- broken dash arrays (all zeros, negative entries) draw solid
- `--split-layers` no longer overwrites files when two layer names map to the same file name
- operator limit was off by one; page numbers in errors start at 1
- CI: fmt, clippy, tests, wasm build

## 0.2.0 - 2025-07-26

- wasm build (`wasm/`) and a small drag-and-drop page (`web/`)
- Type0 fonts: ToUnicode cmaps, CID widths
- spot colours: Separation / DeviceN via their tint transforms
- PDF functions: sampled (type 0) and PostScript calculator (type 4)
- own content stream lexer; inline images (BI/ID/EI), including filtered ones
- `--layer`, `--split-layers`, `--no-text`, `--no-images`, `--precision`, `--info`
- blend modes, dash phase, correct strokes under skewed transforms
- limits on decoded stream size, operator count, image size and form nesting

## 0.1.0 - 2025-07-02

First version that does something useful: paths, fills, strokes and clipping,
Device/ICC/Lab/Indexed colours, optional content groups as layers, one SVG per
artboard, form XObjects, images, axial/radial gradients, approximate text.
