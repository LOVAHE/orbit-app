use std::path::Path;

fn check(dir: &Path) {
    for entry in std::fs::read_dir(dir).expect("scripts directory") {
        let path = entry.expect("scripts entry").path();
        if path.is_dir() {
            check(&path);
        } else if path.extension().is_some_and(|e| e == "sh") {
            println!("cargo:rerun-if-changed={}", path.display());
            let body = std::fs::read(&path).expect("script");
            assert!(
                !body.contains(&b'\r'),
                "{} has carriage returns; the scripts run on the server as they are and must keep LF line endings (check out with eol=lf)",
                path.display()
            );
        }
    }
}

fn main() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts");
    println!("cargo:rerun-if-changed={}", scripts.display());
    check(&scripts);
}
