use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;

/// Extract vector artwork from Illustrator (.ai) and PDF files as SVG.
#[derive(Parser)]
#[command(name = "aivx", version)]
struct Args {
    /// input .ai or .pdf
    input: PathBuf,
    /// output directory
    #[arg(short, long, default_value = ".")]
    out: PathBuf,
    /// page to convert (1-based)
    #[arg(short, long, default_value_t = 1)]
    page: usize,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let data = std::fs::read(&args.input).with_context(|| format!("reading {}", args.input.display()))?;
    let doc = aivx::Doc::from_bytes(&data).with_context(|| format!("{}", args.input.display()))?;
    match doc.illustrator() {
        Some(ai) => eprintln!(
            "{}: Illustrator file (v{}), {} page(s)",
            args.input.display(),
            ai.creator_version.map(|v| v.to_string()).unwrap_or("?".into()),
            doc.page_count()
        ),
        None => eprintln!("{}: pdf, {} page(s)", args.input.display(), doc.page_count()),
    }
    let svg = doc.page_svg(args.page.saturating_sub(1))?;

    std::fs::create_dir_all(&args.out)?;
    let stem = args.input.file_stem().map(|s| s.to_string_lossy()).unwrap_or("out".into());
    let out = args.out.join(format!("{}.svg", stem));
    std::fs::write(&out, svg).with_context(|| format!("writing {}", out.display()))?;
    println!("{}", out.display());
    Ok(())
}
