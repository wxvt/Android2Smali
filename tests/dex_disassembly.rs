mod common;

use std::ffi::OsString;
use std::fs;

use common::*;

fn dex_args(input: &std::path::Path, output: &std::path::Path) -> Vec<OsString> {
    vec![
        OsString::from("dex"),
        input.as_os_str().to_os_string(),
        OsString::from("-o"),
        output.as_os_str().to_os_string(),
    ]
}

#[test]
fn invalid_dex_is_rejected_with_clear_error() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("bad.dex");
    let output = temp.path().join("out");
    fs::write(&input, b"this is definitely not a dex file").unwrap();

    let result = run_os(&dex_args(&input, &output));
    assert_eq!(
        result.status.code(),
        Some(5),
        "stderr: {}",
        stderr_text(&result)
    );
    let err = stderr_text(&result);
    assert!(err.contains("invalid input"), "{err}");
    assert!(err.contains("DEX"), "{err}");
}

#[test]
fn disassemble_dex_generated_by_java_pipeline() {
    let temp = tempfile::tempdir().unwrap();
    let source = manifest_path("examples/java/Hello.java");
    let build_out = temp.path().join("java-out");

    let build: Vec<OsString> = vec![
        OsString::from("java"),
        source.as_os_str().to_os_string(),
        OsString::from("-o"),
        build_out.as_os_str().to_os_string(),
    ];
    let built = run_os(&build);
    if skip_if_prerequisite(&built, "disassemble_dex_generated_by_java_pipeline") {
        return;
    }
    assert_success(&built, "java pipeline to generate DEX");
    let dex = build_out.join("dex").join("classes.dex");
    assert!(dex.is_file());

    let disasm_out = temp.path().join("dex-out");
    let disassembled = run_os(&dex_args(&dex, &disasm_out));
    if skip_if_prerequisite(&disassembled, "disassemble_dex_generated_by_java_pipeline") {
        return;
    }
    assert_success(&disassembled, "dex disassembly");

    let smali = read_all(&disasm_out.join("smali"), "smali");
    assert!(
        smali.contains("LHello;"),
        "disassembled Smali lacks Hello class"
    );
    let copied_dex = disasm_out.join("dex").join("classes.dex");
    assert!(copied_dex.is_file());
    assert_dex_header(&copied_dex);
}

#[test]
fn disassemble_multidex_directory() {
    let temp = tempfile::tempdir().unwrap();
    let out_a = temp.path().join("out-a");
    let out_b = temp.path().join("out-b");
    let src_a = temp.path().join("Alpha.java");
    let src_b = temp.path().join("Beta.java");
    fs::write(
        &src_a,
        "public class Alpha { public static void main(String[] a) { System.out.println(\"A\"); } }\n",
    )
    .unwrap();
    fs::write(
        &src_b,
        "public class Beta { public static void main(String[] a) { System.out.println(\"B\"); } }\n",
    )
    .unwrap();

    for (src, out, label) in [
        (&src_a, &out_a, "java compile Alpha"),
        (&src_b, &out_b, "java compile Beta"),
    ] {
        let args: Vec<OsString> = vec![
            OsString::from("java"),
            src.as_os_str().to_os_string(),
            OsString::from("-o"),
            out.as_os_str().to_os_string(),
        ];
        let result = run_os(&args);
        if skip_if_prerequisite(&result, "disassemble_multidex_directory") {
            return;
        }
        assert_success(&result, label);
    }

    let multidex_dir = temp.path().join("multidex");
    fs::create_dir_all(&multidex_dir).unwrap();
    fs::copy(
        out_a.join("dex").join("classes.dex"),
        multidex_dir.join("classes.dex"),
    )
    .unwrap();
    fs::copy(
        out_b.join("dex").join("classes.dex"),
        multidex_dir.join("classes2.dex"),
    )
    .unwrap();

    let disasm_out = temp.path().join("multidex-out");
    let result = run_os(&dex_args(&multidex_dir, &disasm_out));
    if skip_if_prerequisite(&result, "disassemble_multidex_directory") {
        return;
    }
    assert_success(&result, "multidex disassembly");
    let smali = read_all(&disasm_out.join("smali"), "smali");
    assert!(smali.contains("LAlpha;"), "Alpha class missing");
    assert!(smali.contains("LBeta;"), "Beta class missing");
    assert!(disasm_out.join("dex").join("classes.dex").is_file());
    assert!(disasm_out.join("dex").join("classes2.dex").is_file());

    let metadata_text = fs::read_to_string(disasm_out.join("metadata.json")).unwrap();
    let metadata: serde_json::Value = serde_json::from_str(&metadata_text).unwrap();
    assert_eq!(metadata["pipeline"], "dex");
    assert_eq!(metadata["dex_files"].as_array().unwrap().len(), 2);
}
