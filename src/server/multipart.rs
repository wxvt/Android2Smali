use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use axum::extract::Multipart;

use super::{ApiError, ApiResult};
use crate::core::error::AppError;

/// Maximum accepted multipart request body for uploads.
pub(super) const MAX_UPLOAD_BYTES: usize = 512 * 1024 * 1024;

pub(super) struct UploadedFile {
    pub(super) field: String,
    pub(super) filename: String,
    pub(super) bytes: Vec<u8>,
}

#[derive(Default)]
pub(super) struct FormData {
    fields: HashMap<String, String>,
    files: Vec<UploadedFile>,
}

impl FormData {
    pub(super) fn text(&self, name: &str) -> Option<&str> {
        self.fields
            .get(name)
            .map(String::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub(super) fn raw_text(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    pub(super) fn bool_field(&self, name: &str) -> bool {
        matches!(
            self.text(name)
                .map(|value| value.to_ascii_lowercase())
                .as_deref(),
            Some("1" | "true" | "yes" | "on")
        )
    }

    pub(super) fn u32_field(&self, name: &str) -> ApiResult<Option<u32>> {
        let Some(value) = self.text(name) else {
            return Ok(None);
        };
        let parsed = value.trim().parse::<u32>().map_err(|_| {
            ApiError::bad_request(format!(
                "`{name}` must be a non-negative integer, got `{value}`"
            ))
        })?;
        Ok(Some(parsed))
    }

    pub(super) fn files_for(&self, field: &str) -> Vec<&UploadedFile> {
        self.files
            .iter()
            .filter(|file| file.field == field)
            .collect()
    }
}

pub(super) async fn read_form(mut multipart: Multipart) -> ApiResult<FormData> {
    let mut fields = HashMap::new();
    let mut files = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("failed to read multipart field: {err}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        let filename = field.file_name().map(str::to_string);
        let bytes = field.bytes().await.map_err(|err| {
            ApiError::bad_request(format!("failed to read multipart value `{name}`: {err}"))
        })?;

        match filename {
            Some(filename) if !filename.is_empty() => {
                files.push(UploadedFile {
                    field: name,
                    filename,
                    bytes: bytes.to_vec(),
                });
            }
            Some(_) => {
                // Empty file inputs are submitted with an empty filename; ignore them.
            }
            None => {
                fields.insert(name, String::from_utf8_lossy(bytes.as_ref()).into_owned());
            }
        }
    }
    Ok(FormData { fields, files })
}

/// Validates an uploaded relative path and rejects traversal or absolute paths.
pub(super) fn sanitize_upload_relative(raw: &str) -> ApiResult<PathBuf> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return Err(ApiError::bad_request(format!(
            "invalid upload path `{raw}`"
        )));
    }

    let mut relative = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".."
            || part.contains(':')
            || part.contains('\0')
            || Path::new(part).is_absolute()
        {
            return Err(ApiError::bad_request(format!("unsafe upload path `{raw}`")));
        }
        relative.push(part);
    }

    if relative.as_os_str().is_empty() {
        return Err(ApiError::bad_request(format!(
            "invalid upload path `{raw}`"
        )));
    }
    Ok(relative)
}

fn common_first_component(paths: &[PathBuf]) -> Option<String> {
    let mut common: Option<String> = None;
    for path in paths {
        let mut components = path.components();
        let Some(Component::Normal(first)) = components.next() else {
            return None;
        };
        if components.next().is_none() {
            return None;
        }
        let first = first.to_string_lossy().into_owned();
        match &common {
            None => common = Some(first),
            Some(existing) if existing == &first => {}
            Some(_) => return None,
        }
    }
    common
}

/// Writes uploaded files below `dest`, preserving safe relative paths.
///
/// Browser folder uploads include a single top-level directory in every path.
/// That common directory is stripped so uploaded folders become the input root
/// expected by Smali assembly and Apktool rebuilds.
pub(super) fn write_uploaded_files(
    files: &[&UploadedFile],
    dest: &Path,
) -> ApiResult<Vec<PathBuf>> {
    if files.is_empty() {
        return Err(ApiError::bad_request("no files were uploaded"));
    }

    let mut relative_paths = Vec::with_capacity(files.len());
    for file in files {
        relative_paths.push(sanitize_upload_relative(&file.filename)?);
    }
    let strip_root = common_first_component(&relative_paths);

    fs::create_dir_all(dest).map_err(|err| ApiError::from(AppError::io(dest, err)))?;

    let mut written = Vec::with_capacity(files.len());
    for (file, relative) in files.iter().zip(relative_paths.into_iter()) {
        let relative = match &strip_root {
            Some(root) => relative
                .strip_prefix(Path::new(root))
                .map(Path::to_path_buf)
                .unwrap_or(relative),
            None => relative,
        };
        let target = dest.join(&relative);
        if target.exists() {
            return Err(ApiError::bad_request(format!(
                "duplicate upload path `{}`",
                relative.display()
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|err| ApiError::from(AppError::io(parent, err)))?;
        }
        fs::write(&target, &file.bytes)
            .map_err(|err| ApiError::from(AppError::io(&target, err)))?;
        written.push(target);
    }
    Ok(written)
}
