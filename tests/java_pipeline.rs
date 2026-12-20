mod common;

use std::ffi::OsString;
use std::fs;

use common::*;

fn java_args(source: &std::path::Path, output: &std::path::Path) -> Vec<OsString> {
    vec![
        OsString::from("java"),
        source.as_os_str().to_os_string(),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
    ]
}

#[test]
fn java_hello_pipeline_produces_real_dex_and_smali() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("output");
    let source = manifest_path("examples/java/Hello.java");

    let result = run_os(&java_args(&source, &output));
    if skip_if_prerequisite(&result, "java_hello_pipeline_produces_real_dex_and_smali") {
        return;
    }
    assert_success(&result, "java Hello.java");

    let smali_dir = output.join("smali");
    let smali_files = find_files_with_extension(&smali_dir, "smali");
    assert!(!smali_files.is_empty(), "no .smali files were produced");

    let all_smali = read_all(&smali_dir, "smali");
    assert!(
        all_smali.contains("LHello;") && all_smali.contains("main([Ljava/lang/String;)V"),
        "compiled Smali does not contain the Hello entry point"
    );

    let dex = output.join("dex").join("classes.dex");
    assert!(dex.is_file());
    assert_dex_header(&dex);

    let metadata_text = fs::read_to_string(output.join("metadata.json")).unwrap();
    let metadata: serde_json::Value = serde_json::from_str(&metadata_text).unwrap();
    assert_eq!(metadata["pipeline"], "java");
    assert_eq!(metadata["smali_root"], "smali");
}

#[test]
fn java_repeated_compile_removes_stale_output() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Marker.java");
    let output = temp.path().join("out");
    fs::write(
        &source,
        "public class Marker { public static void main(String[] a) { System.out.println(\"FIRST_MARKER\"); } }\n",
    )
    .unwrap();

    let first = run_os(&java_args(&source, &output));
    if skip_if_prerequisite(&first, "java_repeated_compile_removes_stale_output") {
        return;
    }
    assert_success(&first, "first java compile");
    assert!(read_all(&output.join("smali"), "smali").contains("FIRST_MARKER"));

    fs::write(
        &source,
        "public class Marker { public static void main(String[] a) { System.out.println(\"SECOND_MARKER\"); } }\n",
    )
    .unwrap();
    let second = run_os(&java_args(&source, &output));
    assert_success(&second, "second java compile");
    let second_smali = read_all(&output.join("smali"), "smali");
    assert!(second_smali.contains("SECOND_MARKER"));
    assert!(!second_smali.contains("FIRST_MARKER"));
}

#[test]
fn java_invalid_source_reports_compiler_diagnostics() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Broken.java");
    let output = temp.path().join("out");
    fs::write(&source, "public class Broken { this is not java }\n").unwrap();

    let result = run_os(&java_args(&source, &output));
    if skip_if_prerequisite(&result, "java_invalid_source_reports_compiler_diagnostics") {
        return;
    }
    assert!(!result.status.success());
    assert_eq!(result.status.code(), Some(4));
    let err = stderr_text(&result);
    assert!(
        err.contains("Java compilation") || err.contains("javac"),
        "{err}"
    );
}
