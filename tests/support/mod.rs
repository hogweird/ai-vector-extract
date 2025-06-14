#![allow(dead_code)]

pub mod pdfgen;

use std::path::PathBuf;
use std::process::Command;

pub fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("aivx-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// write the pdf, run the binary on it, return the svg text
pub fn convert(name: &str, pdf: Vec<u8>) -> String {
    let input = tmp(&format!("{}.pdf", name));
    let output = tmp(&format!("{}.svg", name));
    std::fs::write(&input, pdf).unwrap();
    let st = Command::new(env!("CARGO_BIN_EXE_aivx")).arg(&input).arg("-o").arg(tmp("")).status().unwrap();
    assert!(st.success());
    std::fs::read_to_string(output).unwrap()
}

/// run the binary with extra args, return stdout lines (the written files)
pub fn run(name: &str, data: Vec<u8>, args: &[&str]) -> Vec<String> {
    let input = tmp(name);
    std::fs::write(&input, data).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aivx")).arg(&input).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().lines().map(String::from).collect()
}
