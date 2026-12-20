mod common;

use std::fs;
use std::path::Path;

use common::*;

fn fake_sdk(root: &Path, with_android_jar: bool) {
    let platform = root.join("platforms").join("android-35");
    fs::create_dir_all(&platform).unwrap();
    if with_android_jar {
        fs::write(platform.join("android.jar"), b"fake jar").unwrap();
    }
    let older = root.join("platforms").join("android-34");
    fs::create_dir_all(&older).unwrap();
    fs::write(older.join("android.jar"), b"fake jar").unwrap();
    let bt35 = root.join("build-tools").join("35.0.0");
    fs::create_dir_all(&bt35).unwrap();
    fs::write(bt35.join("d8.bat"), b"fake d8").unwrap();
    let bt34 = root.join("build-tools").join("34.0.0");
    fs::create_dir_all(&bt34).unwrap();
    fs::write(bt34.join("d8"), b"fake d8").unwrap();
}

fn toml_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

#[test]
fn version_and_help_are_available() {
    let version = run_isolated(&["--version"]);
    assert_success(&version, "--version");
    let version_out = stdout_text(&version);
    assert!(version_out.contains("0.1.0"), "{version_out}");

    let help = run_isolated(&["--help"]);
    assert_success(&help, "--help");
    let help_out = stdout_text(&help);
    for command in [
        "kotlin",
        "java",
        "dex",
        "smali",
        "bytecode",
        "apk",
        "install",
        "platforms",
        "doctor",
        "tools",
    ] {
        assert!(
            help_out.contains(command),
            "help missing `{command}`:\n{help_out}"
        );
    }
    assert!(help_out.contains("--keep-intermediates"));
    assert!(help_out.contains("--json"));
    assert!(help_out.contains("Android2Smali install"));
    assert!(help_out.contains("SHA-256"));

    let kotlin_help = run_isolated(&["kotlin", "--help"]);
    assert_success(&kotlin_help, "kotlin --help");
    let kotlin_help_out = stdout_text(&kotlin_help);
    for option in ["--min-api", "--classpath", "--platform", "--output"] {
        assert!(
            kotlin_help_out.contains(option),
            "kotlin help missing `{option}`:\n{kotlin_help_out}"
        );
    }
}

#[test]
fn invalid_configuration_reports_error_and_json_error() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("bad.toml");
    fs::write(&config, "not = [valid toml").unwrap();

    let human = run_isolated(&["--config", config.to_str().unwrap(), "platforms"]);
    assert_eq!(human.status.code(), Some(3));
    let err = stderr_text(&human);
    assert!(err.contains("configuration error"), "{err}");
    assert!(stdout_text(&human).is_empty());

    let json = run_isolated(&["--json", "--config", config.to_str().unwrap(), "platforms"]);
    assert_eq!(json.status.code(), Some(3));
    let json_err: serde_json::Value = serde_json::from_str(&stderr_text(&json)).unwrap();
    assert_eq!(json_err["success"], false);
    assert_eq!(json_err["error"]["kind"], "config_error");
    assert_eq!(json_err["error"]["exit_code"], 3);
    assert!(stdout_text(&json).is_empty());
}

#[test]
fn missing_configured_javac_reports_actionable_error() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "[tools]\njavac = \"missing-tools/javac-not-real\"\n",
    )
    .unwrap();
    let output_dir = temp.path().join("out");
    let source = manifest_path("examples/java/Hello.java");
    let result = run_isolated(&[
        "--config",
        config.to_str().unwrap(),
        "java",
        source.to_str().unwrap(),
        "-o",
        output_dir.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(3),
        "stderr: {}",
        stderr_text(&result)
    );
    let err = stderr_text(&result);
    assert!(err.contains("javac"), "{err}");
    assert!(err.contains("not found"), "{err}");
}

#[test]
fn missing_sdk_reports_guidance() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("config.toml");
    let missing_sdk = temp.path().join("no-such-sdk");
    fs::write(
        &config,
        format!("[android]\nsdk = \"{}\"\n", toml_path(&missing_sdk)),
    )
    .unwrap();
    let result = run_isolated(&["--config", config.to_str().unwrap(), "platforms"]);
    assert_eq!(result.status.code(), Some(3));
    let err = stderr_text(&result);
    assert!(err.contains("Android SDK not found"), "{err}");
    assert!(
        err.contains("ANDROID_HOME") || err.contains("guidance"),
        "{err}"
    );
}

#[test]
fn missing_android_jar_is_reported() {
    let temp = tempfile::tempdir().unwrap();
    let sdk = temp.path().join("sdk");
    fake_sdk(&sdk, false);
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        format!(
            "[android]\nsdk = \"{}\"\nplatform = \"android-35\"\n",
            toml_path(&sdk)
        ),
    )
    .unwrap();
    let output_dir = temp.path().join("out");
    let source = manifest_path("examples/java/Hello.java");
    let result = run_isolated(&[
        "--config",
        config.to_str().unwrap(),
        "java",
        source.to_str().unwrap(),
        "-o",
        output_dir.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(3),
        "stderr: {}",
        stderr_text(&result)
    );
    let err = stderr_text(&result);
    assert!(err.contains("android.jar"), "{err}");
}

#[test]
fn missing_android_platform_is_reported_with_available_list() {
    let temp = tempfile::tempdir().unwrap();
    let sdk = temp.path().join("sdk");
    fake_sdk(&sdk, true);
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        format!(
            "[android]\nsdk = \"{}\"\nplatform = \"android-99\"\n",
            toml_path(&sdk)
        ),
    )
    .unwrap();
    let output_dir = temp.path().join("out");
    let source = manifest_path("examples/java/Hello.java");
    let result = run_isolated(&[
        "--config",
        config.to_str().unwrap(),
        "java",
        source.to_str().unwrap(),
        "-o",
        output_dir.to_str().unwrap(),
    ]);
    assert_eq!(
        result.status.code(),
        Some(3),
        "stderr: {}",
        stderr_text(&result)
    );
    let err = stderr_text(&result);
    assert!(err.contains("android-99"), "{err}");
    assert!(
        err.contains("android-35"),
        "available platforms not listed: {err}"
    );
}

#[test]
fn platforms_lists_fake_sdk_platforms_and_build_tools() {
    let temp = tempfile::tempdir().unwrap();
    let sdk = temp.path().join("sdk");
    fake_sdk(&sdk, true);
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        format!("[android]\nsdk = \"{}\"\n", toml_path(&sdk)),
    )
    .unwrap();
    let result = run_isolated(&["--json", "--config", config.to_str().unwrap(), "platforms"]);
    assert_success(&result, "platforms json");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&result)).unwrap();
    let platforms = report["platforms"].as_array().unwrap();
    assert_eq!(platforms.len(), 2);
    assert_eq!(platforms[0]["name"], "android-35");
    assert_eq!(platforms[0]["api_level"], 35);
    let build_tools = report["build_tools"].as_array().unwrap();
    assert_eq!(build_tools.len(), 2);
    assert_eq!(build_tools[0]["version"], "35.0.0");
}

#[test]
fn config_relative_tool_paths_and_environment_override_work() {
    let temp = tempfile::tempdir().unwrap();
    let config_dir = temp.path().join("cfg");
    let tools_dir = config_dir.join("rel-tools");
    fs::create_dir_all(&tools_dir).unwrap();
    let relative_java = tools_dir.join("fake-java");
    fs::write(&relative_java, b"fake").unwrap();
    let config = config_dir.join("config.toml");
    fs::write(
        &config,
        "[tools]\njava = \"rel-tools/fake-java\"\n[build]\ninclude_kotlin_stdlib = false\n",
    )
    .unwrap();

    let result = run_isolated(&["--json", "--config", config.to_str().unwrap(), "tools"]);
    assert_success(&result, "tools json");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&result)).unwrap();
    let java_check = report["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "java")
        .unwrap();
    assert_eq!(java_check["status"], "ok");
    assert_eq!(
        Path::new(java_check["detail"].as_str().unwrap()),
        relative_java.as_path()
    );

    let override_java = temp.path().join("env-java");
    fs::write(&override_java, b"fake").unwrap();
    let override_java_text = override_java.display().to_string();
    let output = run_isolated_env(
        &["--json", "--config", config.to_str().unwrap(), "tools"],
        &[("A2S_JAVA", override_java_text.as_str())],
    );
    assert_success(&output, "tools json with env override");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    let java_check = report["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "java")
        .unwrap();
    assert_eq!(
        Path::new(java_check["detail"].as_str().unwrap()),
        override_java.as_path()
    );
}

#[test]
fn doctor_and_tools_report_missing_prerequisites() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("config.toml");
    fs::write(
        &config,
        "[android]\nsdk = \"missing-sdk\"\n[tools]\njava = \"missing/java\"\njavac = \"missing/javac\"\nkotlinc = \"missing/kotlinc\"\nkotlin_stdlib = \"missing/kotlin-stdlib.jar\"\nbaksmali = \"missing/baksmali\"\nsmali = \"missing/smali\"\napktool = \"missing/apktool\"\nd8 = \"missing/d8\"\n",
    )
    .unwrap();

    let doctor = run_isolated(&["--json", "--config", config.to_str().unwrap(), "doctor"]);
    assert_eq!(doctor.status.code(), Some(3));
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&doctor)).unwrap();
    assert_eq!(report["success"], false);
    let checks = report["checks"].as_array().unwrap();
    assert!(
        checks.len() >= 10,
        "expected detailed checks, got {checks:?}"
    );
    let java_check = checks.iter().find(|item| item["name"] == "java").unwrap();
    assert_eq!(java_check["status"], "missing");
    assert!(java_check["detail"].as_str().unwrap().contains("not found"));
    assert!(!stderr_text(&doctor).is_empty());

    let tools = run_isolated(&["--json", "--config", config.to_str().unwrap(), "tools"]);
    assert_success(&tools, "tools report should not fail");
    let tools_report: serde_json::Value = serde_json::from_str(&stdout_text(&tools)).unwrap();
    let names: Vec<&str> = tools_report["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    for expected in [
        "java", "javac", "kotlinc", "baksmali", "smali", "apktool", "d8",
    ] {
        assert!(names.contains(&expected), "tools report missing {expected}");
    }
}
