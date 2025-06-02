use std::env;
use std::fs;

fn main() {
    let path = env::args().nth(1).expect("usage: aivx <file.ai|file.pdf>");
    let data = fs::read(&path).expect("read failed");
    if data.starts_with(b"%PDF-") {
        println!("{}: pdf, {} bytes", path, data.len());
    } else if data.starts_with(b"%!PS-Adobe") {
        println!("{}: postscript (old .ai?), not supported", path);
    } else {
        println!("{}: no idea what this is", path);
    }
}
