use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::core::error::{AppError, AppResult};

pub const METADATA_FILE: &str = "metadata.json";
const DEX_MIN_HEADER_LEN: u64 = 112;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputMetadata {
    pub tool: String,
    pub version: String,
    pub pipeline: String,
    pub inputs: Vec<String>,
    pub platform: Option<String>,
    pub min_api: Option<u32>,
    pub dex_files: Vec<String>,
    pub smali_root: Option<String>,
    pub smali_file_count: Option<usize>,
}

impl OutputMetadata {
    pub fn new(pipeline: &str, inputs: &[PathBuf]) -> Self {
        Self {
            tool: "Android2Smali".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            pipeline: pipeline.to_string(),
            inputs: inputs
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            platform: None,
            min_api: None,
            dex_files: Vec::new(),
            smali_root: None,
            smali_file_count: None,
        }
    }
}

fn check_dex(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|err| format!("unable to read metadata: {err}"))?;
    if !meta.is_file() {
        return Err("path is not a regular file".to_string());
    }
    if meta.len() < DEX_MIN_HEADER_LEN {
        return Err(format!(
            "file is too small to be a DEX file ({} bytes)",
            meta.len()
        ));
    }
    let mut file = fs::File::open(path).map_err(|err| format!("unable to open file: {err}"))?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header)
        .map_err(|err| format!("unable to read DEX header: {err}"))?;
    if &header[0..4] != b"dex\n" {
        return Err("missing DEX magic header (`dex\\n`)".to_string());
    }
    if !header[4..7].iter().all(u8::is_ascii_digit) || header[7] != 0 {
        return Err("invalid DEX version header".to_string());
    }
    Ok(())
}

pub fn validate_dex_input(path: &Path) -> AppResult<()> {
    check_dex(path).map_err(|reason| AppError::InvalidInput {
        path: path.to_path_buf(),
        reason,
    })
}

pub fn validate_dex_output(path: &Path) -> AppResult<()> {
    check_dex(path).map_err(|reason| AppError::InvalidOutput {
        path: path.to_path_buf(),
        reason,
    })
}

fn check_apk(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|err| format!("unable to read metadata: {err}"))?;
    if !meta.is_file() {
        return Err("path is not a regular file".to_string());
    }
    if meta.len() < 4 {
        return Err("file is too small to be an APK".to_string());
    }
    let mut file = fs::File::open(path).map_err(|err| format!("unable to open file: {err}"))?;
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic)
        .map_err(|err| format!("unable to read APK header: {err}"))?;
    if &magic != b"PK" {
        return Err("missing ZIP/APK header (`PK`)".to_string());
    }
    Ok(())
}

pub fn validate_apk_input(path: &Path) -> AppResult<()> {
    check_apk(path).map_err(|reason| AppError::InvalidInput {
        path: path.to_path_buf(),
        reason,
    })
}

pub fn validate_apk_output(path: &Path) -> AppResult<()> {
    check_apk(path).map_err(|reason| AppError::InvalidOutput {
        path: path.to_path_buf(),
        reason,
    })
}

/// Counts `.smali` files and verifies the directory is non-empty.
pub fn validate_smali_tree(path: &Path) -> AppResult<usize> {
    if !path.is_dir() {
        return Err(AppError::InvalidOutput {
            path: path.to_path_buf(),
            reason: "expected a Smali output directory".to_string(),
        });
    }
    let mut count = 0usize;
    for entry in WalkDir::new(path).follow_links(false) {
        let entry = entry.map_err(|err| AppError::InvalidOutput {
            path: path.to_path_buf(),
            reason: format!("failed to inspect Smali output: {err}"),
        })?;
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("smali"))
        {
            let meta = fs::metadata(entry.path()).map_err(|err| AppError::io(entry.path(), err))?;
            if meta.len() == 0 {
                return Err(AppError::InvalidOutput {
                    path: entry.path().to_path_buf(),
                    reason: "Smali file is empty".to_string(),
                });
            }
            count += 1;
        }
    }
    if count == 0 {
        return Err(AppError::InvalidOutput {
            path: path.to_path_buf(),
            reason: "no `.smali` files were produced".to_string(),
        });
    }
    Ok(count)
}

pub fn validate_smali_input(path: &Path) -> AppResult<usize> {
    if !path.is_dir() {
        return Err(AppError::InvalidInput {
            path: path.to_path_buf(),
            reason: "Smali input must be a directory containing `.smali` files".to_string(),
        });
    }
    validate_smali_tree(path).map_err(|_| AppError::InvalidInput {
        path: path.to_path_buf(),
        reason: "directory does not contain any non-empty `.smali` files".to_string(),
    })
}

/// Removes previously generated conversion artifacts from the output directory.
pub fn clear_conversion_output(output_dir: &Path) -> AppResult<()> {
    if output_dir.as_os_str().is_empty() {
        return Err(AppError::InvalidOutput {
            path: output_dir.to_path_buf(),
            reason: "output path must not be empty".to_string(),
        });
    }
    if output_dir.exists() && !output_dir.is_dir() {
        return Err(AppError::InvalidOutput {
            path: output_dir.to_path_buf(),
            reason: "output path exists and is not a directory".to_string(),
        });
    }
    fs::create_dir_all(output_dir).map_err(|err| AppError::io(output_dir, err))?;

    for name in ["smali", "dex", METADATA_FILE] {
        let target = output_dir.join(name);
        if target.exists() {
            if target.is_dir() {
                fs::remove_dir_all(&target).map_err(|err| AppError::io(&target, err))?;
            } else {
                fs::remove_file(&target).map_err(|err| AppError::io(&target, err))?;
            }
        }
    }
    Ok(())
}

/// Prepares an output directory for `apk decode`.
pub fn prepare_apk_decode_output(output_dir: &Path) -> AppResult<()> {
    if output_dir.exists() {
        if !output_dir.is_dir() {
            return Err(AppError::InvalidOutput {
                path: output_dir.to_path_buf(),
                reason: "output path exists and is not a directory".to_string(),
            });
        }
        let mut entries = fs::read_dir(output_dir).map_err(|err| AppError::io(output_dir, err))?;
        if entries.next().is_some() {
            let looks_decoded = output_dir.join("apktool.yml").is_file()
                || output_dir.join("AndroidManifest.xml").is_file();
            if !looks_decoded {
                return Err(AppError::InvalidOutput {
                    path: output_dir.to_path_buf(),
                    reason: "output directory exists and is not empty and does not look like a previous Apktool decode; choose an empty or new directory".to_string(),
                });
            }
            fs::remove_dir_all(output_dir).map_err(|err| AppError::io(output_dir, err))?;
        }
    }
    fs::create_dir_all(output_dir).map_err(|err| AppError::io(output_dir, err))
}

/// Rejects absolute paths and parent-directory traversal components.
pub fn sanitize_relative_subpath(root: &Path, relative: &Path) -> AppResult<PathBuf> {
    if relative.is_absolute() {
        return Err(AppError::InvalidOutput {
            path: root.join(relative),
            reason: "absolute paths are not allowed inside the output directory".to_string(),
        });
    }
    for component in relative.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            _ => {
                return Err(AppError::InvalidOutput {
                    path: root.join(relative),
                    reason: "path escapes the output directory".to_string(),
                });
            }
        }
    }
    Ok(root.join(relative))
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> AppResult<()> {
    if !src.is_dir() {
        return Err(AppError::InvalidInput {
            path: src.to_path_buf(),
            reason: "source directory does not exist".to_string(),
        });
    }
    fs::create_dir_all(dst).map_err(|err| AppError::io(dst, err))?;
    for entry in WalkDir::new(src).follow_links(false) {
        let entry = entry
            .map_err(|err| AppError::Other(format!("failed to walk `{}`: {err}", src.display())))?;
        let relative = entry.path().strip_prefix(src).map_err(|err| {
            AppError::Other(format!(
                "failed to determine relative path under `{}`: {err}",
                src.display()
            ))
        })?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        let target = sanitize_relative_subpath(dst, relative)?;
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|err| AppError::io(&target, err))?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
            }
            fs::copy(entry.path(), &target).map_err(|err| AppError::io(&target, err))?;
        } else if entry.file_type().is_symlink() {
            return Err(AppError::InvalidInput {
                path: entry.path().to_path_buf(),
                reason: "symbolic links are not supported in generated output trees".to_string(),
            });
        }
    }
    Ok(())
}

pub fn write_metadata(output_dir: &Path, metadata: &OutputMetadata) -> AppResult<()> {
    let target = sanitize_relative_subpath(output_dir, Path::new(METADATA_FILE))?;
    let json = serde_json::to_string_pretty(metadata)
        .map_err(|err| AppError::Other(format!("failed to serialize metadata: {err}")))?;
    let temp = output_dir.join(format!(".{METADATA_FILE}.tmp-{}", std::process::id()));
    fs::write(&temp, format!("{json}\n")).map_err(|err| AppError::io(&temp, err))?;
    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    if let Err(err) = fs::rename(&temp, &target) {
        let _ = fs::remove_file(&temp);
        return Err(AppError::io(&target, err));
    }
    Ok(())
}
