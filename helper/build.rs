// Embeds web/overlay, web/monitor and all of skins/ (WP12: default + characters)
// into the exe so a single bongodj.exe can serve the overlay without --root.
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

const DIRS: &[&str] = &["web/overlay", "web/monitor", "skins"];
const EXTS: &[&str] = &["html", "css", "js", "json", "png", "svg"];

fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with('_') || name.starts_with('.') { continue; } // _test, _check
        if p.is_dir() { println!("cargo:rerun-if-changed={}", p.display()); walk(base, &p, out); continue; }
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        if EXTS.contains(&ext.as_str()) && !name.eq_ignore_ascii_case("README.md") { out.push(p); }
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().to_path_buf();

    // Windows exe icon (embedded from helper/assets/icon.ico).
    let icon = manifest.join("assets").join("icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon_png = manifest.join("assets").join("icon.png");
    println!("cargo:rerun-if-changed={}", icon_png.display());
    if icon.exists() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(&icon.to_string_lossy());
        if let Err(error) = res.compile() {
            panic!("failed to embed icon: {error}");
        }
    }
    let mut files = Vec::new();
    for d in DIRS {
        let dir = root.join(d);
        println!("cargo:rerun-if-changed={}", dir.display());
        walk(&root, &dir, &mut files);
    }
    let mut code = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        println!("cargo:rerun-if-changed={}", f.display());
        writeln!(code, "    ({:?}, include_bytes!({:?})),", rel, f.to_string_lossy()).unwrap();
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("embedded.rs");
    fs::write(out, code).unwrap();
}
