//! Embeds `catalog/*.yaml` and `catalog/features/*.yaml` at build time (no runtime config fetch).
use std::{env, fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../catalog");
    println!("cargo:rerun-if-changed={}", root.display());
    let lit = |p: PathBuf| {
        format!(
            "include_str!({:?})",
            p.canonicalize().expect("catalog file").to_string_lossy()
        )
    };
    let mut out = String::new();
    for name in ["browsers", "presets", "extensions", "safety"] {
        out += &format!(
            "pub const {}: &str = {};\n",
            name.to_uppercase(),
            lit(root.join(format!("{name}.yaml")))
        );
    }
    let mut feats: Vec<_> = fs::read_dir(root.join("features"))
        .expect("catalog/features")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "yaml"))
        .collect();
    feats.sort();
    out += "pub const FEATURES: &[(&str, &str)] = &[\n";
    for p in feats {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        out += &format!("    ({name:?}, {}),\n", lit(p));
    }
    out += "];\n";
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("embedded.rs"),
        out,
    )
    .unwrap();
}
