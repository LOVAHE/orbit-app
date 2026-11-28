use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if !matches!(path.extension().and_then(|e| e.to_str()), Some("br" | "gz")) {
            out.push(path);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=ORBIT_UI_DIST");
    println!("cargo:rerun-if-changed=build.rs");
    let mut code = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    if std::env::var_os("CARGO_FEATURE_EMBED_UI").is_some() {
        let dist = PathBuf::from(std::env::var("ORBIT_UI_DIST").expect("embed-ui needs ORBIT_UI_DIST, the directory of the built page"));
        let dist = dist.canonicalize().expect("ORBIT_UI_DIST does not exist");
        println!("cargo:rerun-if-changed={}", dist.display());
        let mut files = Vec::new();
        walk(&dist, &mut files);
        files.sort();
        assert!(files.iter().any(|f| f.ends_with("app/index.html")), "ORBIT_UI_DIST has no app/index.html");
        for f in files {
            let rel = f.strip_prefix(&dist).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            println!("cargo:rerun-if-changed={}", f.display());
            writeln!(code, "    ({:?}, include_bytes!({:?})),", format!("/{rel}"), f.display().to_string()).unwrap();
        }
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ui.rs");
    std::fs::write(out, code).unwrap();
}
