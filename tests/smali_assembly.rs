mod common;

use std::ffi::OsString;
use std::fs;

use common::*;

fn smali_args(input: &std::path::Path, output: &std::path::Path) -> Vec<OsString> {
    vec![
        OsString::from("smali"),
        input.as_os_str().to_os_string(),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
    ]
}

#[test]
fn assemble_smali_fixture_and_round_trip() {
    let temp = tempfile::tempdir().unwrap();
    let input = manifest_path("examples/smali");
    let dex_path = temp.path().join("out.dex");

    let assembled = run_os(&smali_args(&input, &dex_path));
    if skip_if_prerequisite(&assembled, "assemble_smali_fixture_and_round_trip") {
        return;
    }
    assert_success(&assembled, "smali assembly");
    assert!(dex_path.is_file(), "assembled DEX missing");
    assert_dex_header(&dex_path);

    let round_trip = temp.path().join("round-trip");
    let disasm_args: Vec<OsString> = vec![
        OsString::from("dex"),
        dex_path.as_os_str().to_os_string(),
        OsString::from("-o"),
        round_trip.as_os_str().to_os_string(),
    ];
    let disassembled = run_os(&disasm_args);
    if skip_if_prerequisite(&disassembled, "assemble_smali_fixture_and_round_trip") {
        return;
    }
    assert_success(&disassembled, "round-trip disassembly");
    let smali = read_all(&round_trip.join("smali"), "smali");
    assert!(
        smali.contains("Lcom/example/Hello;"),
        "Hello class missing after round trip"
    );
    assert!(
        smali.contains("main([Ljava/lang/String;)V"),
        "main method missing after round trip"
    );
}

#[test]
fn assemble_smali_to_directory_layout() {
    let temp = tempfile::tempdir().unwrap();
    let input = manifest_path("examples/smali");
    let output_dir = temp.path().join("out-dir");

    let assembled = run_os(&smali_args(&input, &output_dir));
    if skip_if_prerequisite(&assembled, "assemble_smali_to_directory_layout") {
        return;
    }
    assert_success(&assembled, "smali assembly to directory");
    let dex = output_dir.join("dex").join("classes.dex");
    assert!(dex.is_file());
    assert_dex_header(&dex);
    let metadata_text = fs::read_to_string(output_dir.join("metadata.json")).unwrap();
    let metadata: serde_json::Value = serde_json::from_str(&metadata_text).unwrap();
    assert_eq!(metadata["pipeline"], "smali");
    assert_eq!(metadata["dex_files"][0], "dex/classes.dex");
}

#[test]
fn invalid_smali_reports_assembler_diagnostics() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("smali-input");
    fs::create_dir_all(&input).unwrap();
    fs::write(input.join("Broken.smali"), "this is not valid smali\n").unwrap();
    let output = temp.path().join("bad.dex");

    let result = run_os(&smali_args(&input, &output));
    if skip_if_prerequisite(&result, "invalid_smali_reports_assembler_diagnostics") {
        return;
    }
    assert!(
        !result.status.success(),
        "invalid Smali unexpectedly assembled"
    );
    assert_eq!(result.status.code(), Some(4));
    let err = stderr_text(&result);
    assert!(
        err.contains("Smali assembly") || err.contains("smali"),
        "{err}"
    );
}

#[test]
fn smali_rejects_directory_without_smali_files() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("empty");
    fs::create_dir_all(&input).unwrap();
    let output = temp.path().join("out.dex");

    let result = run_os(&smali_args(&input, &output));
    assert_eq!(result.status.code(), Some(5));
    let err = stderr_text(&result);
    assert!(
        err.contains("invalid input") || err.contains("smali"),
        "{err}"
    );
}
