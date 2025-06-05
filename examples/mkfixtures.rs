//! Writes the synthetic test PDFs to a directory so they can be opened elsewhere.
//!
//!     cargo run --example mkfixtures [out_dir]

use std::path::PathBuf;

#[path = "../tests/support/pdfgen.rs"]
mod pdfgen;

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/fixtures".into()));
    std::fs::create_dir_all(&out).unwrap();
    for (name, data) in [("shapes.pdf", pdfgen::shapes()), ("transforms.pdf", pdfgen::transforms())] {
        std::fs::write(out.join(name), data).unwrap();
        println!("{}", out.join(name).display());
    }
}
