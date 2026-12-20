mod common;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use common::*;

fn apk_decode_args(input: &std::path::Path, output: &std::path::Path) -> Vec<OsString> {
    vec![
        OsString::from("apk"),
        OsString::from("decode"),
        input.as_os_str().to_os_string(),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
    ]
}

fn test_apk_fixture() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("ANDROID2SMALI_TEST_APK") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let default = manifest_path("examples/apk/test.apk");
    if default.is_file() {
        return Some(default);
    }
    None
}

#[test]
fn invalid_apk_input_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("bad.apk");
    let output = temp.path().join("decoded");
    fs::write(&input, b"not an apk").unwrap();

    let result = run_os(&apk_decode_args(&input, &output));
    assert_eq!(
        result.status.code(),
        Some(5),
        "stderr: {}",
        stderr_text(&result)
    );
    let err = stderr_text(&result);
    assert!(err.contains("invalid input"), "{err}");
    assert!(err.contains("APK") || err.contains("ZIP"), "{err}");
}

#[test]
fn decode_and_rebuild_test_apk() {
    let temp = tempfile::tempdir().unwrap();
    let Some(apk) = test_apk_fixture() else {
        eprintln!(
            "SKIP decode_and_rebuild_test_apk: no redistributable test APK fixture found; place one at examples/apk/test.apk or set ANDROID2SMALI_TEST_APK"
        );
        return;
    };
    let decoded = temp.path().join("decoded");

    let result = run_os(&apk_decode_args(&apk, &decoded));
    if skip_if_prerequisite(&result, "decode_and_rebuild_test_apk") {
        return;
    }
    assert_success(&result, "apk decode");
    assert!(
        decoded.join("AndroidManifest.xml").is_file(),
        "manifest was not decoded"
    );
    assert!(decoded.join("apktool.yml").is_file(), "apktool.yml missing");

    let rebuilt = temp.path().join("rebuilt.apk");
    let build_args: Vec<OsString> = vec![
        OsString::from("apk"),
        OsString::from("build"),
        decoded.as_os_str().to_os_string(),
        OsString::from("-o"),
        rebuilt.as_os_str().to_os_string(),
    ];
    let build_result = run_os(&build_args);
    if skip_if_prerequisite(&build_result, "decode_and_rebuild_test_apk") {
        return;
    }
    assert_success(&build_result, "apk build");
    let bytes = fs::read(&rebuilt).expect("rebuilt APK should exist");
    assert!(bytes.starts_with(b"PK"), "rebuilt APK is not a ZIP/APK");
}

#[test]
fn apk_build_rejects_non_apktool_directory() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("empty-project");
    fs::create_dir_all(&project).unwrap();
    let output = temp.path().join("out.apk");
    let args: Vec<OsString> = vec![
        OsString::from("apk"),
        OsString::from("build"),
        project.as_os_str().to_os_string(),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
    ];
    let result = run_os(&args);
    if skip_if_prerequisite(&result, "apk_build_rejects_non_apktool_directory") {
        return;
    }
    assert!(!result.status.success());
    let err = stderr_text(&result);
    assert!(err.contains("apktool.yml"), "{err}");
}
