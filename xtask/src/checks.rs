use crate::{Result, android, output, root};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn doctor() -> Result {
    let tools: [(&str, &[&str]); 5] = [
        ("rustc", &["--version"]),
        ("cargo", &["ndk", "--version"]),
        ("java", &["-version"]),
        ("python3", &["--version"]),
        ("unzip", &["-v"]),
    ];
    let mut missing = 0;
    let mut show = |name: &str, found: Result<String>| match found {
        Ok(v) => println!("ok       {name}  {}", v.lines().next().unwrap_or("")),
        Err(e) => {
            missing += 1;
            println!("MISSING  {name}  {}", e.lines().next().unwrap_or(""));
        }
    };
    for (tool, args) in tools {
        show(tool, output(Command::new(tool).args(args)));
    }
    show(
        "Android SDK",
        android::sdk().map(|p| p.display().to_string()),
    );
    show(
        "Android NDK",
        android::ndk().map(|p| p.display().to_string()),
    );
    let targets = output(Command::new("rustup").args(["target", "list", "--installed"]));
    for t in [
        "aarch64-linux-android",
        "armv7-linux-androideabi",
        "x86_64-linux-android",
    ] {
        let has = targets.as_ref().is_ok_and(|l| l.contains(t));
        show(
            t,
            if has {
                Ok(String::new())
            } else {
                Err(format!("run: rustup target add {t}"))
            },
        );
    }
    if missing == 0 {
        Ok(())
    } else {
        Err(format!("{missing} tools are missing."))
    }
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn ftl_keys(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|l| !l.starts_with(['#', ' ']))
        .filter_map(|l| l.split_once('='))
        .map(|(k, _)| k.trim().to_string())
        .collect()
}

/// Names in an Android strings file, with the number of gaps to fill in each text.
fn xml_keys(text: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for line in text
        .lines()
        .filter(|l| !l.contains("translatable=\"false\""))
    {
        if let Some(rest) = line.split("name=\"").nth(1) {
            let name = rest.split('"').next().unwrap_or("");
            let gaps: BTreeSet<&str> = line.split('%').skip(1).filter_map(|p| p.get(..3)).collect();
            let gaps: Vec<&str> = gaps.into_iter().filter(|g| g.contains('$')).collect();
            keys.insert(format!("{name} {}", gaps.join(" ")));
        }
    }
    keys
}

/// App languages of this release. English is the base.
const LANGUAGES: [&str; 9] = ["hi", "gu", "mr", "pa", "bn", "ta", "te", "kn", "ml"];

/// A missing or extra text in any language stops the build.
pub fn translations() -> Result {
    let render = root().join("locales/render");
    let res = root().join("apps/android/app/src/main/res");
    let bills = ftl_keys(&read(&render.join("en.ftl"))?);
    let app = xml_keys(&read(&res.join("values/strings.xml"))?);
    for lang in LANGUAGES {
        let sets = [
            (
                "bill words",
                &bills,
                ftl_keys(&read(&render.join(format!("{lang}.ftl")))?),
            ),
            (
                "app texts",
                &app,
                xml_keys(&read(&res.join(format!("values-{lang}/strings.xml")))?),
            ),
        ];
        for (what, en, own) in sets {
            let wrong: Vec<_> = en.symmetric_difference(&own).collect();
            if !wrong.is_empty() {
                return Err(format!("English and {lang} {what} differ: {wrong:?}"));
            }
        }
    }
    println!(
        "{} bill words and {} app texts in English and {}",
        bills.len(),
        app.len(),
        LANGUAGES.join(", ")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_missing_text_and_missing_gap() {
        let en = xml_keys("<string name=\"a\">Hi %1$s</string>\n<string name=\"b\">x</string>");
        assert_ne!(
            en,
            xml_keys("<string name=\"a\">Hi</string>\n<string name=\"b\">x</string>")
        );
        assert_ne!(en, xml_keys("<string name=\"a\">Hi %1$s</string>"));
        assert_eq!(ftl_keys("# c\na = 1\nb-c = 2\n").len(), 2);
    }
}
