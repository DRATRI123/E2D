use crate::{Result, cargo, licences, output, root, run};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ABIS: [&str; 3] = ["arm64-v8a", "armeabi-v7a", "x86_64"];
const NDK: &str = "29.0.14206865";
const BUILD_TOOLS: &str = "36.0.0";

pub fn sdk() -> Result<PathBuf> {
    let dir = std::env::var_os("ANDROID_HOME").ok_or("Set ANDROID_HOME to the Android SDK.")?;
    Ok(dir.into())
}

pub fn ndk() -> Result<PathBuf> {
    let dir = sdk()?.join("ndk").join(NDK);
    if dir.exists() {
        Ok(dir)
    } else {
        Err(format!("Android NDK {NDK} is missing."))
    }
}

fn app() -> PathBuf {
    root().join("apps/android/app")
}

/// The bindings are read from a host build, because the phone libraries are stripped.
pub fn bindings() -> Result {
    run(cargo().args(["build", "-p", "bos-ffi", "--features", "bindgen"]))?;
    let library = root().join("target/debug").join(format!(
        "{}bos_core{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    let out = app().join("src/main/java");
    run(Command::new(root().join("target/debug/uniffi-bindgen"))
        .current_dir(root())
        .args(["generate", "--language", "kotlin", "--no-format"])
        .arg("--out-dir")
        .arg(out)
        .arg(library))
}

pub fn build_apk(debug: bool, abi: Option<String>) -> Result {
    let abis: Vec<&str> = match &abi {
        Some(a) if ABIS.contains(&a.as_str()) => vec![a],
        Some(a) => return Err(format!("{a} is not one of {ABIS:?}")),
        None => ABIS.to_vec(),
    };
    licences::collect()?;
    bindings()?;

    let libs = app().join("src/main/jniLibs");
    let mut ndk_build = cargo();
    ndk_build
        .env("ANDROID_NDK_HOME", ndk()?)
        .args(["ndk", "--platform", "26"]);
    for a in &abis {
        ndk_build.args(["--target", a]);
    }
    ndk_build.arg("--output-dir").arg(&libs);
    run(ndk_build.args(["build", "--release", "-p", "bos-ffi", "--lib"]))?;

    let kind = if debug { "debug" } else { "release" };
    let task = if debug {
        "assembleDebug"
    } else {
        "assembleRelease"
    };
    let gradle = if cfg!(windows) {
        "gradlew.bat"
    } else {
        "gradlew"
    };
    let project = root().join("apps/android");
    run(Command::new(project.join(gradle))
        .current_dir(&project)
        .arg(task))?;

    let dist = root().join("dist");
    fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
    for a in &abis {
        let made = app()
            .join("build/outputs/apk")
            .join(kind)
            .join(format!("app-{a}-{kind}.apk"));
        let apk = dist.join(format!("businessos-{a}-{kind}.apk"));
        fs::copy(&made, &apk).map_err(|e| format!("{}: {e}", made.display()))?;
        check_apk(&apk, a)?;
        let size = fs::metadata(&apk).map_err(|e| e.to_string())?.len();
        println!("{}  {:.1} MB", apk.display(), size as f64 / 1e6);
    }
    Ok(())
}

/// Google Play needs 64-bit libraries that load on phones with 16 KB memory pages.
fn check_apk(apk: &Path, abi: &str) -> Result {
    let tools = sdk()?.join("build-tools").join(BUILD_TOOLS);
    output(
        Command::new(tools.join("zipalign"))
            .args(["-c", "-P", "16", "4"])
            .arg(apk),
    )
    .map_err(|e| format!("{} is not aligned to 16 KB: {e}", apk.display()))?;
    output(
        Command::new(tools.join("apksigner"))
            .args(["verify"])
            .arg(apk),
    )?;
    if abi == "armeabi-v7a" {
        return Ok(()); // 16 KB pages exist only on 64-bit phones.
    }
    let dir = root().join("target/apk-check").join(abi);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    run(Command::new("unzip")
        .arg("-qo")
        .arg(apk)
        .arg("lib/*")
        .arg("-d")
        .arg(&dir))?;
    let readelf = ndk()?
        .join("toolchains/llvm/prebuilt")
        .join(host())
        .join("bin/llvm-readelf");
    let folder = dir.join("lib").join(abi);
    for file in fs::read_dir(&folder).map_err(|e| e.to_string())?.flatten() {
        let text = output(Command::new(&readelf).args(["-lW"]).arg(file.path()))?;
        for line in text.lines().filter(|l| l.trim_start().starts_with("LOAD")) {
            let align = line.split_whitespace().last().unwrap_or("0x0");
            let n = u64::from_str_radix(align.trim_start_matches("0x"), 16).unwrap_or(0);
            if n < 0x4000 {
                return Err(format!(
                    "{:?} is aligned to {align}, not 16 KB",
                    file.file_name()
                ));
            }
        }
    }
    Ok(())
}

fn host() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin-x86_64",
        "windows" => "windows-x86_64",
        _ => "linux-x86_64",
    }
}
