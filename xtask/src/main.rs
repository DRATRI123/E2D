//! `cargo xtask <command>`: every build and check step, the same on a computer and in CI.
mod android;
mod checks;
mod licences;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

pub type Result<T = ()> = std::result::Result<T, String>;

const HELP: &str = "cargo xtask <command>

  doctor               show which build tools are present
  test                 format, lint, translations, licences and all tests
  bindings             make the Kotlin bindings from the Rust core
  build-apk [--debug] [--abi <abi>]
                       build the phone app into dist/ and check it
  check-translations   every text exists in every language
  licences             collect licence texts and refuse unsuitable ones";

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the repository")
        .into()
}

pub fn run(cmd: &mut Command) -> Result {
    eprintln!("> {cmd:?}");
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{:?} stopped with {s}", cmd.get_program())),
        Err(e) => Err(format!("{:?}: {e}", cmd.get_program())),
    }
}

pub fn output(cmd: &mut Command) -> Result<String> {
    let o = cmd
        .output()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn cargo() -> Command {
    let mut c = Command::new("cargo");
    c.current_dir(root());
    c
}

fn test() -> Result {
    checks::translations()?;
    licences::collect()?;
    run(cargo().args(["fmt", "--all", "--check"]))?;
    run(cargo().args([
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))?;
    run(cargo().args(["test", "--workspace"]))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        let i = args.iter().position(|a| a == name)?;
        args.get(i + 1).cloned()
    };
    let result = match args.first().map(String::as_str) {
        Some("doctor") => checks::doctor(),
        Some("test") => test(),
        Some("bindings") => android::bindings(),
        Some("build-apk") => {
            android::build_apk(args.iter().any(|a| a == "--debug"), value("--abi"))
        }
        Some("check-translations") => checks::translations(),
        Some("licences") => licences::collect(),
        _ => Err(HELP.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
