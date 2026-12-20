use std::path::{Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::core::paths::{managed_android_sdk_dir, project_root};

pub const SDK_GUIDANCE: &str = "Run `Android2Smali install` to install a verified Android SDK with platform and Build Tools under this project, or install the Android SDK Command-line Tools yourself, add at least one platform and Build Tools version, and set ANDROID_HOME or ANDROID_SDK_ROOT, or configure [android].sdk.";

/// Location of an installed Android SDK.
///
/// The primary root is the configured/ambient SDK. Project-local managed
/// components under `tools/android-sdk` are also searched as a fallback so
/// tools installed by `Android2Smali install` are picked up without changing
/// environment variables.
#[derive(Debug, Clone)]
pub struct AndroidSdk {
    root: PathBuf,
    roots: Vec<PathBuf>,
}

impl AndroidSdk {
    pub fn discover(configured: Option<&Path>) -> AppResult<Self> {
        let candidate = if let Some(path) = configured {
            Some(path.to_path_buf())
        } else if let Some(value) =
            env_non_empty("ANDROID_HOME").or_else(|| env_non_empty("ANDROID_SDK_ROOT"))
        {
            Some(PathBuf::from(value))
        } else {
            let managed = managed_android_sdk_dir(&project_root());
            if managed.join("platforms").is_dir() || managed.join("build-tools").is_dir() {
                Some(managed)
            } else {
                None
            }
        };

        let root = candidate.ok_or_else(|| AppError::SdkNotFound {
            reason:
                "no SDK path was configured, neither ANDROID_HOME nor ANDROID_SDK_ROOT is set, and no managed SDK was installed under the project root"
                    .to_string(),
            guidance: SDK_GUIDANCE.to_string(),
        })?;

        if !root.is_dir() {
            return Err(AppError::SdkNotFound {
                reason: format!("`{}` is not a directory", root.display()),
                guidance: SDK_GUIDANCE.to_string(),
            });
        }

        let has_platforms = root.join("platforms").is_dir();
        let has_build_tools = root.join("build-tools").is_dir();
        if !has_platforms && !has_build_tools {
            return Err(AppError::SdkNotFound {
                reason: format!(
                    "`{}` does not look like an Android SDK (missing `platforms/` and `build-tools/`)",
                    root.display()
                ),
                guidance: SDK_GUIDANCE.to_string(),
            });
        }

        Ok(Self::with_managed_fallback(root))
    }

    /// Opens an existing directory as an SDK root without requiring platforms or Build Tools yet.
    pub fn open(root: PathBuf) -> AppResult<Self> {
        if !root.is_dir() {
            return Err(AppError::SdkNotFound {
                reason: format!("`{}` is not a directory", root.display()),
                guidance: SDK_GUIDANCE.to_string(),
            });
        }
        Ok(Self {
            roots: vec![root.clone()],
            root,
        })
    }

    /// Opens an SDK root and also searches the project-local managed SDK for missing components.
    pub fn open_with_managed(root: PathBuf) -> AppResult<Self> {
        if !root.is_dir() {
            return Err(AppError::SdkNotFound {
                reason: format!("`{}` is not a directory", root.display()),
                guidance: SDK_GUIDANCE.to_string(),
            });
        }
        Ok(Self::with_managed_fallback(root))
    }

    fn with_managed_fallback(root: PathBuf) -> Self {
        let mut roots = vec![root.clone()];
        let managed = managed_android_sdk_dir(&project_root());
        if managed.is_dir() && !same_path(&managed, &root) {
            roots.push(managed);
        }
        Self { root, roots }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Roots searched for platforms and Build Tools, with the primary root first.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub fn platforms_dir(&self) -> PathBuf {
        self.root.join("platforms")
    }

    pub fn build_tools_dir(&self) -> PathBuf {
        self.root.join("build-tools")
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}
