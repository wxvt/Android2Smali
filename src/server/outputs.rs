use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use walkdir::WalkDir;

use super::{ApiError, ApiResult};
use crate::core::error::{AppError, AppResult};
use crate::core::paths::is_within;

static JOB_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
pub struct OutputFile {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Serialize)]
pub struct OutputListing {
    pub job_id: String,
    pub files: Vec<OutputFile>,
    pub archive_url: String,
}

pub fn create_job_dir(output_root: &Path) -> AppResult<(String, PathBuf)> {
    fs::create_dir_all(output_root).map_err(|err| AppError::io(output_root, err))?;
    for _ in 0..64 {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let counter = JOB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("job-{millis}-{counter}");
        let dir = output_root.join(&job_id);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok((job_id, dir)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(AppError::io(&dir, err)),
        }
    }
    Err(AppError::Other(format!(
        "unable to create a unique web output directory under `{}`",
        output_root.display()
    )))
}

fn is_valid_job_id(job_id: &str) -> bool {
    !job_id.is_empty()
        && job_id.len() <= 128
        && job_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn job_directory(output_root: &Path, job_id: &str) -> ApiResult<PathBuf> {
    if !is_valid_job_id(job_id) {
        return Err(ApiError::bad_request("invalid output job id"));
    }
    let dir = output_root.join(job_id);
    if !dir.is_dir() {
        return Err(ApiError::not_found(format!(
            "output job `{job_id}` was not found"
        )));
    }
    Ok(dir)
}

pub fn list_files(dir: &Path) -> ApiResult<Vec<OutputFile>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(dir).follow_links(false) {
        let entry = entry.map_err(|err| {
            ApiError::internal(format!(
                "failed to inspect output `{}`: {err}",
                dir.display()
            ))
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let metadata = entry.metadata().map_err(|err| {
            ApiError::internal(format!(
                "failed to read metadata for `{}`: {err}",
                entry.path().display()
            ))
        })?;
        let relative = entry.path().strip_prefix(dir).unwrap_or(entry.path());
        let path = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        files.push(OutputFile {
            path,
            size: metadata.len(),
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

pub fn list_job(output_root: &Path, job_id: &str) -> ApiResult<OutputListing> {
    let dir = job_directory(output_root, job_id)?;
    let files = list_files(&dir)?;
    Ok(OutputListing {
        job_id: job_id.to_string(),
        files,
        archive_url: format!("/api/outputs/{job_id}/archive"),
    })
}

pub fn archive_response(output_root: &Path, job_id: &str) -> ApiResult<Response> {
    let dir = job_directory(output_root, job_id)?;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    for entry in WalkDir::new(&dir).follow_links(false) {
        let entry = entry.map_err(|err| {
            ApiError::internal(format!(
                "failed to inspect output `{}`: {err}",
                dir.display()
            ))
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry.path().strip_prefix(&dir).unwrap_or(entry.path());
        let name = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        zip.start_file(name, options).map_err(|err| {
            ApiError::internal(format!(
                "failed to add `{}` to output archive: {err}",
                relative.display()
            ))
        })?;
        let mut file = File::open(entry.path())
            .map_err(|err| ApiError::from(AppError::io(entry.path(), err)))?;
        std::io::copy(&mut file, &mut zip)
            .map_err(|err| ApiError::internal(format!("failed to write output archive: {err}")))?;
    }

    let cursor = zip
        .finish()
        .map_err(|err| ApiError::internal(format!("failed to finish output archive: {err}")))?;
    let bytes = cursor.into_inner();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{job_id}.zip\""),
        )
        .body(Body::from(bytes))
        .map_err(|err| {
            ApiError::internal(format!(
                "failed to construct output archive response: {err}"
            ))
        })
}

fn sanitize_download_path(raw: &str) -> ApiResult<PathBuf> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return Err(ApiError::bad_request("invalid output file path"));
    }
    let mut relative = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') || part.contains('\0') {
            return Err(ApiError::bad_request("invalid output file path"));
        }
        relative.push(part);
    }
    if relative.as_os_str().is_empty() {
        return Err(ApiError::bad_request("invalid output file path"));
    }
    Ok(relative)
}

pub fn file_response(output_root: &Path, job_id: &str, raw_path: &str) -> ApiResult<Response> {
    let dir = job_directory(output_root, job_id)?;
    // Axum wildcard captures may or may not include the separator; strip the
    // routing-prefixed slash before validating the remaining relative path.
    let relative = sanitize_download_path(raw_path.trim_start_matches('/'))?;
    let canonical_dir = dir
        .canonicalize()
        .map_err(|err| ApiError::from(AppError::io(&dir, err)))?;
    let target = dir.join(&relative);
    let canonical_target = target.canonicalize().map_err(|_| {
        ApiError::not_found(format!(
            "file `{raw_path}` was not found in output job `{job_id}`"
        ))
    })?;
    if !is_within(&canonical_target, &canonical_dir) || !canonical_target.is_file() {
        return Err(ApiError::not_found(format!(
            "file `{raw_path}` was not found in output job `{job_id}`"
        )));
    }
    let bytes = fs::read(&canonical_target)
        .map_err(|err| ApiError::from(AppError::io(&canonical_target, err)))?;
    let filename = canonical_target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("output.bin")
        .replace('"', "");
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, guess_content_type(&canonical_target))
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .body(Body::from(bytes))
        .map_err(|err| ApiError::internal(format!("failed to construct file response: {err}")))
}

fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("json") => "application/json; charset=utf-8",
        Some("smali") | Some("xml") | Some("yml") | Some("yaml") | Some("txt") => {
            "text/plain; charset=utf-8"
        }
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

pub fn delete_job(output_root: &Path, job_id: &str) -> ApiResult<()> {
    let dir = job_directory(output_root, job_id)?;
    fs::remove_dir_all(&dir).map_err(|err| ApiError::from(AppError::io(&dir, err)))
}
