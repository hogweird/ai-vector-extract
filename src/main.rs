use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
enum BoxArg {
    Media,
    Crop,
    Bleed,
    Trim,
    Art,
}

/// Extract vector artwork from Illustrator (.ai) and PDF files as SVG.
/// Every page (Illustrator artboard) becomes its own SVG.
#[derive(Parser)]
#[command(name = "aivx", version)]
struct Args {
    /// input .ai or .pdf
    input: PathBuf,
    /// output directory
    #[arg(short, long, default_value = ".")]
    out: PathBuf,
    /// pages/artboards to convert, 1-based: "1", "2-4", "1,3,5-"
    #[arg(short, long)]
    pages: Option<String>,
    /// page box used as the svg viewport
    #[arg(long = "box", value_enum, default_value = "crop")]
    page_box: BoxArg,
    /// only this layer
    #[arg(long, conflicts_with = "split_layers")]
    layer: Option<String>,
    /// one svg per artboard and layer
    #[arg(long)]
    split_layers: bool,
    /// leave text out
    #[arg(long)]
    no_text: bool,
    /// leave images out
    #[arg(long)]
    no_images: bool,
    /// decimals in coordinates
    #[arg(long, default_value_t = 3)]
    precision: usize,
    /// print what's in the file (artboards, boxes, layers) and exit
    #[arg(long)]
    info: bool,
    /// with --info: print JSON
    #[arg(long, requires = "info")]
    json: bool,
}

fn info_json(doc: &aivx::Doc) -> serde_json::Value {
    use serde_json::json;
    let r = |r: &aivx::Rect| json!([r.x0, r.y0, r.x1, r.y1]);
    let pages: Vec<_> = doc
        .pages()
        .iter()
        .map(|p| {
            json!({
                "media": r(&p.media), "crop": r(&p.crop), "bleed": r(&p.bleed),
                "trim": r(&p.trim), "art": r(&p.art), "rotate": p.rotate,
            })
        })
        .collect();
    let layers: Vec<_> = doc.layers().iter().map(|l| json!({ "name": l.name, "visible": l.visible })).collect();
    json!({
        "illustrator": doc.illustrator().map(|ai| json!({ "creatorVersion": ai.creator_version })),
        "pages": pages,
        "layers": layers,
    })
}

fn fmt_rect(r: &aivx::Rect) -> String {
    format!("{} x {} @ {},{}", r.width(), r.height(), r.x0, r.y0)
}

fn print_info(doc: &aivx::Doc) {
    match doc.illustrator() {
        Some(ai) => println!(
            "kind:      Illustrator (creator version {})",
            ai.creator_version.map(|v| v.to_string()).unwrap_or("?".into())
        ),
        None => println!("kind:      PDF"),
    }
    let pages = doc.pages();
    println!("artboards: {}", pages.len());
    for (i, p) in pages.iter().enumerate() {
        println!("  {:>3}  crop {}", i + 1, fmt_rect(&p.crop));
        if p.media != p.crop {
            println!("       media {}", fmt_rect(&p.media));
        }
        if p.art != p.crop {
            println!("       art {}", fmt_rect(&p.art));
        }
        if p.trim != p.crop {
            println!("       trim {}", fmt_rect(&p.trim));
        }
        if p.rotate != 0 {
            println!("       rotated {}", p.rotate);
        }
    }
    let layers = doc.layers();
    println!("layers:    {}", layers.len());
    for l in layers {
        println!("       {}{}", l.name, if l.visible { "" } else { "  (hidden)" });
    }
}

/// layer name -> something that's safe in a file name
fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if n.is_empty() { "layer".into() } else { n }
}

/// "1,3-4,6-" -> 0-based indices
fn parse_pages(spec: &str, count: usize) -> Result<Vec<usize>> {
    let mut out = vec![];
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim(), b.trim()),
            None => (part, part),
        };
        let a: usize = if a.is_empty() { 1 } else { a.parse().with_context(|| format!("bad page range {part:?}"))? };
        let b: usize =
            if b.is_empty() { count } else { b.parse().with_context(|| format!("bad page range {part:?}"))? };
        if a == 0 || a > b {
            bail!("bad page range {part:?}");
        }
        out.extend((a..=b.min(count)).map(|p| p - 1));
    }
    out.dedup();
    Ok(out)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let data = std::fs::read(&args.input).with_context(|| format!("reading {}", args.input.display()))?;
    let doc = aivx::Doc::from_bytes(&data).with_context(|| format!("{}", args.input.display()))?;
    if args.info {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&info_json(&doc))?);
        } else {
            print_info(&doc);
        }
        return Ok(());
    }
    let n = doc.page_count();
    match doc.illustrator() {
        Some(ai) => eprintln!(
            "{}: Illustrator file (v{}), {} artboard(s)",
            args.input.display(),
            ai.creator_version.map(|v| v.to_string()).unwrap_or("?".into()),
            n
        ),
        None => eprintln!("{}: pdf, {} page(s)", args.input.display(), n),
    }
    let pages = match &args.pages {
        Some(spec) => parse_pages(spec, n)?,
        None => (0..n).collect(),
    };
    if pages.is_empty() {
        bail!("nothing to convert");
    }

    let opts = aivx::Options {
        page_box: match args.page_box {
            BoxArg::Media => aivx::PageBox::Media,
            BoxArg::Crop => aivx::PageBox::Crop,
            BoxArg::Bleed => aivx::PageBox::Bleed,
            BoxArg::Trim => aivx::PageBox::Trim,
            BoxArg::Art => aivx::PageBox::Art,
        },
        precision: args.precision,
        text: !args.no_text,
        images: !args.no_images,
        layer: args.layer.clone(),
        ..Default::default()
    };

    std::fs::create_dir_all(&args.out)?;
    let stem = args.input.file_stem().map(|s| s.to_string_lossy()).unwrap_or("out".into());
    let width = n.to_string().len();
    let layers: Vec<Option<String>> = if args.split_layers {
        let mut names: Vec<String> = doc.layers().into_iter().map(|l| l.name).collect();
        names.dedup();
        names.into_iter().map(Some).collect()
    } else {
        vec![args.layer.clone()]
    };
    for p in pages {
        let base = if n == 1 { stem.to_string() } else { format!("{stem}-{:0width$}", p + 1) };
        for layer in &layers {
            let opts = aivx::Options { layer: layer.clone(), ..opts.clone() };
            let svg = doc.render(p, &opts).with_context(|| format!("page {}", p + 1))?;
            let name = match layer {
                Some(l) if args.split_layers => format!("{base}-{}.svg", safe_name(l)),
                _ => format!("{base}.svg"),
            };
            let out = args.out.join(name);
            std::fs::write(&out, svg).with_context(|| format!("writing {}", out.display()))?;
            println!("{}", out.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_pages;

    #[test]
    fn page_ranges() {
        assert_eq!(parse_pages("1", 5).unwrap(), [0]);
        assert_eq!(parse_pages("2-3,5", 5).unwrap(), [1, 2, 4]);
        assert_eq!(parse_pages("4-", 5).unwrap(), [3, 4]);
        assert_eq!(parse_pages("-2", 5).unwrap(), [0, 1]);
        assert_eq!(parse_pages("3-9", 4).unwrap(), [2, 3]);
        assert!(parse_pages("0", 5).is_err());
        assert!(parse_pages("3-1", 5).is_err());
        assert!(parse_pages("x", 5).is_err());
    }
}
