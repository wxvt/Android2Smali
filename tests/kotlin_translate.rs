mod common;

use std::fs;

use common::*;

#[test]
fn live_translate_uses_vendored_android_37_and_returns_smali() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("LiveTranslate.kt");
    fs::write(
        &source,
        "fun main() { println(\"LIVE_TRANSLATE_MARKER\") }\n",
    )
    .unwrap();

    let result = run_strs(&[
        "--json",
        "translate",
        source.to_str().unwrap(),
        "--platform",
        "android-37",
    ]);
    if skip_if_prerequisite(
        &result,
        "live_translate_uses_vendored_android_37_and_returns_smali",
    ) {
        return;
    }
    assert_success(&result, "translate LiveTranslate.kt");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&result)).unwrap();
    assert_eq!(report["success"], true);
    assert_eq!(report["pipeline"], "kotlin-smali-live");
    assert_eq!(report["platform"], "android-37");
    assert_eq!(report["min_api"], 21);
    assert!(report["workspace"].is_null());
    let files = report["files"].as_array().unwrap();
    assert!(
        !files.is_empty(),
        "live translation produced no Smali files"
    );
    let combined: String = files
        .iter()
        .map(|file| file["contents"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        combined.contains("LLiveTranslateKt;")
            && combined.contains(".method public static final main")
            && combined.contains("LIVE_TRANSLATE_MARKER"),
        "live Smali missing expected class/method/marker:\n{combined}"
    );
    assert!(
        files
            .iter()
            .any(|file| file["path"] == "LiveTranslateKt.smali"),
        "expected relative Smali path: {files:?}"
    );
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "fun main() { println(\"LIVE_TRANSLATE_MARKER\") }\n",
        "translation must not modify the source file"
    );
    assert_eq!(
        fs::read_dir(temp.path()).unwrap().count(),
        1,
        "live translation must not create output files next to the source"
    );
}

#[test]
fn live_translate_human_output_is_smali_text() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Printed.kt");
    fs::write(&source, "fun main() { println(\"PRINTED_MARKER\") }\n").unwrap();

    let result = run_strs(&["translate", source.to_str().unwrap()]);
    if skip_if_prerequisite(&result, "live_translate_human_output_is_smali_text") {
        return;
    }
    assert_success(&result, "translate Printed.kt");
    let stdout = stdout_text(&result);
    assert!(
        stdout.contains("// PrintedKt.smali")
            && stdout.contains(".class public final LPrintedKt;")
            && stdout.contains("PRINTED_MARKER"),
        "live translation stdout should be Smali text:\n{stdout}"
    );
}

#[test]
fn live_translate_invalid_source_reports_compiler_diagnostics() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Broken.kt");
    fs::write(&source, "fun broken( {\n").unwrap();

    let result = run_strs(&["--json", "translate", source.to_str().unwrap()]);
    if skip_if_prerequisite(
        &result,
        "live_translate_invalid_source_reports_compiler_diagnostics",
    ) {
        return;
    }
    assert_eq!(
        result.status.code(),
        Some(4),
        "stderr: {}",
        stderr_text(&result)
    );
    let err = stderr_text(&result);
    assert!(
        err.contains("Kotlin compilation") || err.contains("kotlinc"),
        "compiler diagnostics were not preserved: {err}"
    );
}

#[test]
fn live_translate_rejects_non_kotlin_input() {
    let result = run_isolated(&["translate", "examples/java/Hello.java"]);
    assert_eq!(result.status.code(), Some(5));
    let err = stderr_text(&result);
    assert!(
        err.contains("Kotlin") && err.contains("invalid input"),
        "{err}"
    );
}
