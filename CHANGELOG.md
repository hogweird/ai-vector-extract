# Changelog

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
