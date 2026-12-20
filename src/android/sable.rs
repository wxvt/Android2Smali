use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::android::platform::Platform;
use crate::core::error::{AppError, AppResult};
use crate::core::paths::vendor_android_platforms_dir;

pub const SABLE_REPOSITORY: &str = "Sable/android-platforms";
pub const SABLE_RAW_BASE: &str =
    "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master";
pub const SABLE_CONTENTS_API_URL: &str =
    "https://api.github.com/repos/Sable/android-platforms/contents?ref=master";

/// A platform release published in the Sable `android-platforms` repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SablePlatformRelease {
    pub name: String,
    pub api_level: u32,
    pub jar_url: String,
}

impl SablePlatformRelease {
    pub fn from_api_level(api_level: u32) -> Self {
        Self {
            name: format!("android-{api_level}"),
            api_level,
            jar_url: jar_url(&format!("android-{api_level}")),
        }
    }
}

/// Raw download URL for the `android.jar` in a Sable platform directory.
pub fn jar_url(version_directory: &str) -> String {
    format!("{SABLE_RAW_BASE}/{version_directory}/android.jar")
}

/// Parses an exact Sable platform directory name such as `android-37`.
pub fn parse_sable_platform_name(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("android-")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn parse_vendor_api_directory(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("API_")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Finds the highest `android-N` version in a single pass over `names`.
pub fn highest_sable_platform_from_names<I, S>(names: I) -> Option<SablePlatformRelease>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut highest: Option<u32> = None;
    for name in names {
        let Some(api_level) = parse_sable_platform_name(name.as_ref()) else {
            continue;
        };
        if highest.is_none_or(|current| api_level > current) {
            highest = Some(api_level);
        }
    }
    highest.map(SablePlatformRelease::from_api_level)
}

/// Enumerates platform versions from the Sable repository in one GitHub API request.
///
/// Prefer local vendor scanning or pinned artifact metadata when an offline,
/// zero-network answer is acceptable; this function is for checking whether a
/// newer upstream platform directory exists.
pub fn highest_remote_platform() -> AppResult<SablePlatformRelease> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .user_agent(&format!("Android2Smali/{}", env!("CARGO_PKG_VERSION")))
        .build();
    let response = agent
        .get(SABLE_CONTENTS_API_URL)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| {
            AppError::install(format!(
                "failed to enumerate {SABLE_REPOSITORY} releases from {SABLE_CONTENTS_API_URL}: {err}"
            ))
        })?;
    let body = response.into_string().map_err(|err| {
        AppError::install(format!(
            "failed to read {SABLE_REPOSITORY} release enumeration response: {err}"
        ))
    })?;
    highest_remote_from_json(&body)
}

/// Parses a GitHub contents API response and returns the highest `android-N` directory.
pub fn highest_remote_from_json(body: &str) -> AppResult<SablePlatformRelease> {
    let entries: serde_json::Value = serde_json::from_str(body).map_err(|err| {
        AppError::install(format!(
            "invalid GitHub contents response while enumerating {SABLE_REPOSITORY}: {err}"
        ))
    })?;
    let array = entries.as_array().ok_or_else(|| {
        AppError::install(format!(
            "unexpected GitHub contents response while enumerating {SABLE_REPOSITORY}: expected an array"
        ))
    })?;
    let names = array
        .iter()
        .filter(|entry| entry.get("type").and_then(|value| value.as_str()) == Some("dir"))
        .filter_map(|entry| entry.get("name").and_then(|value| value.as_str()));
    highest_sable_platform_from_names(names).ok_or_else(|| {
        AppError::install(format!(
            "{SABLE_REPOSITORY} did not report any `android-N` platform directories"
        ))
    })
}

/// Scans the project-local `vendor/AndroidSDKPlatforms/API_N/android.jar` layout.
pub fn list_vendor_platforms(root: &Path) -> Vec<Platform> {
    let dir = vendor_android_platforms_dir(root);
    let mut platforms = Vec::new();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(_) => return platforms,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(api_level) = parse_vendor_api_directory(name) else {
            continue;
        };
        let android_jar = path.join("android.jar");
        if !android_jar.is_file() {
            continue;
        }
        platforms.push(Platform {
            name: format!("android-{api_level}"),
            api_level,
            directory: path,
            android_jar,
        });
    }
    platforms.sort_by(|a, b| {
        b.api_level
            .cmp(&a.api_level)
            .then_with(|| a.name.cmp(&b.name))
    });
    platforms
}

/// Returns the highest vendored Android platform in one directory pass without sorting.
pub fn highest_vendor_platform(root: &Path) -> Option<Platform> {
    let dir = vendor_android_platforms_dir(root);
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut best: Option<Platform> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(api_level) = parse_vendor_api_directory(name) else {
            continue;
        };
        let android_jar = path.join("android.jar");
        if !android_jar.is_file() {
            continue;
        }
        if best
            .as_ref()
            .is_some_and(|current| current.api_level >= api_level)
        {
            continue;
        }
        best = Some(Platform {
            name: format!("android-{api_level}"),
            api_level,
            directory: path,
            android_jar,
        });
    }
    best
}

/// Resolves a specific vendored platform by name (`android-37`) or API level (`37`).
pub fn resolve_vendor_platform(root: &Path, requested: &str) -> Option<Platform> {
    let requested_api = requested
        .strip_prefix("android-")
        .unwrap_or(requested)
        .parse::<u32>()
        .ok()?;
    list_vendor_platforms(root)
        .into_iter()
        .find(|platform| platform.api_level == requested_api && platform.android_jar.is_file())
}

#[cfg(test)]
mod tests {
    use super::{
        highest_remote_from_json, highest_sable_platform_from_names, highest_vendor_platform,
        jar_url, parse_sable_platform_name, resolve_vendor_platform,
    };
    use std::fs;
    use std::path::Path;

    #[test]
    fn picks_highest_sable_version_in_one_pass() {
        let names = [
            "android-35",
            "android-9",
            "system",
            "android-37",
            "android-100",
            "android-37-beta",
            "android-",
        ];
        let highest = highest_sable_platform_from_names(names).unwrap();
        assert_eq!(highest.name, "android-100");
        assert_eq!(highest.api_level, 100);
        assert_eq!(
            highest.jar_url,
            "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-100/android.jar"
        );
        assert_eq!(parse_sable_platform_name("android-37"), Some(37));
        assert_eq!(parse_sable_platform_name("API_37"), None);
        assert_eq!(
            jar_url("android-37"),
            "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar"
        );
    }

    #[test]
    fn parses_highest_remote_from_github_contents_json() {
        let body = r#"[
            {"name":"README","type":"file"},
            {"name":"android-9","type":"dir"},
            {"name":"android-37","type":"dir"},
            {"name":"android-100","type":"file"},
            {"name":"system","type":"dir"}
        ]"#;
        let highest = highest_remote_from_json(body).unwrap();
        assert_eq!(highest.name, "android-37");
        assert_eq!(highest.api_level, 37);
    }

    #[test]
    fn scans_vendor_api_directories_without_sorting() {
        let temp = tempfile::tempdir().unwrap();
        for api in [34, 37, 36] {
            let dir = temp
                .path()
                .join("vendor")
                .join("AndroidSDKPlatforms")
                .join(format!("API_{api}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("android.jar"), b"jar").unwrap();
        }
        let root = temp.path();
        let highest = highest_vendor_platform(root).unwrap();
        assert_eq!(highest.name, "android-37");
        assert_eq!(highest.api_level, 37);
        assert_eq!(
            highest.android_jar,
            root.join("vendor")
                .join("AndroidSDKPlatforms")
                .join("API_37")
                .join("android.jar")
        );
        assert_eq!(
            resolve_vendor_platform(root, "android-36")
                .unwrap()
                .api_level,
            36
        );
        assert_eq!(
            resolve_vendor_platform(root, "37").unwrap().name,
            "android-37"
        );
        assert!(resolve_vendor_platform(root, "android-99").is_none());
        assert!(resolve_vendor_platform(Path::new("/missing/root"), "37").is_none());
    }
}
