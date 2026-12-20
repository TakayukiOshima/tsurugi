// 標準ライブラリとランタイムをバイナリに埋め込む（単一バイナリ配布のため）
use std::fs;
use std::path::Path;

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, base, out);
        } else if p.extension().map(|e| e == "tsr").unwrap_or(false) {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, p.canonicalize().unwrap().to_string_lossy().into_owned()));
        }
        println!("cargo:rerun-if-changed={}", p.display());
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/std");
    let mut files = vec![];
    println!("cargo:rerun-if-changed={}", root.display());
    walk(&root, &root, &mut files);
    let mut code = String::from("pub static STD_FILES: &[(&str, &str)] = &[\n");
    for (rel, abs) in files {
        code.push_str(&format!("    ({:?}, include_str!({:?})),\n", rel, abs));
    }
    code.push_str("];\n");
    let rt = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/tsr_rt.c").canonicalize().unwrap();
    println!("cargo:rerun-if-changed={}", rt.display());
    code.push_str(&format!("pub static RUNTIME_C: &str = include_str!({:?});\n", rt.to_string_lossy()));
    let rtw = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/tsr_rt_win.c").canonicalize().unwrap();
    println!("cargo:rerun-if-changed={}", rtw.display());
    code.push_str(&format!("pub static RUNTIME_WIN_C: &str = include_str!({:?});\n", rtw.to_string_lossy()));
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("embedded.rs");
    fs::write(out, code).unwrap();
}
