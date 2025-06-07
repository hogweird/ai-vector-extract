use std::env;
use std::process::exit;

fn main() {
    let path = env::args().nth(1).expect("usage: aivx <file.ai|file.pdf> [out.svg]");
    let out_path = env::args()
        .nth(2)
        .unwrap_or_else(|| std::path::Path::new(&path).with_extension("svg").to_string_lossy().into_owned());
    let data = std::fs::read(&path).expect("read failed");
    let doc = match aivx::Doc::from_bytes(&data) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{}: {}", path, e);
            exit(1);
        }
    };
    match doc.page_svg(0) {
        Ok(svg) => {
            std::fs::write(&out_path, svg).expect("write failed");
            println!("wrote {}", out_path);
        }
        Err(e) => {
            eprintln!("{}: {}", path, e);
            exit(1);
        }
    }
}
