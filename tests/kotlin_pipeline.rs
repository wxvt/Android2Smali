mod common;

use std::ffi::OsString;
use std::fs;

use common::*;

fn kotlin_args(source: &std::path::Path, output: &std::path::Path) -> Vec<OsString> {
    vec![
        OsString::from("kotlin"),
        source.as_os_str().to_os_string(),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
    ]
}

#[test]
fn kotlin_hello_pipeline_produces_real_dex_and_smali() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("output");
    let source = manifest_path("examples/kotlin/Hello.kt");

    let result = run_os(&kotlin_args(&source, &output));
    if skip_if_prerequisite(&result, "kotlin_hello_pipeline_produces_real_dex_and_smali") {
        return;
    }
    assert_success(&result, "kotlin Hello.kt");

    let smali_dir = output.join("smali");
    assert!(smali_dir.is_dir(), "smali output directory missing");
    let smali_files = find_files_with_extension(&smali_dir, "smali");
    assert!(!smali_files.is_empty(), "no .smali files were produced");

    let all_smali = read_all(&smali_dir, "smali");
    assert!(
        all_smali.contains("HelloKt") && all_smali.contains(".method public static final main"),
        "compiled Smali does not contain the HelloKt entry point"
    );

    let dex = output.join("dex").join("classes.dex");
    assert!(dex.is_file(), "dex/classes.dex missing");
    assert_dex_header(&dex);

    let metadata_text = fs::read_to_string(output.join("metadata.json")).unwrap();
    let metadata: serde_json::Value = serde_json::from_str(&metadata_text).unwrap();
    assert_eq!(metadata["pipeline"], "kotlin");
    assert_eq!(metadata["smali_root"], "smali");
    assert!(metadata["smali_file_count"].as_u64().unwrap() > 0);
}

#[test]
fn kotlin_repeated_compile_removes_stale_output() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Main.kt");
    let output = temp.path().join("out");
    fs::write(&source, "fun main() { println(\"FIRST_MARKER\") }\n").unwrap();

    let first = run_os(&kotlin_args(&source, &output));
    if skip_if_prerequisite(&first, "kotlin_repeated_compile_removes_stale_output") {
        return;
    }
    assert_success(&first, "first kotlin compile");
    let first_smali = read_all(&output.join("smali"), "smali");
    assert!(first_smali.contains("FIRST_MARKER"));

    fs::write(&source, "fun main() { println(\"SECOND_MARKER\") }\n").unwrap();
    let second = run_os(&kotlin_args(&source, &output));
    assert_success(&second, "second kotlin compile");
    let second_smali = read_all(&output.join("smali"), "smali");
    assert!(second_smali.contains("SECOND_MARKER"));
    assert!(
        !second_smali.contains("FIRST_MARKER"),
        "stale Smali output from previous compile was retained"
    );
}

#[test]
fn kotlin_handles_paths_with_spaces_and_unicode() {
    let temp = tempfile::tempdir().unwrap();
    let work = temp.path().join("space ü dir");
    fs::create_dir_all(&work).unwrap();
    let source = work.join("Main.kt");
    let output = temp.path().join("out space ü");
    fs::write(&source, "fun main() { println(\"UNICODE_PATH\") }\n").unwrap();

    let result = run_os(&kotlin_args(&source, &output));
    if skip_if_prerequisite(&result, "kotlin_handles_paths_with_spaces_and_unicode") {
        return;
    }
    assert_success(&result, "kotlin compile with spaces/unicode");
    assert!(output.join("dex").join("classes.dex").is_file());
    assert!(!find_files_with_extension(&output.join("smali"), "smali").is_empty());
}

#[test]
fn kotlin_invalid_source_reports_compiler_diagnostics() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Broken.kt");
    let output = temp.path().join("out");
    fs::write(&source, "fun broken( {\n").unwrap();

    let result = run_os(&kotlin_args(&source, &output));
    if skip_if_prerequisite(
        &result,
        "kotlin_invalid_source_reports_compiler_diagnostics",
    ) {
        return;
    }
    assert!(
        !result.status.success(),
        "invalid Kotlin source unexpectedly succeeded"
    );
    assert_eq!(result.status.code(), Some(4));
    let err = stderr_text(&result);
    assert!(
        err.contains("Kotlin compilation") || err.contains("kotlinc"),
        "compiler diagnostics were not preserved: {err}"
    );
}

#[test]
fn kotlin_rejects_non_kotlin_source() {
    let temp = tempfile::tempdir().unwrap();
    let source = manifest_path("examples/java/Hello.java");
    let output = temp.path().join("out");
    let result = run_os(&kotlin_args(&source, &output));
    assert_eq!(result.status.code(), Some(5));
    let err = stderr_text(&result);
    assert!(
        err.contains("Kotlin") && err.contains("invalid input"),
        "{err}"
    );
}
