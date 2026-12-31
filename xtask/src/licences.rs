//! Licence texts of everything inside the app, shown on its About screen.
use crate::{Result, cargo, output, root};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Licences that allow use in a paid, closed app. Each crate must offer at least one.
const ALLOWED: [&str; 11] = [
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "0BSD",
    "Unicode-3.0",
    "MPL-2.0",
    "CC0-1.0",
];

/// Licences that are fine for one library only, each decided by reading its text.
/// webpki-roots is data (the public list of certificate authorities). Its licence asks only
/// that the text goes with it, and the About screen shows it.
const DECIDED: [(&str, &str); 1] = [("webpki-roots", "CDLA-Permissive-2.0")];

const OTHER_PARTS: &str = "BusinessOS uses these open-source parts. Thank you to everyone who made them.

SQLite: public domain.

SQLCipher: Copyright (c) 2008-2026 Zetetic LLC, BSD-3-Clause. OpenSSL: Copyright The OpenSSL Project Authors, Apache-2.0.

AndroidX, Jetpack Compose, CameraX and the Kotlin libraries: Copyright Google LLC, The Android Open Source Project and JetBrains s.r.o., Apache-2.0. ZXing: Copyright ZXing authors, Apache-2.0. JNA: Copyright Timothy Wall and others, used under Apache-2.0.";

/// `(A OR B) AND C`: every AND part needs one allowed licence.
fn suitable(expression: &str) -> bool {
    expression
        .replace(" WITH LLVM-exception", "")
        .replace('/', " OR ")
        .split(" AND ")
        .all(|part| {
            part.split(" OR ")
                .any(|l| ALLOWED.contains(&l.trim_matches(['(', ')', ' '])))
        })
}

fn decided(name: &str, expression: &str) -> bool {
    DECIDED.contains(&(name, expression))
}

fn texts(dir: &Path) -> Vec<String> {
    let mut files: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    files.sort_by_key(|f| f.file_name());
    files
        .iter()
        .filter(|f| {
            let n = f.file_name().to_string_lossy().to_uppercase();
            f.path().is_file()
                && ["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"]
                    .iter()
                    .any(|p| n.starts_with(p))
        })
        .filter_map(|f| fs::read_to_string(f.path()).ok())
        .collect()
}

pub fn collect() -> Result {
    let json = output(cargo().args([
        "metadata",
        "--format-version=1",
        "--locked",
        "--filter-platform=aarch64-linux-android",
    ]))?;
    let meta: Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let packages: BTreeMap<String, Value> = list(&meta["packages"])
        .into_iter()
        .map(|p| (p["id"].as_str().unwrap_or("").into(), p))
        .collect();
    let nodes: BTreeMap<String, Value> = list(&meta["resolve"]["nodes"])
        .into_iter()
        .map(|n| (n["id"].as_str().unwrap_or("").into(), n))
        .collect();

    // Walk only what is linked into the app: no test or build tools.
    let start = packages
        .iter()
        .find(|(_, p)| p["name"] == "bos-ffi")
        .ok_or("bos-ffi not found")?;
    let mut todo = vec![start.0.clone()];
    let mut seen = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        for dep in list(&nodes[&id]["deps"]) {
            let linked = list(&dep["dep_kinds"]).iter().any(|k| k["kind"].is_null());
            if linked && let Some(pkg) = dep["pkg"].as_str() {
                todo.push(pkg.into());
            }
        }
    }

    // The same text is written once, with all the crates that use it.
    let mut by_text: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut refused = vec![];
    for id in &seen {
        let p = &packages[id];
        if p["source"].is_null() {
            continue; // our own code
        }
        let expression = p["license"].as_str().unwrap_or("none given");
        let name = format!(
            "{} {} ({expression})",
            p["name"].as_str().unwrap_or(""),
            p["version"].as_str().unwrap_or("")
        );
        if !suitable(expression) && !decided(p["name"].as_str().unwrap_or(""), expression) {
            refused.push(name.clone());
        }
        let manifest = Path::new(p["manifest_path"].as_str().unwrap_or(""));
        for t in manifest.parent().map(texts).unwrap_or_default() {
            let t = t.replace("\r\n", "\n").trim().to_string();
            by_text.entry(t).or_default().push(name.clone());
        }
        if manifest.parent().map(texts).unwrap_or_default().is_empty() {
            by_text.entry(String::new()).or_default().push(name);
        }
    }
    if !refused.is_empty() {
        return Err(format!("Licences that need a decision: {refused:?}"));
    }

    let font = fs::read_to_string(root().join("crates/render/fonts/OFL.txt"))
        .map_err(|e| format!("font licence: {e}"))?;
    let mut out = format!(
        "{OTHER_PARTS}\n\nNoto Sans fonts (Devanagari, Gujarati, Gurmukhi, Bengali, Tamil, Telugu, Kannada, Malayalam):\n\n{}",
        font.trim()
    );
    for (text, names) in &by_text {
        out += &format!("\n\n{}\n\n{text}", names.join(", "));
    }
    let assets = root().join("apps/android/app/src/main/assets");
    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
    fs::write(assets.join("licences.txt"), out.trim_end()).map_err(|e| e.to_string())?;
    println!("{} libraries, all with suitable licences", seen.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{decided, suitable};

    #[test]
    fn licence_rules() {
        assert!(suitable("MIT OR Apache-2.0"));
        assert!(suitable("(MIT OR Apache-2.0) AND Unicode-3.0"));
        assert!(suitable("MIT/Apache-2.0"));
        assert!(!suitable("GPL-3.0"));
        assert!(!suitable("MIT AND AGPL-3.0"));
        // A decision for one library opens nothing for the others.
        assert!(decided("webpki-roots", "CDLA-Permissive-2.0"));
        assert!(!decided("webpki-roots", "GPL-3.0"));
        assert!(!decided("another", "CDLA-Permissive-2.0"));
        assert!(!suitable("CDLA-Permissive-2.0"));
    }
}
