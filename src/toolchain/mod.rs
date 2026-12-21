pub mod apktool;
pub mod baksmali;
pub mod d8;
pub mod java;
pub mod kotlin;
pub mod process;
pub mod smali;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::core::config::Config;
use crate::core::error::{AppError, AppResult};
use crate::core::paths::{
    managed_apktool_jar, managed_baksmali_jar, managed_jdk_dir, managed_kotlin_dir,
    managed_smali_jar, project_root, tools_dir, vendor_kotlin_dir,
};

pub const JAVA_HINT: &str = "Install a JDK and ensure `java` is on PATH or set JAVA_HOME, configure [tools].java / A2S_JAVA, or run `Android2Smali install`.";
pub const JAVAC_HINT: &str = "Install a JDK and ensure `javac` is on PATH or set JAVA_HOME, configure [tools].javac / A2S_JAVAC, or run `Android2Smali install`.";
pub const KOTLINC_HINT: &str = "Install the Kotlin command-line compiler and ensure `kotlinc` is on PATH or set KOTLIN_HOME, configure [tools].kotlinc / A2S_KOTLINC, or run `Android2Smali install`.";
pub const KOTLIN_STDLIB_HINT: &str = "Install a full Kotlin distribution (including lib/kotlin-stdlib.jar), configure [tools].kotlin_stdlib / A2S_KOTLIN_STDLIB, or run `Android2Smali install`. Set [build].include_kotlin_stdlib = false to omit it.";
pub const BAKSMALI_HINT: &str = "Install baksmali, configure its executable or JAR path via [tools].baksmali or A2S_BAKSMALI, or run `Android2Smali install`.";
pub const SMALI_HINT: &str = "Install smali, configure its executable or JAR path via [tools].smali or A2S_SMALI, or run `Android2Smali install`.";
pub const APKTOOL_HINT: &str = "Install Apktool, configure its executable or JAR path via [tools].apktool or A2S_APKTOOL, or run `Android2Smali install`.";
pub const D8_HINT: &str = "Install Android SDK Build Tools (which provide D8), configure [tools].d8 / A2S_D8, or run `Android2Smali install`.";

/// A resolved tool, either a native executable/script or a Java JAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolForm {
    Executable(PathBuf),
    Jar(PathBuf),
}

impl ToolForm {
    pub fn path(&self) -> &Path {
        match self {
            ToolForm::Executable(path) | ToolForm::Jar(path) => path,
        }
    }

    pub fn is_jar(&self) -> bool {
        matches!(self, ToolForm::Jar(_))
    }
}

/// Finds an executable or script in `dir`, honoring Windows executable extensions.
pub fn find_executable_in(dir: &Path, name: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    #[cfg(windows)]
    {
        for suffix in ["exe", "bat", "cmd", "com"] {
            let candidate = dir.join(format!("{name}.{suffix}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let candidate = dir.join(name);
    candidate.is_file().then_some(candidate)
}

/// Resolves a command name through PATH or validates an explicit executable path.
pub fn resolve_program(value: &str, tool: &str, hint: &str) -> AppResult<PathBuf> {
    let candidate = PathBuf::from(value);
    let looks_like_path = value.contains('/')
        || value.contains('\\')
        || value.starts_with('.')
        || candidate.is_absolute();

    if looks_like_path {
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(AppError::ToolNotFound {
            tool: tool.to_string(),
            guidance: format!(
                "Configured path `{}` does not exist or is not a file. {hint}",
                candidate.display()
            ),
        });
    }

    match which::which(&candidate) {
        Ok(path) => Ok(path),
        Err(_) => Err(AppError::ToolNotFound {
            tool: tool.to_string(),
            guidance: hint.to_string(),
        }),
    }
}

/// Resolves a tool that may be either an executable/script or a `.jar` file.
pub fn resolve_tool(value: &str, tool: &str, hint: &str) -> AppResult<ToolForm> {
    if value.to_ascii_lowercase().ends_with(".jar") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(ToolForm::Jar(path));
        }
        return Err(AppError::ToolNotFound {
            tool: tool.to_string(),
            guidance: format!("Configured JAR `{}` does not exist. {hint}", path.display()),
        });
    }
    resolve_program(value, tool, hint).map(ToolForm::Executable)
}

/// Builds the concrete executable and argument list for a resolved tool.
///
/// `jar_entry` selects `-cp <jar> <entry>` instead of `-jar <jar>`.
pub fn invocation(
    form: &ToolForm,
    java: Option<&Path>,
    tool: &str,
    args: Vec<OsString>,
    jar_entry: Option<&str>,
) -> AppResult<(PathBuf, Vec<OsString>)> {
    match form {
        ToolForm::Executable(path) => Ok((path.clone(), args)),
        ToolForm::Jar(jar) => {
            let java = java.ok_or_else(|| AppError::ToolNotFound {
                tool: "java".to_string(),
                guidance: format!("Running `{tool}` as a JAR requires a Java runtime. {JAVA_HINT}"),
            })?;
            let mut full = Vec::new();
            if let Some(entry) = jar_entry {
                full.push(OsString::from("-cp"));
                full.push(jar.as_os_str().to_os_string());
                full.push(OsString::from(entry));
            } else {
                full.push(OsString::from("-jar"));
                full.push(jar.as_os_str().to_os_string());
            }
            full.extend(args);
            Ok((java.to_path_buf(), full))
        }
    }
}

pub fn join_classpath(paths: &[PathBuf], context: &str) -> AppResult<OsString> {
    std::env::join_paths(paths).map_err(|err| {
        AppError::InvalidArguments(format!("{context}: unable to build classpath: {err}"))
    })
}

pub fn resolve_java(config: &Config) -> AppResult<PathBuf> {
    if let Some(value) = config.tools.java.as_deref() {
        return resolve_program(value, "java", JAVA_HINT);
    }
    if let Some(path) = env_jdk_tool("java") {
        return Ok(path);
    }
    let root = project_root();
    if let Some(path) = find_executable_in(&managed_jdk_dir(&root).join("bin"), "java") {
        return Ok(path);
    }
    resolve_program("java", "java", JAVA_HINT)
}

pub fn resolve_javac(config: &Config) -> AppResult<PathBuf> {
    if let Some(value) = config.tools.javac.as_deref() {
        return resolve_program(value, "javac", JAVAC_HINT);
    }
    if let Some(path) = env_jdk_tool("javac") {
        return Ok(path);
    }
    let root = project_root();
    if let Some(path) = find_executable_in(&managed_jdk_dir(&root).join("bin"), "javac") {
        return Ok(path);
    }
    resolve_program("javac", "javac", JAVAC_HINT)
}

pub fn resolve_kotlinc(config: &Config) -> AppResult<PathBuf> {
    if let Some(value) = config.tools.kotlinc.as_deref() {
        if value.to_ascii_lowercase().ends_with(".jar") {
            return Err(AppError::InvalidTool {
                tool: "kotlinc".to_string(),
                path: PathBuf::from(value),
                reason: "kotlinc must be a launcher executable or script, not a JAR".to_string(),
            });
        }
        return resolve_program(value, "kotlinc", KOTLINC_HINT);
    }
    if let Ok(home) = std::env::var("KOTLIN_HOME")
        && !home.trim().is_empty()
    {
        let home = PathBuf::from(home);
        if let Some(path) = find_executable_in(&home.join("bin"), "kotlinc") {
            let stdlib = home.join("lib").join("kotlin-stdlib.jar").is_file();
            if !config.build.include_kotlin_stdlib || stdlib {
                return Ok(path);
            }
        }
    }
    let root = project_root();
    let local_bins = [
        managed_kotlin_dir(&root).join("bin"),
        vendor_kotlin_dir(&root).join("bin"),
    ];
    for bin in local_bins {
        if let Some(path) = find_executable_in(&bin, "kotlinc") {
            return Ok(path);
        }
    }
    resolve_program("kotlinc", "kotlinc", KOTLINC_HINT)
}

/// Resolves the Java executable that launcher scripts (`kotlinc`, `d8.bat`)
/// select from `JAVA_HOME` or `PATH`, independently of `[tools].java`.
pub fn resolve_launcher_java() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("JAVA_HOME")
        && !home.trim().is_empty()
        && let Some(path) = find_executable_in(&Path::new(home.trim()).join("bin"), "java")
    {
        return Some(path);
    }
    which::which("java").ok()
}

/// Resolves a JDK tool from `JAVA_HOME` only when that home contains both java and javac.
fn env_jdk_tool(name: &str) -> Option<PathBuf> {
    let home = std::env::var("JAVA_HOME")
        .ok()
        .filter(|value| !value.trim().is_empty())?;
    let bin = PathBuf::from(home).join("bin");
    find_executable_in(&bin, "java")?;
    find_executable_in(&bin, "javac")?;
    find_executable_in(&bin, name)
}

pub fn resolve_kotlin_stdlib(config: &Config, kotlinc: &Path) -> AppResult<PathBuf> {
    if let Some(configured) = config.tools.kotlin_stdlib.as_deref() {
        let path = PathBuf::from(configured);
        if path.is_file() {
            return Ok(path);
        }
        return Err(AppError::ToolNotFound {
            tool: "kotlin-stdlib".to_string(),
            guidance: format!(
                "Configured Kotlin standard library `{}` was not found. {KOTLIN_STDLIB_HINT}",
                path.display()
            ),
        });
    }

    let mut candidates = Vec::new();
    if let Ok(kotlin_home) = std::env::var("KOTLIN_HOME")
        && !kotlin_home.trim().is_empty()
    {
        candidates.push(
            PathBuf::from(kotlin_home)
                .join("lib")
                .join("kotlin-stdlib.jar"),
        );
    }

    let mut kotlinc_paths = vec![kotlinc.to_path_buf()];
    if let Ok(canonical) = kotlinc.canonicalize()
        && canonical != kotlinc
    {
        kotlinc_paths.push(canonical);
    }
    for kotlinc_path in kotlinc_paths {
        if let Some(bin_dir) = kotlinc_path.parent() {
            if let Some(home) = bin_dir.parent() {
                candidates.push(home.join("lib").join("kotlin-stdlib.jar"));
            }
            candidates.push(bin_dir.join("lib").join("kotlin-stdlib.jar"));
            candidates.push(bin_dir.join("kotlin-stdlib.jar"));
        }
    }
    let root = project_root();
    candidates.push(
        managed_kotlin_dir(&root)
            .join("lib")
            .join("kotlin-stdlib.jar"),
    );
    candidates.push(
        vendor_kotlin_dir(&root)
            .join("lib")
            .join("kotlin-stdlib.jar"),
    );

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    Err(AppError::MissingDependency {
        tool: "kotlin-stdlib".to_string(),
        reason: format!(
            "could not locate kotlin-stdlib.jar relative to `{}`",
            kotlinc.display()
        ),
        guidance: KOTLIN_STDLIB_HINT.to_string(),
    })
}

pub fn resolve_baksmali(config: &Config) -> AppResult<ToolForm> {
    if let Some(value) = config.tools.baksmali.as_deref() {
        return resolve_tool(value, "baksmali", BAKSMALI_HINT);
    }
    let root = project_root();
    let candidates = [
        managed_baksmali_jar(&root),
        tools_dir(&root).join("baksmali.jar"),
        tools_dir(&root)
            .join("baksmali")
            .join("baksmali-3.0.10-fat.jar"),
    ];
    resolve_first_jar_or_path(&candidates, "baksmali", BAKSMALI_HINT)
}

pub fn resolve_smali(config: &Config) -> AppResult<ToolForm> {
    if let Some(value) = config.tools.smali.as_deref() {
        return resolve_tool(value, "smali", SMALI_HINT);
    }
    let root = project_root();
    let candidates = [
        managed_smali_jar(&root),
        tools_dir(&root).join("smali.jar"),
        tools_dir(&root).join("smali").join("smali-3.0.10-fat.jar"),
    ];
    resolve_first_jar_or_path(&candidates, "smali", SMALI_HINT)
}

pub fn resolve_apktool(config: &Config) -> AppResult<ToolForm> {
    if let Some(value) = config.tools.apktool.as_deref() {
        return resolve_tool(value, "apktool", APKTOOL_HINT);
    }
    let root = project_root();
    let candidates = [
        managed_apktool_jar(&root),
        tools_dir(&root).join("apktool.jar"),
        tools_dir(&root).join("apktool").join("apktool_3.0.3.jar"),
    ];
    resolve_first_jar_or_path(&candidates, "apktool", APKTOOL_HINT)
}

fn resolve_first_jar_or_path(
    jar_candidates: &[PathBuf],
    tool: &str,
    hint: &str,
) -> AppResult<ToolForm> {
    for candidate in jar_candidates {
        if candidate.is_file() {
            return Ok(ToolForm::Jar(candidate.clone()));
        }
    }
    resolve_tool(tool, tool, hint)
}

pub fn jvm_target_for_release(release: u32) -> String {
    if release <= 8 {
        "1.8".to_string()
    } else {
        release.to_string()
    }
}
