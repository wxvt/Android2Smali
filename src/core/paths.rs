use std::path::{Path, PathBuf};

/// Overrides the project root used for managed tool installation and discovery.
pub const ENV_HOME: &str = "ANDROID2SMALI_HOME";

pub const MANAGED_KOTLIN_VERSION: &str = "2.5.0";
pub const MANAGED_TEMURIN_VERSION: &str = "21.0.13.1+2";
pub const MANAGED_BAKSMALI_VERSION: &str = "3.0.10";
pub const MANAGED_SMALI_VERSION: &str = "3.0.10";
pub const MANAGED_APKTOOL_VERSION: &str = "3.0.3";
pub const MANAGED_ANDROID_PLATFORM: &str = "android-35";
pub const MANAGED_SABLE_ANDROID_PLATFORM: &str = "android-37";
pub const MANAGED_ANDROID_BUILD_TOOLS: &str = "35.0.0";

/// Discovers the Android2Smali project root used for project-local managed tools.
///
/// Resolution order:
/// 1. `ANDROID2SMALI_HOME` environment variable.
/// 2. The current working directory when it looks like an Android2Smali checkout.
/// 3. The nearest ancestor of the running executable that looks like an Android2Smali checkout.
/// 4. The current working directory.
pub fn project_root() -> PathBuf {
    if let Ok(value) = std::env::var(ENV_HOME)
        && !value.trim().is_empty()
    {
        return PathBuf::from(value);
    }
    if let Ok(cwd) = std::env::current_dir()
        && looks_like_project_root(&cwd)
    {
        return cwd;
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            if looks_like_project_root(ancestor) {
                return ancestor.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn looks_like_project_root(dir: &Path) -> bool {
    if dir.join("android2smali.toml").is_file()
        || dir.join("vendor").join("kotlin").is_dir()
        || dir.join("src").join("core").join("paths.rs").is_file()
    {
        return true;
    }
    std::fs::read_to_string(dir.join("Cargo.toml")).is_ok_and(|text| {
        text.lines()
            .any(|line| line.trim().replace(' ', "") == "name=\"android2smali\"")
    })
}

/// Project-local tools directory (`<root>/tools`).
pub fn tools_dir(root: &Path) -> PathBuf {
    root.join("tools")
}

/// Project-local managed JDK directory (`<root>/tools/jdk`).
pub fn managed_jdk_dir(root: &Path) -> PathBuf {
    tools_dir(root).join("jdk")
}

/// Project-local managed Kotlin directory (`<root>/tools/kotlin`).
pub fn managed_kotlin_dir(root: &Path) -> PathBuf {
    tools_dir(root).join("kotlin")
}

/// Project-local managed Android SDK root (`<root>/tools/android-sdk`).
pub fn managed_android_sdk_dir(root: &Path) -> PathBuf {
    tools_dir(root).join("android-sdk")
}

/// Project-local managed Android platform directory.
pub fn managed_android_platform_dir(root: &Path) -> PathBuf {
    managed_android_platform_dir_for(root, MANAGED_ANDROID_PLATFORM)
}

/// Project-local managed Android platform directory for a specific platform name.
pub fn managed_android_platform_dir_for(root: &Path, platform: &str) -> PathBuf {
    managed_android_sdk_dir(root)
        .join("platforms")
        .join(platform)
}

/// Returns true when a platform name is safe to use as a single path component.
pub fn is_safe_platform_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// Project-local vendored tools/API directory (`<root>/vendor`).
pub fn vendor_dir(root: &Path) -> PathBuf {
    root.join("vendor")
}

/// Project-local vendored Android platform JARs (`<root>/vendor/AndroidSDKPlatforms/API_N`).
pub fn vendor_android_platforms_dir(root: &Path) -> PathBuf {
    vendor_dir(root).join("AndroidSDKPlatforms")
}

/// Project-local vendored Kotlin compiler (`<root>/vendor/kotlin/kotlinc`).
pub fn vendor_kotlin_dir(root: &Path) -> PathBuf {
    vendor_dir(root).join("kotlin").join("kotlinc")
}

/// Project-local managed Android Build Tools directory.
pub fn managed_android_build_tools_dir(root: &Path) -> PathBuf {
    managed_android_sdk_dir(root)
        .join("build-tools")
        .join(MANAGED_ANDROID_BUILD_TOOLS)
}

/// Project-local managed Baksmali fat JAR.
pub fn managed_baksmali_jar(root: &Path) -> PathBuf {
    tools_dir(root).join(format!("baksmali-{MANAGED_BAKSMALI_VERSION}-fat.jar"))
}

/// Project-local managed Smali fat JAR.
pub fn managed_smali_jar(root: &Path) -> PathBuf {
    tools_dir(root).join(format!("smali-{MANAGED_SMALI_VERSION}-fat.jar"))
}

/// Project-local managed Apktool JAR.
pub fn managed_apktool_jar(root: &Path) -> PathBuf {
    tools_dir(root).join(format!("apktool_{MANAGED_APKTOOL_VERSION}.jar"))
}

/// Returns true when `path` is located inside `ancestor`, using canonical paths when possible.
pub fn is_within(path: &Path, ancestor: &Path) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let ancestor = ancestor
        .canonicalize()
        .unwrap_or_else(|_| ancestor.to_path_buf());
    path.starts_with(ancestor)
}
