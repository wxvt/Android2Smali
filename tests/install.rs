mod common;

use std::fs;
use std::path::Path;

use common::*;

fn write_file(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn executable_name(name: &str) -> String {
    if cfg!(windows) {
        match name {
            "java" | "javac" => format!("{name}.exe"),
            _ => format!("{name}.bat"),
        }
    } else {
        name.to_string()
    }
}

fn seed_managed_tools(root: &Path) {
    let tools = root.join("tools");

    for program in ["java", "javac"] {
        write_file(
            &tools.join("jdk").join("bin").join(executable_name(program)),
            b"fake jdk",
        );
    }

    write_file(
        &tools
            .join("kotlin")
            .join("bin")
            .join(executable_name("kotlinc")),
        b"fake kotlinc",
    );
    write_file(
        &tools.join("kotlin").join("lib").join("kotlin-stdlib.jar"),
        b"fake stdlib",
    );

    write_file(
        &tools
            .join("android-sdk")
            .join("platforms")
            .join("android-35")
            .join("android.jar"),
        b"fake android.jar",
    );
    let d8_name = if cfg!(windows) { "d8.bat" } else { "d8" };
    write_file(
        &tools
            .join("android-sdk")
            .join("build-tools")
            .join("35.0.0")
            .join(d8_name),
        b"fake d8",
    );

    write_file(&tools.join("baksmali-3.0.10-fat.jar"), b"fake baksmali");
    write_file(&tools.join("smali-3.0.10-fat.jar"), b"fake smali");
    write_file(&tools.join("apktool_3.0.3.jar"), b"fake apktool");
}

#[test]
fn install_skips_all_existing_managed_tools() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();
    seed_managed_tools(&root);

    let config = temp.path().join("empty.toml");
    fs::write(&config, "").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let output = run_isolated_env(
        &["--json", "--config", config_text, "install"],
        &[("ANDROID2SMALI_HOME", root_text), ("PATH", empty_path_text)],
    );
    assert_success(&output, "install with managed tools present");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    assert_eq!(report["success"], true);
    assert_eq!(report["dry_run"], false);
    assert_eq!(Path::new(report["project_root"].as_str().unwrap()), root);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 7);
    for item in items {
        assert_eq!(
            item["status"], "present",
            "expected existing tool to be skipped: {item}"
        );
    }
    let names: Vec<&str> = items
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    for expected in [
        "java",
        "kotlinc",
        "android-platform",
        "android-build-tools",
        "baksmali",
        "smali",
        "apktool",
    ] {
        assert!(names.contains(&expected), "missing {expected} in {names:?}");
    }
}

#[test]
fn install_dry_run_plans_missing_tools_without_modifying_project() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();

    let config = temp.path().join("empty.toml");
    fs::write(&config, "").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let output = run_isolated_env(
        &["--json", "--config", config_text, "install", "--dry-run"],
        &[("ANDROID2SMALI_HOME", root_text), ("PATH", empty_path_text)],
    );
    assert_success(&output, "install --dry-run");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    assert_eq!(report["success"], true);
    assert_eq!(report["dry_run"], true);
    assert_eq!(Path::new(report["project_root"].as_str().unwrap()), root);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 7);
    for item in items {
        assert_eq!(
            item["status"], "would_install",
            "expected dry-run plan for missing tool: {item}"
        );
        assert!(
            item["detail"].as_str().unwrap().contains("into `"),
            "dry-run detail should explain destination: {item}"
        );
    }
    assert!(
        !root.exists(),
        "dry run must not create the project tools directory"
    );
}

#[test]
fn runtime_uses_managed_sdk_components_when_environment_sdk_is_incomplete() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();
    seed_managed_tools(&root);

    let env_sdk = temp.path().join("env-sdk");
    let env_platform = env_sdk.join("platforms").join("android-34");
    fs::create_dir_all(&env_platform).unwrap();
    fs::write(env_platform.join("android.jar"), b"fake android.jar").unwrap();

    let config = temp.path().join("empty.toml");
    fs::write(&config, "").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let env_sdk_text = env_sdk.to_str().unwrap();
    let envs = [
        ("ANDROID2SMALI_HOME", root_text),
        ("ANDROID_HOME", env_sdk_text),
        ("PATH", empty_path_text),
    ];

    let platforms = run_isolated_env(&["--json", "--config", config_text, "platforms"], &envs);
    assert_success(&platforms, "platforms with managed SDK fallback");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&platforms)).unwrap();
    assert_eq!(
        Path::new(report["sdk_root"].as_str().unwrap()),
        env_sdk.as_path()
    );
    let names: Vec<&str> = report["platforms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|platform| platform["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["android-35", "android-34"]);
    let build_tools = report["build_tools"].as_array().unwrap();
    assert_eq!(build_tools.len(), 1);
    assert_eq!(build_tools[0]["version"], "35.0.0");
    assert!(
        build_tools[0]["directory"]
            .as_str()
            .unwrap()
            .contains("android-sdk")
    );

    let doctor = run_isolated_env(&["--json", "--config", config_text, "doctor"], &envs);
    assert_success(&doctor, "doctor with managed SDK fallback");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&doctor)).unwrap();
    assert_eq!(report["success"], true);
    let checks = report["checks"].as_array().unwrap();
    let d8 = checks.iter().find(|item| item["name"] == "d8").unwrap();
    assert_eq!(d8["status"], "ok");
    assert!(
        d8["detail"].as_str().unwrap().contains("android-sdk"),
        "d8 should resolve from the managed SDK fallback: {d8}"
    );
    let platforms_check = checks
        .iter()
        .find(|item| item["name"] == "android-platforms")
        .unwrap();
    let platform_detail = platforms_check["detail"].as_str().unwrap();
    assert!(platform_detail.contains("android-35"), "{platform_detail}");
    assert!(platform_detail.contains("android-34"), "{platform_detail}");
}

#[test]
fn install_dry_run_plans_highest_sable_android_37_by_default() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();

    let config = temp.path().join("empty.toml");
    fs::write(&config, "").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let output = run_isolated_env(
        &["--json", "--config", config_text, "install", "--dry-run"],
        &[("ANDROID2SMALI_HOME", root_text), ("PATH", empty_path_text)],
    );
    assert_success(&output, "install dry-run plans Sable android-37");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    let items = report["items"].as_array().unwrap();
    let platform = items
        .iter()
        .find(|item| item["name"] == "android-platform")
        .unwrap();
    assert_eq!(platform["status"], "would_install");
    assert_eq!(platform["version"], "android-37");
    let detail = platform["detail"].as_str().unwrap();
    assert!(
        detail.contains("Sable Android platform android-37")
            && detail.contains("raw.githubusercontent.com/Sable/android-platforms")
            && detail.contains("android-37/android.jar"),
        "dry-run should report the verified Sable source: {detail}"
    );
    let target = Path::new(platform["path"].as_str().unwrap());
    assert!(
        target.ends_with(
            Path::new("android-sdk")
                .join("platforms")
                .join("android-37")
        ),
        "Sable platform should target the managed SDK layout, got {target:?}"
    );
    assert!(
        !root.exists(),
        "dry run must not create the project tools directory"
    );
}

#[test]
fn install_skips_present_managed_sable_android_37() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();
    seed_managed_tools(&root);
    write_file(
        &root
            .join("tools")
            .join("android-sdk")
            .join("platforms")
            .join("android-37")
            .join("android.jar"),
        b"fake Sable android.jar",
    );
    let config = temp.path().join("empty.toml");
    fs::write(&config, "").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let output = run_isolated_env(
        &["--json", "--config", config_text, "install"],
        &[("ANDROID2SMALI_HOME", root_text), ("PATH", empty_path_text)],
    );
    assert_success(&output, "install skips present managed Sable platform");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 7);
    let platform = items
        .iter()
        .find(|item| item["name"] == "android-platform")
        .unwrap();
    assert_eq!(platform["status"], "present");
    assert_eq!(platform["version"], "android-37");
    assert!(
        Path::new(platform["path"].as_str().unwrap()).ends_with(Path::new("android-37")),
        "{platform}"
    );
}

#[test]
fn install_dry_run_can_still_target_google_android_35_archive() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();
    let config = temp.path().join("platform.toml");
    fs::write(&config, "[android]\nplatform = \"android-35\"\n").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let output = run_isolated_env(
        &["--json", "--config", config_text, "install", "--dry-run"],
        &[("ANDROID2SMALI_HOME", root_text), ("PATH", empty_path_text)],
    );
    assert_success(&output, "install dry-run for pinned android-35 fallback");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    let items = report["items"].as_array().unwrap();
    let platform = items
        .iter()
        .find(|item| item["name"] == "android-platform")
        .unwrap();
    assert_eq!(platform["status"], "would_install");
    assert_eq!(platform["version"], "android-35");
    let detail = platform["detail"].as_str().unwrap();
    assert!(
        detail.contains("Android platform android-35") && detail.contains("dl.google.com"),
        "{detail}"
    );
}

#[test]
fn install_dry_run_never_targets_environment_sdk_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let empty_path = temp.path().join("empty-path");
    fs::create_dir_all(&empty_path).unwrap();

    let env_sdk = temp.path().join("env-sdk");
    let env_platform = env_sdk.join("platforms").join("android-34");
    fs::create_dir_all(&env_platform).unwrap();
    fs::write(env_platform.join("android.jar"), b"fake android.jar").unwrap();

    let config = temp.path().join("empty.toml");
    fs::write(&config, "").unwrap();

    let root_text = root.to_str().unwrap();
    let config_text = config.to_str().unwrap();
    let empty_path_text = empty_path.to_str().unwrap();
    let env_sdk_text = env_sdk.to_str().unwrap();
    let output = run_isolated_env(
        &["--json", "--config", config_text, "install", "--dry-run"],
        &[
            ("ANDROID2SMALI_HOME", root_text),
            ("ANDROID_HOME", env_sdk_text),
            ("PATH", empty_path_text),
        ],
    );
    assert_success(&output, "install dry-run with incomplete environment SDK");
    let report: serde_json::Value = serde_json::from_str(&stdout_text(&output)).unwrap();
    let items = report["items"].as_array().unwrap();
    let platform = items
        .iter()
        .find(|item| item["name"] == "android-platform")
        .unwrap();
    assert_eq!(platform["status"], "present");
    let build_tools = items
        .iter()
        .find(|item| item["name"] == "android-build-tools")
        .unwrap();
    assert_eq!(build_tools["status"], "would_install");
    let target = Path::new(build_tools["path"].as_str().unwrap());
    assert!(
        target.starts_with(&root),
        "managed build-tools must target the project root, got {target:?}"
    );
    assert!(
        !target.starts_with(&env_sdk),
        "installer must not modify the ambient SDK, got {target:?}"
    );
    assert!(
        !root.exists(),
        "dry run must not create project directories"
    );
    assert_eq!(
        fs::read_dir(env_sdk.join("build-tools"))
            .ok()
            .map(|d| d.count()),
        None,
        "dry run must not modify the ambient SDK"
    );
}
