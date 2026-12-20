use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

use crate::core::error::{AppError, AppResult};
use crate::install::artifacts::ArchiveFormat;

/// Extracts a verified archive into `dest`, stripping a single common top-level directory.
pub fn extract_archive(archive_path: &Path, format: ArchiveFormat, dest: &Path) -> AppResult<()> {
    fs::create_dir_all(dest).map_err(|err| AppError::io(dest, err))?;
    match format {
        ArchiveFormat::Zip => extract_zip(archive_path, dest),
        ArchiveFormat::TarGz => extract_tar_gz(archive_path, dest),
        ArchiveFormat::Jar => Err(AppError::install(format!(
            "`{}` is not an extractable archive",
            archive_path.display()
        ))),
    }
}

fn extract_zip(archive_path: &Path, dest: &Path) -> AppResult<()> {
    let file = File::open(archive_path).map_err(|err| AppError::io(archive_path, err))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| extract_error(archive_path, err))?;

    let mut root: Option<String> = None;
    let mut single_root = true;
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|err| extract_error(archive_path, err))?;
        let raw_name = file
            .name()
            .map_err(|err| extract_error(archive_path, err))?;
        let name = normalize_entry_name(raw_name.as_ref());
        if name.is_empty() {
            continue;
        }
        let is_dir = file.is_dir() || name.ends_with('/');
        let clean = name.trim_end_matches('/');
        if clean.is_empty() {
            continue;
        }
        let first = clean.split('/').next().unwrap_or("");
        if (first.is_empty() || clean == first) && !is_dir {
            single_root = false;
            break;
        }
        match &root {
            None => root = Some(first.to_string()),
            Some(existing) if existing == first => {}
            Some(_) => {
                single_root = false;
                break;
            }
        }
    }
    let strip_root = if single_root { root.as_deref() } else { None };

    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|err| extract_error(archive_path, err))?;
        let raw_name = file
            .name()
            .map_err(|err| extract_error(archive_path, err))?;
        let name = normalize_entry_name(raw_name.as_ref());
        let is_dir = file.is_dir() || name.ends_with('/');
        let Some(relative) = sanitize_relative_path(&name, strip_root) else {
            continue;
        };
        let target = dest.join(&relative);
        if is_dir {
            fs::create_dir_all(&target).map_err(|err| AppError::io(&target, err))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
        }
        let mut output = File::create(&target).map_err(|err| AppError::io(&target, err))?;
        std::io::copy(&mut file, &mut output).map_err(|err| AppError::io(&target, err))?;

        #[cfg(unix)]
        if let Some(mode) = file.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let permissions = fs::Permissions::from_mode(mode & 0o777);
            fs::set_permissions(&target, permissions).map_err(|err| AppError::io(&target, err))?;
        }
    }
    Ok(())
}

fn extract_tar_gz(archive_path: &Path, dest: &Path) -> AppResult<()> {
    let strip_root = tar_root_component(archive_path)?;

    let file = File::open(archive_path).map_err(|err| AppError::io(archive_path, err))?;
    let decoder = GzDecoder::new(BufReader::new(file));
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|err| extract_error(archive_path, err))?;
    for entry in entries {
        let mut entry = entry.map_err(|err| extract_error(archive_path, err))?;
        let path = entry
            .path()
            .map_err(|err| extract_error(archive_path, err))?
            .to_path_buf();
        let normalized = path
            .components()
            .filter_map(|component| match component {
                Component::CurDir => None,
                Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => Some("..".to_string()),
            })
            .collect::<Vec<_>>()
            .join("/");
        let Some(relative) = sanitize_relative_path(&normalized, strip_root.as_deref()) else {
            continue;
        };
        let target = dest.join(&relative);
        let entry_type = entry.header().entry_type();

        if entry_type.is_dir() {
            fs::create_dir_all(&target).map_err(|err| AppError::io(&target, err))?;
            continue;
        }
        if entry_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
            }
            let mut output = File::create(&target).map_err(|err| AppError::io(&target, err))?;
            std::io::copy(&mut entry, &mut output).map_err(|err| AppError::io(&target, err))?;

            #[cfg(unix)]
            if let Ok(mode) = entry.header().mode() {
                use std::os::unix::fs::PermissionsExt;
                let permissions = fs::Permissions::from_mode(mode & 0o777);
                fs::set_permissions(&target, permissions)
                    .map_err(|err| AppError::io(&target, err))?;
            }
            continue;
        }
        if entry_type.is_symlink() {
            extract_tar_symlink(&mut entry, archive_path, &relative, &target)?;
            continue;
        }
        if entry_type.is_hard_link() {
            return Err(extract_error(
                archive_path,
                format!("unsupported hard-link entry `{normalized}`"),
            ));
        }
        // Ignore tar metadata entries (PAX headers and similar) that carry no extracted content.
    }
    Ok(())
}

fn extract_tar_symlink<R: Read>(
    entry: &mut tar::Entry<'_, R>,
    archive_path: &Path,
    relative: &Path,
    target: &Path,
) -> AppResult<()> {
    let link_name = entry
        .link_name()
        .map_err(|err| extract_error(archive_path, err))?
        .ok_or_else(|| extract_error(archive_path, "symlink entry has no target"))?
        .to_path_buf();

    if resolve_relative_link(relative, &link_name).is_none() {
        return Err(extract_error(
            archive_path,
            format!(
                "symlink `{}` points outside the extraction directory",
                relative.display()
            ),
        ));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&link_name, target).map_err(|err| AppError::io(target, err))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = link_name;
        Err(extract_error(
            archive_path,
            format!(
                "symlink entry `{}` is not supported on this platform",
                relative.display()
            ),
        ))
    }
}

/// Resolves a symlink target relative to the entry's relative directory without escaping `dest`.
fn resolve_relative_link(relative: &Path, link_name: &Path) -> Option<PathBuf> {
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    let parent = relative.parent().unwrap_or_else(|| Path::new(""));
    for component in parent.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_os_string()),
            _ => return None,
        }
    }
    for component in link_name.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => parts.push(part.to_os_string()),
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Prefix(_) | Component::RootDir => return None,
        }
    }
    Some(parts.into_iter().collect())
}

fn tar_root_component(archive_path: &Path) -> AppResult<Option<String>> {
    let file = File::open(archive_path).map_err(|err| AppError::io(archive_path, err))?;
    let decoder = GzDecoder::new(BufReader::new(file));
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|err| extract_error(archive_path, err))?;

    let mut root: Option<String> = None;
    let mut single_root = true;
    for entry in entries {
        let entry = entry.map_err(|err| extract_error(archive_path, err))?;
        let path = entry
            .path()
            .map_err(|err| extract_error(archive_path, err))?;
        let mut count = 0usize;
        let mut first = String::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(part) => {
                    if count == 0 {
                        first = part.to_string_lossy().into_owned();
                    }
                    count += 1;
                }
                _ => {
                    return Err(extract_error(
                        archive_path,
                        "archive entry has an absolute or parent-relative path",
                    ));
                }
            }
        }
        if count == 0 {
            continue;
        }
        if count == 1 && !entry.header().entry_type().is_dir() {
            single_root = false;
            break;
        }
        match &root {
            None => root = Some(first),
            Some(existing) if existing == &first => {}
            Some(_) => {
                single_root = false;
                break;
            }
        }
    }
    Ok(if single_root { root } else { None })
}

fn normalize_entry_name(name: &str) -> String {
    let mut normalized = name.replace('\\', "/");
    while let Some(stripped) = normalized.strip_prefix("./") {
        normalized = stripped.to_string();
    }
    normalized.trim_start_matches('/').to_string()
}

fn sanitize_relative_path(name: &str, strip_root: Option<&str>) -> Option<PathBuf> {
    let mut parts: Vec<&str> = name
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if let Some(root) = strip_root {
        if parts.first().copied() != Some(root) {
            return None;
        }
        parts.remove(0);
    }
    if parts.is_empty() {
        return None;
    }
    let mut output = PathBuf::new();
    for part in parts {
        if part == ".."
            || part.contains(':')
            || part.contains('\0')
            || part.contains('\\')
            || Path::new(part).is_absolute()
        {
            return None;
        }
        output.push(part);
    }
    (!output.as_os_str().is_empty()).then_some(output)
}

fn extract_error(path: &Path, detail: impl std::fmt::Display) -> AppError {
    AppError::install(format!("failed to extract `{}`: {detail}", path.display()))
}

/// Reads a JAR enough to verify its central directory is structurally valid.
pub fn validate_jar(path: &Path) -> AppResult<()> {
    let file = File::open(path).map_err(|err| AppError::io(path, err))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|err| {
        AppError::install(format!(
            "downloaded JAR `{}` is not a valid archive: {err}",
            path.display()
        ))
    })?;
    let mut probe = [0u8; 1];
    if archive.is_empty() {
        return Err(AppError::install(format!(
            "downloaded JAR `{}` is empty",
            path.display()
        )));
    }
    if let Ok(mut entry) = archive.by_index(0) {
        let _ = entry.read(&mut probe);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        ArchiveFormat, extract_archive, normalize_entry_name, resolve_relative_link,
        sanitize_relative_path,
    };
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::{Path, PathBuf};

    #[test]
    fn strips_common_root_and_rejects_traversal() {
        assert_eq!(
            sanitize_relative_path("kotlinc/bin/kotlinc", Some("kotlinc")),
            Some(PathBuf::from("bin").join("kotlinc"))
        );
        assert_eq!(sanitize_relative_path("../outside.txt", None), None);
        assert_eq!(
            sanitize_relative_path("kotlinc/../../outside.txt", Some("kotlinc")),
            None
        );
        assert_eq!(
            sanitize_relative_path("C:/Windows/system32/evil", None),
            None
        );
        assert_eq!(sanitize_relative_path("kotlinc/", Some("kotlinc")), None);
    }

    #[test]
    fn normalizes_relative_dot_and_separators() {
        assert_eq!(
            normalize_entry_name("./kotlinc\\bin\\kotlinc"),
            "kotlinc/bin/kotlinc"
        );
    }

    #[test]
    fn resolves_symlink_targets_without_escaping() {
        let relative = Path::new("bin").join("java");
        assert_eq!(
            resolve_relative_link(&relative, Path::new("../lib/jvm/bin/java")),
            Some(PathBuf::from("lib").join("jvm").join("bin").join("java"))
        );
        assert_eq!(
            resolve_relative_link(&relative, Path::new("../../outside")),
            None
        );
        assert_eq!(
            resolve_relative_link(&relative, Path::new("/etc/passwd")),
            None
        );
    }

    #[test]
    fn extracts_zip_after_stripping_top_level_directory() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("kotlin.zip");
        {
            let file = File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.add_directory("kotlinc/", options).unwrap();
            zip.start_file("kotlinc/bin/kotlinc", options).unwrap();
            zip.write_all(b"launcher").unwrap();
            zip.start_file("kotlinc/lib/kotlin-stdlib.jar", options)
                .unwrap();
            zip.write_all(b"stdlib").unwrap();
            zip.finish().unwrap();
        }

        let dest = temp.path().join("extracted");
        extract_archive(&archive, ArchiveFormat::Zip, &dest).unwrap();
        assert_eq!(
            fs::read(dest.join("bin").join("kotlinc")).unwrap(),
            b"launcher"
        );
        assert_eq!(
            fs::read(dest.join("lib").join("kotlin-stdlib.jar")).unwrap(),
            b"stdlib"
        );
    }

    #[test]
    fn extracts_tar_gz_after_stripping_top_level_directory() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("jdk.tar.gz");
        {
            let file = File::create(&archive).unwrap();
            let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            let mut builder = tar::Builder::new(encoder);
            let data = b"launcher";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "jdk-21/bin/java", &data[..])
                .unwrap();
            let encoder = builder.into_inner().unwrap();
            encoder.finish().unwrap();
        }

        let dest = temp.path().join("extracted");
        extract_archive(&archive, ArchiveFormat::TarGz, &dest).unwrap();
        assert_eq!(
            fs::read(dest.join("bin").join("java")).unwrap(),
            b"launcher"
        );
    }

    #[test]
    fn rejects_tar_symlink_that_escapes_destination() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("evil.tar.gz");
        {
            let file = File::create(&archive).unwrap();
            let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            let mut builder = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            builder
                .append_link(&mut header, "jdk/escape", "../../outside")
                .unwrap();
            let encoder = builder.into_inner().unwrap();
            encoder.finish().unwrap();
        }

        let dest = temp.path().join("extracted");
        let err = extract_archive(&archive, ArchiveFormat::TarGz, &dest).unwrap_err();
        assert!(
            err.to_string().contains("outside the extraction directory"),
            "{err}"
        );
        assert!(
            !temp.path().join("outside").exists(),
            "symlink escape must not create files outside the destination"
        );
    }
}
