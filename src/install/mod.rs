mod archive;
mod artifacts;
mod download;

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::android::sable::{highest_vendor_platform, parse_sable_platform_name};
use crate::android::sdk::AndroidSdk;
use crate::core::config::Config;
use crate::core::error::{AppError, AppResult};
use crate::core::paths::{
    MANAGED_ANDROID_BUILD_TOOLS, MANAGED_KOTLIN_VERSION, is_safe_platform_name,
    managed_android_build_tools_dir, managed_android_platform_dir_for, managed_android_sdk_dir,
    managed_apktool_jar, managed_baksmali_jar, managed_jdk_dir, managed_kotlin_dir,
    managed_smali_jar, project_root,
};
use crate::install::artifacts::{ArchiveFormat, Artifact};
use crate::toolchain::d8::{find_d8_in_dir, resolve_d8};
use crate::toolchain::{
    ToolForm, find_executable_in, resolve_apktool, resolve_baksmali, resolve_java, resolve_javac,
    resolve_kotlin_stdlib, resolve_kotlinc, resolve_smali,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct InstallOptions {
    /// Report what would be installed without downloading or changing files.
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallItem {
    pub name: String,
    pub status: String,
    pub detail: String,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct InstallReport {
    pub success: bool,
    pub project_root: PathBuf,
    pub dry_run: bool,
    pub items: Vec<InstallItem>,
}

/// Checks each required external tool and installs missing ones into the project `tools/` tree.
pub fn install(config: &Config, options: InstallOptions) -> AppResult<InstallReport> {
    let root = project_root();
    tracing::info!("Android2Smali install (project root `{}`)", root.display());
    tracing::debug!(tools = %crate::core::paths::tools_dir(&root).display(), dry_run = options.dry_run, "resolved managed tool root");

    let mut items = Vec::new();
    install_jdk(config, &root, options, &mut items)?;
    install_kotlin(config, &root, options, &mut items)?;
    install_android(config, &root, options, &mut items)?;
    install_baksmali(config, &root, options, &mut items)?;
    install_smali(config, &root, options, &mut items)?;
    install_apktool(config, &root, options, &mut items)?;

    let installed = items
        .iter()
        .filter(|item| item.status == "installed")
        .count();
    let would_install = items
        .iter()
        .filter(|item| item.status == "would_install")
        .count();
    if options.dry_run {
        tracing::info!(
            "Install check complete (dry run): {} tool(s) would be installed, {} already available",
            would_install,
            items.len() - would_install
        );
    } else {
        tracing::info!(
            "Install complete: {} tool(s) installed, {} already available",
            installed,
            items.len() - installed
        );
    }

    Ok(InstallReport {
        success: true,
        project_root: root,
        dry_run: options.dry_run,
        items,
    })
}

fn install_jdk(
    config: &Config,
    root: &Path,
    options: InstallOptions,
    items: &mut Vec<InstallItem>,
) -> AppResult<()> {
    if let Some((java, javac)) = check_jdk(config)? {
        items.push(InstallItem {
            name: "java".to_string(),
            status: "present".to_string(),
            detail: format!("java: {}; javac: {}", java.display(), javac.display()),
            path: Some(java),
            version: None,
        });
        return Ok(());
    }

    let dest = managed_jdk_dir(root);
    if options.dry_run {
        items.push(would_install(
            "java",
            format!("Temurin JDK 21 (java + javac) into `{}`", dest.display()),
            dest,
            Some("21".to_string()),
        ));
        return Ok(());
    }

    tracing::info!("Installing Temurin JDK 21 into `{}`", dest.display());
    let artifact = artifacts::jdk()?;
    install_archive(&artifact, &dest, validate_jdk)?;
    let (java, javac) = check_jdk(config)?.ok_or_else(|| {
        AppError::install(format!(
            "JDK archive was installed into `{}` but java/javac could not be resolved afterward",
            dest.display()
        ))
    })?;
    items.push(InstallItem {
        name: "java".to_string(),
        status: "installed".to_string(),
        detail: format!(
            "installed Temurin JDK {} at `{}` (java: {}; javac: {})",
            artifact.version,
            dest.display(),
            java.display(),
            javac.display()
        ),
        path: Some(dest),
        version: Some(artifact.version.to_string()),
    });
    Ok(())
}

fn check_jdk(config: &Config) -> AppResult<Option<(PathBuf, PathBuf)>> {
    if config.tools.java.is_some() {
        resolve_java(config)?;
    }
    if config.tools.javac.is_some() {
        resolve_javac(config)?;
    }
    match (resolve_java(config), resolve_javac(config)) {
        (Ok(java), Ok(javac)) => Ok(Some((java, javac))),
        _ => Ok(None),
    }
}

fn install_kotlin(
    config: &Config,
    root: &Path,
    options: InstallOptions,
    items: &mut Vec<InstallItem>,
) -> AppResult<()> {
    if let Some((kotlinc, stdlib)) = check_kotlin(config)? {
        let detail = match stdlib {
            Some(stdlib) => format!(
                "kotlinc: {}; kotlin-stdlib: {}",
                kotlinc.display(),
                stdlib.display()
            ),
            None => format!(
                "kotlinc: {}; kotlin-stdlib: omitted by configuration",
                kotlinc.display()
            ),
        };
        items.push(InstallItem {
            name: "kotlinc".to_string(),
            status: "present".to_string(),
            detail,
            path: Some(kotlinc),
            version: None,
        });
        return Ok(());
    }

    let dest = managed_kotlin_dir(root);
    if options.dry_run {
        items.push(would_install(
            "kotlinc",
            format!(
                "Kotlin compiler {} (kotlinc + kotlin-stdlib) into `{}`",
                MANAGED_KOTLIN_VERSION,
                dest.display()
            ),
            dest,
            Some(MANAGED_KOTLIN_VERSION.to_string()),
        ));
        return Ok(());
    }

    tracing::info!(
        "Installing Kotlin compiler {} into `{}`",
        MANAGED_KOTLIN_VERSION,
        dest.display()
    );
    let artifact = artifacts::kotlin();
    install_archive(&artifact, &dest, validate_kotlin)?;
    let (kotlinc, stdlib) = check_kotlin(config)?.ok_or_else(|| {
        AppError::install(format!(
            "Kotlin compiler was installed into `{}` but kotlinc could not be resolved afterward",
            dest.display()
        ))
    })?;
    let detail = match stdlib {
        Some(stdlib) => format!(
            "installed Kotlin {} at `{}` (kotlinc: {}; kotlin-stdlib: {})",
            artifact.version,
            dest.display(),
            kotlinc.display(),
            stdlib.display()
        ),
        None => format!(
            "installed Kotlin {} at `{}` (kotlinc: {})",
            artifact.version,
            dest.display(),
            kotlinc.display()
        ),
    };
    items.push(InstallItem {
        name: "kotlinc".to_string(),
        status: "installed".to_string(),
        detail,
        path: Some(dest),
        version: Some(artifact.version.to_string()),
    });
    Ok(())
}

fn check_kotlin(config: &Config) -> AppResult<Option<(PathBuf, Option<PathBuf>)>> {
    if config.tools.kotlinc.is_some() {
        resolve_kotlinc(config)?;
    }
    if config.build.include_kotlin_stdlib && config.tools.kotlin_stdlib.is_some() {
        resolve_kotlin_stdlib(config, Path::new("kotlinc"))?;
    }
    let kotlinc = match resolve_kotlinc(config) {
        Ok(path) => path,
        Err(_) => return Ok(None),
    };
    let stdlib = if config.build.include_kotlin_stdlib {
        match resolve_kotlin_stdlib(config, &kotlinc) {
            Ok(path) => Some(path),
            Err(_) => return Ok(None),
        }
    } else {
        None
    };
    Ok(Some((kotlinc, stdlib)))
}

fn install_android(
    config: &Config,
    root: &Path,
    options: InstallOptions,
    items: &mut Vec<InstallItem>,
) -> AppResult<()> {
    if config.tools.d8.is_some() {
        resolve_d8(config)?;
    }

    let managed_sdk = managed_android_sdk_dir(root);
    let sdk = if let Some(path) = config.android.sdk.as_deref() {
        if !path.is_dir() {
            return Err(AppError::SdkNotFound {
                reason: format!(
                    "configured Android SDK path `{}` does not exist or is not a directory",
                    path.display()
                ),
                guidance: "Fix [android].sdk / ANDROID_HOME / ANDROID_SDK_ROOT, or unset it so `Android2Smali install` can create `tools/android-sdk` under the project root.".to_string(),
            });
        }
        if !path.join("platforms").is_dir() && !path.join("build-tools").is_dir() {
            return Err(AppError::SdkNotFound {
                reason: format!(
                    "`{}` does not look like an Android SDK (missing `platforms/` and `build-tools/`)",
                    path.display()
                ),
                guidance: "Fix [android].sdk / ANDROID_HOME / ANDROID_SDK_ROOT, or unset it so `Android2Smali install` can create `tools/android-sdk` under the project root.".to_string(),
            });
        }
        Some(AndroidSdk::open_with_managed(path.to_path_buf())?)
    } else if managed_sdk.is_dir() {
        Some(AndroidSdk::open_with_managed(managed_sdk.clone())?)
    } else {
        None
    };
    let sdk_label = sdk
        .as_ref()
        .map(|sdk| sdk.root().display().to_string())
        .unwrap_or_else(|| managed_sdk.display().to_string());

    let requested_platform = config.android.platform.as_deref();
    let platform = if let Some(sdk) = &sdk {
        match requested_platform {
            Some(requested) => sdk.resolve_platform(requested).ok(),
            None => sdk
                .list_platforms()
                .ok()
                .and_then(|platforms| platforms.into_iter().find(|p| p.android_jar.is_file())),
        }
    } else {
        None
    };
    if let Some(platform) = platform {
        items.push(InstallItem {
            name: "android-platform".to_string(),
            status: "present".to_string(),
            detail: format!(
                "{} (API {}) android.jar: {}",
                platform.name,
                platform.api_level,
                platform.android_jar.display()
            ),
            path: Some(platform.directory),
            version: Some(platform.name),
        });
    } else {
        let target_name = match requested_platform {
            Some(requested) => {
                if !is_safe_platform_name(requested) {
                    return Err(AppError::invalid_arguments(format!(
                        "invalid Android platform name `{requested}`"
                    )));
                }
                requested.to_string()
            }
            // Pinned metadata and local vendor APIs are each enumerated in one pass;
            // the highest version that has a pinned verified artifact wins.
            None => {
                let highest_pinned = artifacts::highest_android_platform_artifact();
                let pinned_level = parse_sable_platform_name(highest_pinned.version).unwrap_or(0);
                match highest_vendor_platform(root) {
                    Some(vendor)
                        if vendor.api_level > pinned_level
                            && artifacts::android_platform_artifact(&vendor.name).is_some() =>
                    {
                        vendor.name
                    }
                    _ => highest_pinned.version.to_string(),
                }
            }
        };
        let artifact = artifacts::android_platform_artifact(&target_name).ok_or_else(|| {
            let supported = artifacts::pinned_android_platforms_desc()
                .iter()
                .map(|artifact| artifact.version)
                .collect::<Vec<_>>()
                .join(", ");
            AppError::install(format!(
                "requested Android platform `{target_name}` is not installed in `{sdk_label}` and has no pinned managed artifact; pinned managed platforms: {supported}. Install `{target_name}` with sdkmanager or change [android].platform."
            ))
        })?;
        let dest = managed_android_platform_dir_for(root, &target_name);
        if options.dry_run {
            let label = if artifact.format == ArchiveFormat::Jar {
                format!("Sable Android platform {} (android.jar)", artifact.version)
            } else {
                format!("Android platform {}", artifact.version)
            };
            items.push(would_install(
                "android-platform",
                format!("{label} into `{}` from {}", dest.display(), artifact.url),
                dest,
                Some(artifact.version.to_string()),
            ));
        } else {
            tracing::info!(
                "Installing Android platform {} into `{}`",
                artifact.version,
                dest.display()
            );
            install_platform(&artifact, &dest)?;
            let source = if artifact.format == ArchiveFormat::Jar {
                "Sable android.jar"
            } else {
                "Android SDK platform archive"
            };
            items.push(InstallItem {
                name: "android-platform".to_string(),
                status: "installed".to_string(),
                detail: format!(
                    "installed Android platform {} ({source}) at `{}`",
                    artifact.version,
                    dest.display()
                ),
                path: Some(dest),
                version: Some(artifact.version.to_string()),
            });
        }
    }

    let requested_build_tools = config.android.build_tools.as_deref();
    let build_tools = if let Some(sdk) = &sdk {
        match requested_build_tools {
            Some(requested) => sdk
                .resolve_build_tools(Some(requested))
                .ok()
                .filter(|tool| find_d8_in_dir(&tool.directory).is_some()),
            None => sdk.list_build_tools().ok().and_then(|tools| {
                tools
                    .into_iter()
                    .find(|tool| find_d8_in_dir(&tool.directory).is_some())
            }),
        }
    } else {
        None
    };
    if let Some(tool) = build_tools {
        items.push(InstallItem {
            name: "android-build-tools".to_string(),
            status: "present".to_string(),
            detail: format!("version {} at `{}`", tool.version, tool.directory.display()),
            path: Some(tool.directory),
            version: Some(tool.version),
        });
    } else {
        if let Some(requested) = requested_build_tools
            && requested != MANAGED_ANDROID_BUILD_TOOLS
        {
            return Err(AppError::install(format!(
                "requested Android Build Tools `{requested}` is not installed in `{sdk_label}`; the managed installer pins `{MANAGED_ANDROID_BUILD_TOOLS}`. Install it with sdkmanager or change [android].build_tools."
            )));
        }
        let dest = managed_android_build_tools_dir(root);
        if options.dry_run {
            items.push(would_install(
                "android-build-tools",
                format!(
                    "Android Build Tools {} into `{}`",
                    MANAGED_ANDROID_BUILD_TOOLS,
                    dest.display()
                ),
                dest,
                Some(MANAGED_ANDROID_BUILD_TOOLS.to_string()),
            ));
        } else {
            tracing::info!(
                "Installing Android Build Tools {} into `{}`",
                MANAGED_ANDROID_BUILD_TOOLS,
                dest.display()
            );
            let artifact = artifacts::android_build_tools()?;
            install_archive(&artifact, &dest, validate_build_tools)?;
            items.push(InstallItem {
                name: "android-build-tools".to_string(),
                status: "installed".to_string(),
                detail: format!(
                    "installed Android Build Tools {} at `{}`",
                    artifact.version,
                    dest.display()
                ),
                path: Some(dest),
                version: Some(artifact.version.to_string()),
            });
        }
    }

    if !options.dry_run && config.tools.d8.is_none() {
        resolve_d8(config)?;
    }
    Ok(())
}

fn install_baksmali(
    config: &Config,
    root: &Path,
    options: InstallOptions,
    items: &mut Vec<InstallItem>,
) -> AppResult<()> {
    if config.tools.baksmali.is_some() {
        let form = resolve_baksmali(config)?;
        items.push(present_form("baksmali", form));
        return Ok(());
    }
    match resolve_baksmali(config) {
        Ok(form) => items.push(present_form("baksmali", form)),
        Err(_) => {
            let dest = managed_baksmali_jar(root);
            let artifact = artifacts::baksmali();
            if options.dry_run {
                items.push(would_install(
                    "baksmali",
                    format!(
                        "baksmali {} JAR into `{}`",
                        artifact.version,
                        dest.display()
                    ),
                    dest,
                    Some(artifact.version.to_string()),
                ));
            } else {
                tracing::info!(
                    "Installing baksmali {} into `{}`",
                    artifact.version,
                    dest.display()
                );
                install_jar(&artifact, &dest)?;
                items.push(installed_jar("baksmali", &artifact, dest));
            }
        }
    }
    Ok(())
}

fn install_smali(
    config: &Config,
    root: &Path,
    options: InstallOptions,
    items: &mut Vec<InstallItem>,
) -> AppResult<()> {
    if config.tools.smali.is_some() {
        let form = resolve_smali(config)?;
        items.push(present_form("smali", form));
        return Ok(());
    }
    match resolve_smali(config) {
        Ok(form) => items.push(present_form("smali", form)),
        Err(_) => {
            let dest = managed_smali_jar(root);
            let artifact = artifacts::smali();
            if options.dry_run {
                items.push(would_install(
                    "smali",
                    format!("smali {} JAR into `{}`", artifact.version, dest.display()),
                    dest,
                    Some(artifact.version.to_string()),
                ));
            } else {
                tracing::info!(
                    "Installing smali {} into `{}`",
                    artifact.version,
                    dest.display()
                );
                install_jar(&artifact, &dest)?;
                items.push(installed_jar("smali", &artifact, dest));
            }
        }
    }
    Ok(())
}

fn install_apktool(
    config: &Config,
    root: &Path,
    options: InstallOptions,
    items: &mut Vec<InstallItem>,
) -> AppResult<()> {
    if config.tools.apktool.is_some() {
        let form = resolve_apktool(config)?;
        items.push(present_form("apktool", form));
        return Ok(());
    }
    match resolve_apktool(config) {
        Ok(form) => items.push(present_form("apktool", form)),
        Err(_) => {
            let dest = managed_apktool_jar(root);
            let artifact = artifacts::apktool();
            if options.dry_run {
                items.push(would_install(
                    "apktool",
                    format!("Apktool {} JAR into `{}`", artifact.version, dest.display()),
                    dest,
                    Some(artifact.version.to_string()),
                ));
            } else {
                tracing::info!(
                    "Installing Apktool {} into `{}`",
                    artifact.version,
                    dest.display()
                );
                install_jar(&artifact, &dest)?;
                items.push(installed_jar("apktool", &artifact, dest));
            }
        }
    }
    Ok(())
}

fn present_form(name: &str, form: ToolForm) -> InstallItem {
    let kind = if form.is_jar() { "JAR" } else { "executable" };
    InstallItem {
        name: name.to_string(),
        status: "present".to_string(),
        detail: format!("{} ({kind})", form.path().display()),
        path: Some(form.path().to_path_buf()),
        version: None,
    }
}

fn installed_jar(name: &str, artifact: &Artifact, dest: PathBuf) -> InstallItem {
    InstallItem {
        name: name.to_string(),
        status: "installed".to_string(),
        detail: format!(
            "installed {} {} at `{}`",
            artifact.component,
            artifact.version,
            dest.display()
        ),
        path: Some(dest),
        version: Some(artifact.version.to_string()),
    }
}

fn would_install(
    name: &str,
    detail: String,
    path: PathBuf,
    version: Option<String>,
) -> InstallItem {
    InstallItem {
        name: name.to_string(),
        status: "would_install".to_string(),
        detail,
        path: Some(path),
        version,
    }
}

fn artifact_label(artifact: &Artifact) -> String {
    match artifact.component {
        "jdk" => format!("Temurin JDK {}", artifact.version),
        "kotlinc" => format!("Kotlin compiler {}", artifact.version),
        "baksmali" => format!("baksmali {}", artifact.version),
        "smali" => format!("smali {}", artifact.version),
        "apktool" => format!("Apktool {}", artifact.version),
        "android-platform" => format!("Android platform {}", artifact.version),
        "android-build-tools" => format!("Android Build Tools {}", artifact.version),
        other => format!("{other} {}", artifact.version),
    }
}

fn install_platform(artifact: &Artifact, platform_dir: &Path) -> AppResult<()> {
    if artifact.format == ArchiveFormat::Jar {
        install_jar(artifact, &platform_dir.join("android.jar"))
    } else {
        install_archive(artifact, platform_dir, validate_platform)
    }
}

fn install_archive(
    artifact: &Artifact,
    dest: &Path,
    validate: fn(&Path) -> AppResult<()>,
) -> AppResult<()> {
    let parent = dest.parent().ok_or_else(|| {
        AppError::install(format!(
            "cannot install {} to `{}`: destination has no parent directory",
            artifact_label(artifact),
            dest.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
    let staging = tempfile::Builder::new()
        .prefix(".a2s-install-")
        .tempdir_in(parent)
        .map_err(|err| AppError::io(parent, err))?;
    let archive_path = staging.path().join(artifact.file_name);
    download::download_verified(artifact, &archive_path, &artifact_label(artifact))?;

    tracing::info!("  Extracting {}...", artifact_label(artifact));
    let extracted = staging.path().join("extracted");
    archive::extract_archive(&archive_path, artifact.format, &extracted)?;
    validate(&extracted)?;

    if dest.exists() {
        remove_path(dest).map_err(|err| {
            AppError::install(format!(
                "cannot replace existing {} at `{}`: {err}",
                artifact_label(artifact),
                dest.display()
            ))
        })?;
    }
    place_directory(&extracted, dest).map_err(|err| {
        AppError::install(format!(
            "failed to place {} at `{}`: {err}",
            artifact_label(artifact),
            dest.display()
        ))
    })?;
    validate(dest).map_err(|err| {
        AppError::install(format!(
            "installed {} at `{}` failed post-install validation: {err}",
            artifact_label(artifact),
            dest.display()
        ))
    })?;
    tracing::debug!(path = %dest.display(), component = artifact.component, "managed component installed");
    Ok(())
}

fn place_directory(source: &Path, dest: &Path) -> AppResult<()> {
    match rename_with_retries(source, dest) {
        Ok(()) => Ok(()),
        Err(err) if is_transient_replace_error(&err) && source.is_dir() => {
            // Windows may deny renaming a freshly extracted tree while the
            // extractor's target files are still being scanned. Copying into
            // place is slower but avoids losing a verified extraction.
            tracing::debug!(
                source = %source.display(),
                dest = %dest.display(),
                error = %err,
                "directory rename denied; falling back to staged copy"
            );
            copy_tree_into_place(source, dest)?;
            let _ = remove_path(source);
            Ok(())
        }
        Err(err) => Err(AppError::io(dest, err)),
    }
}

fn copy_tree_into_place(source: &Path, dest: &Path) -> AppResult<()> {
    copy_directory_contents(source, dest)?;
    Ok(())
}

fn copy_directory_contents(source: &Path, dest: &Path) -> AppResult<()> {
    fs::create_dir_all(dest).map_err(|err| AppError::io(dest, err))?;
    let entries = fs::read_dir(source).map_err(|err| AppError::io(source, err))?;
    for entry in entries {
        let entry = entry.map_err(|err| AppError::io(source, err))?;
        let entry_path = entry.path();
        let target = dest.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|err| AppError::io(&entry_path, err))?;
        if file_type.is_dir() {
            copy_directory_contents(&entry_path, &target)?;
            continue;
        }
        if file_type.is_symlink() {
            copy_symlink(&entry_path, &target)?;
            continue;
        }
        copy_file_into_place(&entry_path, &target)?;
        if let Ok(metadata) = fs::metadata(&entry_path) {
            let permissions = metadata.permissions();
            let _ = fs::set_permissions(&target, permissions);
        }
    }
    if let Ok(metadata) = fs::metadata(source) {
        let permissions = metadata.permissions();
        let _ = fs::set_permissions(dest, permissions);
    }
    Ok(())
}

#[cfg(unix)]
fn copy_symlink(source: &Path, target: &Path) -> AppResult<()> {
    let link = fs::read_link(source).map_err(|err| AppError::io(source, err))?;
    std::os::unix::fs::symlink(&link, target).map_err(|err| AppError::io(target, err))
}

#[cfg(not(unix))]
fn copy_symlink(source: &Path, target: &Path) -> AppResult<()> {
    Err(AppError::install(format!(
        "refusing to copy symlink `{}` to `{}` on this platform",
        source.display(),
        target.display()
    )))
}

fn copy_file_into_place(source: &Path, target: &Path) -> AppResult<()> {
    let mut last_error = None;
    for attempt in 0..REPLACE_ATTEMPTS {
        match fs::copy(source, target) {
            Ok(_) => return Ok(()),
            Err(err) if is_transient_replace_error(&err) && attempt + 1 < REPLACE_ATTEMPTS => {
                last_error = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(50 * (attempt as u64 + 1)));
            }
            Err(err) => return Err(AppError::io(target, err)),
        }
    }
    Err(AppError::io(
        target,
        last_error.unwrap_or_else(|| {
            std::io::Error::other("exhausted retries while copying staged file")
        }),
    ))
}

fn install_jar(artifact: &Artifact, dest: &Path) -> AppResult<()> {
    let parent = dest.parent().ok_or_else(|| {
        AppError::install(format!(
            "cannot install {} to `{}`: destination has no parent directory",
            artifact_label(artifact),
            dest.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
    let staging = tempfile::Builder::new()
        .prefix(".a2s-install-")
        .tempdir_in(parent)
        .map_err(|err| AppError::io(parent, err))?;
    let file_path = staging.path().join(artifact.file_name);
    download::download_verified(artifact, &file_path, &artifact_label(artifact))?;
    archive::validate_jar(&file_path)?;

    if dest.exists() {
        remove_path(dest).map_err(|err| {
            AppError::install(format!(
                "cannot replace existing {} at `{}`: {err}",
                artifact_label(artifact),
                dest.display()
            ))
        })?;
    }
    place_file(&file_path, dest).map_err(|err| {
        AppError::install(format!(
            "failed to place {} at `{}`: {err}",
            artifact_label(artifact),
            dest.display()
        ))
    })?;
    validate_installed_jar(dest).map_err(|err| {
        AppError::install(format!(
            "installed {} at `{}` failed post-install validation: {err}",
            artifact_label(artifact),
            dest.display()
        ))
    })?;
    tracing::debug!(path = %dest.display(), component = artifact.component, "managed JAR installed");
    Ok(())
}

fn validate_installed_jar(path: &Path) -> AppResult<()> {
    archive::validate_jar(path)
}

fn place_file(source: &Path, dest: &Path) -> AppResult<()> {
    match rename_with_retries(source, dest) {
        Ok(()) => Ok(()),
        Err(err) if is_transient_replace_error(&err) => {
            tracing::debug!(
                source = %source.display(),
                dest = %dest.display(),
                error = %err,
                "file rename denied; falling back to staged copy"
            );
            copy_file_into_place(source, dest)?;
            let _ = remove_path(source);
            Ok(())
        }
        Err(err) => Err(AppError::io(dest, err)),
    }
}

const REPLACE_ATTEMPTS: usize = 8;

fn rename_with_retries(source: &Path, dest: &Path) -> std::io::Result<()> {
    let mut last_error = None;
    for attempt in 0..REPLACE_ATTEMPTS {
        match fs::rename(source, dest) {
            Ok(()) => return Ok(()),
            Err(err) if is_transient_replace_error(&err) && attempt + 1 < REPLACE_ATTEMPTS => {
                last_error = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(50 * (attempt as u64 + 1)));
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::other("exhausted retries while moving staged output into place")
    }))
}

fn is_transient_replace_error(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::PermissionDenied
            | std::io::ErrorKind::AlreadyExists
            | std::io::ErrorKind::Interrupted
    )
}

fn remove_path(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Ok(());
    }
    make_tree_writable(path);
    let mut last_error = None;
    for attempt in 0..REPLACE_ATTEMPTS {
        let result = if path.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
        match result {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) if is_transient_replace_error(&err) && attempt + 1 < REPLACE_ATTEMPTS => {
                last_error = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(50 * (attempt as u64 + 1)));
            }
            Err(err) => return Err(AppError::io(path, err)),
        }
    }
    Err(AppError::io(
        path,
        last_error
            .unwrap_or_else(|| std::io::Error::other("exhausted retries while removing old files")),
    ))
}

fn make_tree_writable(path: &Path) {
    clear_readonly(path);
    if path.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        for entry in entries.flatten() {
            make_tree_writable(&entry.path());
        }
    }
}

fn clear_readonly(path: &Path) {
    if let Ok(metadata) = fs::metadata(path) {
        let mut permissions = metadata.permissions();
        if permissions.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = fs::set_permissions(path, permissions);
        }
    }
}

fn validate_jdk(dir: &Path) -> AppResult<()> {
    let bin = dir.join("bin");
    for tool in ["java", "javac"] {
        if find_executable_in(&bin, tool).is_none() {
            return Err(AppError::install(format!(
                "downloaded JDK archive did not contain bin/{tool} under `{}`",
                dir.display()
            )));
        }
    }
    Ok(())
}

fn validate_kotlin(dir: &Path) -> AppResult<()> {
    if find_executable_in(&dir.join("bin"), "kotlinc").is_none() {
        return Err(AppError::install(format!(
            "downloaded Kotlin archive did not contain bin/kotlinc under `{}`",
            dir.display()
        )));
    }
    if !dir.join("lib").join("kotlin-stdlib.jar").is_file() {
        return Err(AppError::install(format!(
            "downloaded Kotlin archive did not contain lib/kotlin-stdlib.jar under `{}`",
            dir.display()
        )));
    }
    Ok(())
}

fn validate_platform(dir: &Path) -> AppResult<()> {
    if !dir.join("android.jar").is_file() {
        return Err(AppError::install(format!(
            "downloaded Android platform archive did not contain android.jar under `{}`",
            dir.display()
        )));
    }
    Ok(())
}

fn validate_build_tools(dir: &Path) -> AppResult<()> {
    if find_d8_in_dir(dir).is_none() {
        return Err(AppError::install(format!(
            "downloaded Android Build Tools archive did not contain D8 under `{}`",
            dir.display()
        )));
    }
    Ok(())
}
