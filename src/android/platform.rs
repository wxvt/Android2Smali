use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;

use serde::Serialize;

use crate::android::sdk::AndroidSdk;
use crate::core::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize)]
pub struct Platform {
    pub name: String,
    pub api_level: u32,
    pub directory: PathBuf,
    pub android_jar: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct BuildTools {
    pub version: String,
    pub directory: PathBuf,
}

impl AndroidSdk {
    pub fn list_platforms(&self) -> AppResult<Vec<Platform>> {
        let mut platforms = Vec::new();
        let mut seen = HashSet::new();
        for root in self.roots() {
            let dir = root.join("platforms");
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(AppError::io(&dir, err)),
            };
            for entry in entries {
                let entry = entry.map_err(|err| AppError::io(&dir, err))?;
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let Some(api_level) = parse_platform_api(name) else {
                    continue;
                };
                if !seen.insert(name.to_string()) {
                    continue;
                }
                platforms.push(Platform {
                    name: name.to_string(),
                    api_level,
                    android_jar: path.join("android.jar"),
                    directory: path,
                });
            }
        }
        platforms.sort_by(|a, b| {
            b.api_level
                .cmp(&a.api_level)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(platforms)
    }

    pub fn resolve_platform(&self, requested: &str) -> AppResult<Platform> {
        let platforms = self.list_platforms()?;
        let available = if platforms.is_empty() {
            "(none)".to_string()
        } else {
            platforms
                .iter()
                .map(|platform| platform.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };

        let mut found = platforms
            .iter()
            .find(|platform| platform.name == requested)
            .cloned();
        if found.is_none()
            && let Ok(api_level) = requested.parse::<u32>()
        {
            found = platforms
                .iter()
                .find(|platform| platform.api_level == api_level)
                .cloned();
        }

        let platform = found.ok_or_else(|| AppError::PlatformNotFound {
            requested: requested.to_string(),
            available,
        })?;

        if !platform.android_jar.is_file() {
            return Err(AppError::MissingDependency {
                tool: "android.jar".to_string(),
                reason: format!(
                    "platform `{}` is missing `{}`",
                    platform.name,
                    platform.android_jar.display()
                ),
                guidance: format!(
                    "Reinstall the platform, for example: sdkmanager \"platforms;{}\"",
                    platform.name
                ),
            });
        }
        Ok(platform)
    }

    pub fn latest_platform(&self) -> AppResult<Platform> {
        let platforms = self.list_platforms()?;
        match platforms.into_iter().next() {
            Some(platform) => {
                if !platform.android_jar.is_file() {
                    return Err(AppError::MissingDependency {
                        tool: "android.jar".to_string(),
                        reason: format!(
                            "platform `{}` is missing `{}`",
                            platform.name,
                            platform.android_jar.display()
                        ),
                        guidance: format!(
                            "Reinstall the platform, for example: sdkmanager \"platforms;{}\"",
                            platform.name
                        ),
                    });
                }
                Ok(platform)
            }
            None => Err(AppError::PlatformNotFound {
                requested: "latest".to_string(),
                available: "(none)".to_string(),
            }),
        }
    }

    pub fn list_build_tools(&self) -> AppResult<Vec<BuildTools>> {
        let mut tools = Vec::new();
        let mut seen = HashSet::new();
        for root in self.roots() {
            let dir = root.join("build-tools");
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(AppError::io(&dir, err)),
            };
            for entry in entries {
                let entry = entry.map_err(|err| AppError::io(&dir, err))?;
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let Some(version) = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_string)
                else {
                    continue;
                };
                if !seen.insert(version.clone()) {
                    continue;
                }
                tools.push(BuildTools {
                    version,
                    directory: path,
                });
            }
        }
        tools.sort_by(|a, b| compare_versions(&b.version, &a.version));
        Ok(tools)
    }

    pub fn resolve_build_tools(&self, requested: Option<&str>) -> AppResult<BuildTools> {
        let tools = self.list_build_tools()?;
        if let Some(requested) = requested {
            return tools
                .into_iter()
                .find(|tool| tool.version == requested)
                .ok_or_else(|| AppError::MissingDependency {
                    tool: "build-tools".to_string(),
                    reason: format!(
                        "build-tools version `{requested}` is not installed in `{}`",
                        self.build_tools_dir().display()
                    ),
                    guidance: format!("Install it with: sdkmanager \"build-tools;{requested}\""),
                });
        }
        tools
            .into_iter()
            .next()
            .ok_or_else(|| AppError::MissingDependency {
                tool: "build-tools".to_string(),
                reason: format!(
                    "no build-tools versions were found in `{}`",
                    self.build_tools_dir().display()
                ),
                guidance: "Install one with: sdkmanager \"build-tools;35.0.0\"".to_string(),
            })
    }
}

fn parse_platform_api(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("android-")?;
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

fn compare_versions(a: &str, b: &str) -> Ordering {
    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();
    let max_len = a_parts.len().max(b_parts.len());
    for index in 0..max_len {
        let a_part = a_parts.get(index).copied().unwrap_or("0");
        let b_part = b_parts.get(index).copied().unwrap_or("0");
        let ordering = match (a_part.parse::<u64>(), b_part.parse::<u64>()) {
            (Ok(a_num), Ok(b_num)) => a_num.cmp(&b_num),
            _ => a_part.cmp(b_part),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}
