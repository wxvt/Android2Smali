#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_android2smali"))
}

pub fn manifest_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

pub fn run(args: &[&OsStr]) -> Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("failed to run Android2Smali binary")
}

pub fn run_strs(args: &[&str]) -> Output {
    let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
    run_os(&owned)
}

pub fn run_os(args: &[OsString]) -> Output {
    let refs: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    run(&refs)
}

/// Runs the binary with all Android SDK and tool-override environment variables cleared.
pub fn run_isolated(args: &[&str]) -> Output {
    run_isolated_env(args, &[])
}

pub fn run_isolated_env(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(binary());
    command.args(args);
    for var in [
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "ANDROID2SMALI_CONFIG",
        "ANDROID2SMALI_HOME",
        "ANDROID2SMALI_PLATFORM",
        "ANDROID2SMALI_BUILD_TOOLS",
        "ANDROID2SMALI_MIN_API",
        "ANDROID2SMALI_KEEP_INTERMEDIATES",
        "ANDROID2SMALI_TIMEOUT_SECS",
        "JAVA_HOME",
        "KOTLIN_HOME",
        "A2S_JAVA",
        "A2S_JAVAC",
        "A2S_KOTLINC",
        "A2S_KOTLIN_STDLIB",
        "A2S_BAKSMALI",
        "A2S_SMALI",
        "A2S_APKTOOL",
        "A2S_D8",
    ] {
        command.env_remove(var);
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    command
        .output()
        .expect("failed to run Android2Smali binary")
}

pub fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Returns true when the command failed only because a prerequisite tool/component is missing.
pub fn is_prerequisite_missing(output: &Output) -> bool {
    output.status.code() == Some(3)
}

pub fn skip_if_prerequisite(output: &Output, test_name: &str) -> bool {
    if is_prerequisite_missing(output) {
        eprintln!(
            "SKIP {test_name}: prerequisite missing (exit 3): {}",
            stderr_text(output).trim()
        );
        return true;
    }
    false
}

pub fn assert_success(output: &Output, context: &str) {
    assert!(
        output.status.success(),
        "{context} failed with status {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        stdout_text(output),
        stderr_text(output)
    );
}

pub fn find_files_with_extension(root: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    collect(root, extension, &mut found);
    found.sort();
    found
}

fn collect(dir: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, extension, found);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        {
            found.push(path);
        }
    }
}

pub fn read_all(root: &Path, extension: &str) -> String {
    let mut combined = String::new();
    for file in find_files_with_extension(root, extension) {
        if let Ok(text) = fs::read_to_string(&file) {
            combined.push_str(&text);
            combined.push('\n');
        }
    }
    combined
}

pub fn assert_dex_header(path: &Path) {
    let bytes = fs::read(path).expect("DEX file should be readable");
    assert!(bytes.len() >= 112, "DEX file too small: {}", bytes.len());
    assert!(
        bytes.starts_with(b"dex\n"),
        "DEX file does not start with dex magic"
    );
}
