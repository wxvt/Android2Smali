use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::android::platform::Platform;
use crate::core::config::{Config, ENV_CACHE_DIR, ENV_DISABLE_CACHE};
use crate::core::error::{AppError, AppResult};
use crate::core::paths::project_root;
use crate::toolchain::ToolForm;

use super::KotlinTranslation;

const CACHE_SCHEMA_VERSION: u32 = 1;
const KEY_SCHEMA: &[u8] = b"android2smali.kotlin-to-smali.cache.v1";
const TRANSLATION_PIPELINE: &str = "kotlin-smali-live";

const TRACKED_ENV_VARS: &[&str] = &[
    "JAVA_HOME",
    "JDK_HOME",
    "KOTLIN_HOME",
    "JDK_JAVA_OPTIONS",
    "_JAVA_OPTIONS",
    "JAVA_TOOL_OPTIONS",
    "JAVA_OPTS",
    "KOTLIN_OPTS",
    "KOTLIN_COMPILER",
    "_KOTLIN_COMPILER",
    "KOTLIN_TOOL",
    "_KOTLIN_TOOL",
    "KOTLIN_RUNNER",
    "_KOTLIN_RUNNER",
    "CLASSPATH",
    "PATH",
    "PATHEXT",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
];

const FILE_DIGEST_MEMO_LIMIT: usize = 4096;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static FILE_DIGEST_MEMO: LazyLock<Mutex<HashMap<PathBuf, FileDigestMemo>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
struct FileDigestMemo {
    len: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    digest: [u8; 32],
}

pub(super) struct CacheKeyInputs<'a> {
    pub config: &'a Config,
    pub min_api: u32,
    pub platform: Option<&'a Platform>,
    pub libraries: &'a [PathBuf],
    pub sources: &'a [PathBuf],
    pub kotlinc: &'a Path,
    pub stdlib: Option<&'a Path>,
    pub d8: &'a ToolForm,
    pub baksmali: &'a ToolForm,
    pub java: Option<&'a Path>,
    pub launcher_java: Option<&'a Path>,
    pub jvm_target: &'a str,
}

#[derive(Debug, Serialize, Deserialize)]
struct CacheEntry {
    schema: u32,
    key: String,
    digest: String,
    translation: KotlinTranslation,
}

/// Returns whether persistent translation caching is enabled.
pub(super) fn enabled() -> bool {
    !env_flag_enabled(ENV_DISABLE_CACHE)
}

/// Computes a content-addressed cache key over every input that can affect
/// successful live translation output and its deterministic integrity digest.
pub(super) fn compute_key(inputs: &CacheKeyInputs<'_>) -> AppResult<String> {
    let mut hasher = Sha256::new();
    hash_bytes(&mut hasher, KEY_SCHEMA);
    hash_str(&mut hasher, env!("CARGO_PKG_VERSION"));
    hash_u32(&mut hasher, inputs.min_api);
    hash_u32(&mut hasher, inputs.config.build.java_release);
    hash_str(&mut hasher, inputs.jvm_target);
    hash_bool(&mut hasher, inputs.config.build.include_kotlin_stdlib);

    match inputs.platform {
        Some(platform) => {
            hasher.update([1]);
            hash_str(&mut hasher, &platform.name);
            hash_file_content(&mut hasher, &platform.android_jar)?;
        }
        None => hasher.update([0]),
    }

    hash_sources(&mut hasher, inputs.sources)?;

    // `compile_classpath` prepends the resolved platform JAR. It is already
    // hashed with its platform name above, so only remaining user classpath
    // entries need hashing here.
    let user_libraries = match inputs.platform {
        Some(platform)
            if inputs
                .libraries
                .first()
                .is_some_and(|entry| entry == &platform.android_jar) =>
        {
            &inputs.libraries[1..]
        }
        _ => inputs.libraries,
    };
    hash_u64(&mut hasher, user_libraries.len() as u64);
    for entry in user_libraries {
        hash_classpath_entry(&mut hasher, entry)?;
    }

    hash_kotlinc(&mut hasher, inputs.kotlinc)?;
    match inputs.stdlib {
        Some(stdlib) => {
            hasher.update([1]);
            hash_file_content(&mut hasher, stdlib)?;
        }
        None => hasher.update([0]),
    }
    hash_tool(&mut hasher, "d8", inputs.d8)?;
    hash_tool(&mut hasher, "baksmali", inputs.baksmali)?;
    match inputs.java {
        Some(java) => {
            hasher.update([1]);
            hash_java(&mut hasher, java)?;
        }
        None => hasher.update([0]),
    }
    match inputs.launcher_java {
        Some(java) => {
            hasher.update([1]);
            hash_java(&mut hasher, java)?;
        }
        None => hasher.update([0]),
    }

    hash_environment(&mut hasher);
    Ok(to_hex(&hasher.finalize()))
}

/// Loads and verifies a cached translation. Any missing, corrupt, or
/// inconsistent entry is ignored and removed so the caller recompiles.
pub(super) fn load(key: &str) -> Option<KotlinTranslation> {
    let path = cache_file_path(&cache_root(), key);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::debug!(
                path = %path.display(),
                error = %err,
                "translation cache entry could not be read"
            );
            return None;
        }
    };

    let entry: CacheEntry = match serde_json::from_str(&text) {
        Ok(entry) => entry,
        Err(err) => {
            tracing::debug!(
                path = %path.display(),
                error = %err,
                "ignoring malformed translation cache entry"
            );
            let _ = fs::remove_file(&path);
            return None;
        }
    };

    let valid = entry.schema == CACHE_SCHEMA_VERSION
        && entry.key == key
        && entry.translation.success
        && entry.translation.pipeline == TRANSLATION_PIPELINE
        && entry.translation.workspace.is_none()
        && !entry.translation.files.is_empty()
        && entry.digest == translation_digest(&entry.translation);
    if !valid {
        tracing::debug!(path = %path.display(), "ignoring invalid translation cache entry");
        let _ = fs::remove_file(&path);
        return None;
    }

    let mut translation = entry.translation;
    translation.cache_hit = true;
    Some(translation)
}

/// Atomically stores a verified live translation for reuse by exact key.
pub(super) fn store(key: &str, translation: &KotlinTranslation) -> AppResult<()> {
    if !translation.success || translation.workspace.is_some() || translation.files.is_empty() {
        return Ok(());
    }

    let entry = CacheEntry {
        schema: CACHE_SCHEMA_VERSION,
        key: key.to_string(),
        digest: translation_digest(translation),
        translation: translation.clone(),
    };
    let json = serde_json::to_vec(&entry).map_err(|err| {
        AppError::Other(format!(
            "failed to serialize translation cache entry: {err}"
        ))
    })?;

    let path = cache_file_path(&cache_root(), key);
    let dir = path
        .parent()
        .ok_or_else(|| AppError::Other("translation cache path has no parent".to_string()))?;
    fs::create_dir_all(dir).map_err(|err| AppError::io(dir, err))?;

    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_path = dir.join(format!(".tmp-{}-{counter}", std::process::id()));
    fs::write(&temp_path, &json).map_err(|err| AppError::io(&temp_path, err))?;
    match fs::rename(&temp_path, &path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            if path.is_file() {
                // Another concurrent request for the same key won the race.
                Ok(())
            } else {
                Err(AppError::io(&path, err))
            }
        }
    }
}

fn cache_root() -> PathBuf {
    if let Ok(value) = std::env::var(ENV_CACHE_DIR)
        && !value.trim().is_empty()
    {
        return PathBuf::from(value).join("v1");
    }
    project_root()
        .join(".Android2Smali")
        .join("cache")
        .join("translate")
        .join("v1")
}

fn cache_file_path(root: &Path, key: &str) -> PathBuf {
    let shard = key.get(..2).unwrap_or("00");
    root.join(shard).join(format!("{key}.json"))
}

fn translation_digest(translation: &KotlinTranslation) -> String {
    let mut hasher = Sha256::new();
    hash_bool(&mut hasher, translation.success);
    hash_str(&mut hasher, &translation.pipeline);
    match &translation.platform {
        Some(platform) => {
            hasher.update([1]);
            hash_str(&mut hasher, platform);
        }
        None => hasher.update([0]),
    }
    hash_u32(&mut hasher, translation.min_api);
    hash_u64(&mut hasher, translation.files.len() as u64);
    for file in &translation.files {
        hash_str(&mut hasher, &file.path);
        hash_str(&mut hasher, &file.contents);
    }
    to_hex(&hasher.finalize())
}

fn env_flag_enabled(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn hash_environment(hasher: &mut Sha256) {
    hash_u64(hasher, TRACKED_ENV_VARS.len() as u64);
    for name in TRACKED_ENV_VARS {
        hash_str(hasher, name);
        match std::env::var_os(name) {
            Some(value) => {
                hasher.update([1]);
                hash_str(hasher, &value.to_string_lossy());
            }
            None => hasher.update([0]),
        }
    }
}

/// Hashes each source by a stable label relative to the common source root
/// plus its exact bytes. Relative labels preserve uploaded folder structure
/// without embedding per-request temporary directory names, so identical web
/// uploads still hit while swapping distinct same-named sources misses.
fn hash_sources(hasher: &mut Sha256, sources: &[PathBuf]) -> AppResult<()> {
    let labels = source_labels(sources);
    hash_u64(hasher, sources.len() as u64);
    for (source, label) in sources.iter().zip(labels) {
        hash_str(hasher, &label);
        let contents = fs::read(source).map_err(|err| AppError::io(source, err))?;
        hash_bytes(hasher, &contents);
    }
    Ok(())
}

fn source_labels(sources: &[PathBuf]) -> Vec<String> {
    let canonical: Vec<PathBuf> = sources
        .iter()
        .map(|path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))
        .collect();
    let parents: Vec<PathBuf> = canonical
        .iter()
        .filter_map(|path| path.parent().map(Path::to_path_buf))
        .collect();
    let common = if parents.len() == canonical.len() {
        common_path_prefix(&parents)
    } else {
        None
    };
    canonical
        .iter()
        .map(|path| {
            let relative = common
                .as_deref()
                .and_then(|root| path.strip_prefix(root).ok())
                .filter(|relative| !relative.as_os_str().is_empty())
                .unwrap_or(path);
            relative.to_string_lossy().replace('\\', "/")
        })
        .collect()
}

fn common_path_prefix(paths: &[PathBuf]) -> Option<PathBuf> {
    let first = paths.first()?;
    let first_components: Vec<_> = first.components().collect();
    let mut prefix_len = first_components.len();
    for path in &paths[1..] {
        let components: Vec<_> = path.components().collect();
        let mut matched = 0;
        while matched < prefix_len
            && matched < components.len()
            && first_components[matched] == components[matched]
        {
            matched += 1;
        }
        prefix_len = matched;
    }
    if prefix_len == 0 {
        return None;
    }
    let mut prefix = PathBuf::new();
    for component in &first_components[..prefix_len] {
        prefix.push(component.as_os_str());
    }
    Some(prefix)
}

fn hash_classpath_entry(hasher: &mut Sha256, path: &Path) -> AppResult<()> {
    let metadata = fs::metadata(path).map_err(|err| AppError::io(path, err))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if metadata.is_file() {
        hasher.update([1]);
        hash_str(hasher, &name);
        hash_file_content_fresh(hasher, path)?;
    } else if metadata.is_dir() {
        hasher.update([2]);
        hash_str(hasher, &name);
        hash_directory_contents(hasher, path)?;
    } else {
        return Err(AppError::InvalidInput {
            path: path.to_path_buf(),
            reason: "classpath entry is neither a regular file nor a directory".to_string(),
        });
    }
    Ok(())
}

fn hash_directory_contents(hasher: &mut Sha256, root: &Path) -> AppResult<()> {
    let root = root.canonicalize().map_err(|err| AppError::io(root, err))?;
    let files = collect_regular_files(&root)?;
    hash_u64(hasher, files.len() as u64);
    for (relative, path) in files {
        hash_str(hasher, &relative);
        hash_file_content_fresh(hasher, &path)?;
    }
    Ok(())
}

fn hash_kotlinc(hasher: &mut Sha256, path: &Path) -> AppResult<()> {
    hash_str(hasher, "kotlinc");
    hash_str(hasher, &path_label(path));
    hash_file_content(hasher, path)?;
    hash_companion_libs(hasher, path)?;
    Ok(())
}

fn hash_tool(hasher: &mut Sha256, label: &str, form: &ToolForm) -> AppResult<()> {
    hash_str(hasher, label);
    match form {
        ToolForm::Jar(jar) => {
            hasher.update([1]);
            hash_str(hasher, &path_label(jar));
            hash_file_content(hasher, jar)?;
        }
        ToolForm::Executable(executable) => {
            hasher.update([2]);
            hash_str(hasher, &path_label(executable));
            hash_file_content(hasher, executable)?;
            hash_companion_libs(hasher, executable)?;
        }
    }
    Ok(())
}

/// Hashes every JAR that official launchers can load beside the launcher or
/// in its distribution `lib` directories. This covers companion and plugin
/// JARs such as Kotlin's manifest `Class-Path` entries, compiler plugins, and
/// D8's `lib/d8.jar`. Only directly adjacent JARs are read; launcher and `lib`
/// directories are never walked recursively, so a wrapper script in a project
/// root or a system bin directory cannot pull unrelated trees into the key.
fn hash_companion_libs(hasher: &mut Sha256, tool_path: &Path) -> AppResult<()> {
    let canonical = tool_path.canonicalize().ok();
    let canonical_differs = canonical
        .as_deref()
        .is_some_and(|canonical| canonical != tool_path);

    // A symlinked launcher's script is resolved to the canonical target, so
    // only the target distribution should contribute guessed home `lib` dirs.
    // The symlink path itself still contributes adjacent JARs if any exist.
    let mut roots = Vec::new();
    match (&canonical, canonical_differs) {
        (Some(canonical), true) => {
            roots.push((canonical.clone(), true));
            roots.push((tool_path.to_path_buf(), false));
        }
        _ => roots.push((tool_path.to_path_buf(), true)),
    }

    let mut dirs = Vec::new();
    for (root, allow_home_lib) in roots {
        let Some(parent) = root.parent() else {
            continue;
        };
        let mut candidates = vec![parent.to_path_buf()];
        let parent_lib = parent.join("lib");
        if parent_lib.is_dir() {
            candidates.push(parent_lib);
        }
        if allow_home_lib
            && parent
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("bin"))
            && let Some(grandparent) = parent.parent()
        {
            let home_lib = grandparent.join("lib");
            if home_lib.is_dir() {
                candidates.push(home_lib);
            }
        }
        for candidate in candidates {
            if !candidate.is_dir() {
                continue;
            }
            let canonical = candidate.canonicalize().unwrap_or(candidate);
            if !dirs.contains(&canonical) {
                dirs.push(canonical);
            }
        }
    }
    dirs.sort();

    if dirs.is_empty() {
        hasher.update([0]);
        return Ok(());
    }
    hasher.update([1]);
    hash_u64(hasher, dirs.len() as u64);
    for dir in dirs {
        hash_str(hasher, &path_label(&dir));
        hash_jar_files_in(hasher, &dir)?;
    }
    Ok(())
}

fn hash_jar_files_in(hasher: &mut Sha256, dir: &Path) -> AppResult<()> {
    let mut jars = Vec::new();
    let entries = fs::read_dir(dir).map_err(|err| AppError::io(dir, err))?;
    for entry in entries {
        let entry = entry.map_err(|err| AppError::io(dir, err))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        jars.push((name, path));
    }
    jars.sort_by(|a, b| a.0.cmp(&b.0));
    hash_u64(hasher, jars.len() as u64);
    for (relative, path) in jars {
        hash_str(hasher, &relative);
        hash_file_content(hasher, &path)?;
    }
    Ok(())
}

fn collect_regular_files(root: &Path) -> AppResult<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry.map_err(|err| {
            AppError::Other(format!(
                "failed to inspect `{}` while computing translation cache key: {err}",
                root.display()
            ))
        })?;
        if entry.path() == root || !entry.path().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .unwrap_or_else(|_| entry.path());
        let relative = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        files.push((relative, entry.path().to_path_buf()));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn hash_java(hasher: &mut Sha256, java: &Path) -> AppResult<()> {
    hash_str(hasher, &path_label(java));
    hash_file_content(hasher, java)?;

    let mut java_paths = vec![java.to_path_buf()];
    if let Ok(canonical) = java.canonicalize()
        && canonical.as_path() != java
    {
        java_paths.push(canonical);
    }
    let mut homes = Vec::new();
    for path in java_paths {
        let Some(home) = path.parent().and_then(Path::parent) else {
            continue;
        };
        let home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
        if !homes.contains(&home) {
            homes.push(home);
        }
    }
    homes.sort();

    hash_u64(hasher, homes.len() as u64);
    for home in homes {
        hash_str(hasher, &path_label(&home));
        let release = home.join("release");
        if release.is_file() {
            hasher.update([1]);
            hash_str(hasher, &path_label(&release));
            hash_file_content(hasher, &release)?;
        } else {
            hasher.update([0]);
        }
        hash_optional_file_content(hasher, &home.join("lib").join("modules"))?;
        hash_optional_file_content(hasher, &home.join("jre").join("lib").join("rt.jar"))?;
        hash_optional_file_content(hasher, &home.join("lib").join("rt.jar"))?;
    }
    Ok(())
}

fn hash_optional_file_content(hasher: &mut Sha256, path: &Path) -> AppResult<()> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {
            hasher.update([1]);
            hash_file_content(hasher, path)?;
        }
        Ok(_) => hasher.update([2]),
        Err(err) if err.kind() == io::ErrorKind::NotFound => hasher.update([0]),
        Err(err) => return Err(AppError::io(path, err)),
    }
    Ok(())
}

fn hash_file_content(hasher: &mut Sha256, path: &Path) -> AppResult<()> {
    let digest = file_digest(path, true)?;
    hash_bytes(hasher, &digest);
    Ok(())
}

/// Always reads and hashes user-controlled inputs (classpath entries) fresh,
/// independent of in-process digest memoization.
fn hash_file_content_fresh(hasher: &mut Sha256, path: &Path) -> AppResult<()> {
    let digest = file_digest(path, false)?;
    hash_bytes(hasher, &digest);
    Ok(())
}

fn file_digest(path: &Path, memoize: bool) -> AppResult<[u8; 32]> {
    let metadata = fs::metadata(path).map_err(|err| AppError::io(path, err))?;
    if !metadata.is_file() {
        return Err(AppError::InvalidInput {
            path: path.to_path_buf(),
            reason: "expected a regular file while computing translation cache key".to_string(),
        });
    }

    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let len = metadata.len();
    let modified = metadata.modified().ok();
    let created = metadata.created().ok();
    if memoize
        && let Ok(memo) = FILE_DIGEST_MEMO.lock()
        && let Some(entry) = memo.get(&key)
        && entry.len == len
        && entry.modified == modified
        && entry.created == created
    {
        return Ok(entry.digest);
    }

    for _ in 0..3 {
        let before = fs::metadata(path).map_err(|err| AppError::io(path, err))?;
        let before_len = before.len();
        let before_modified = before.modified().ok();
        let before_created = before.created().ok();
        let mut file = File::open(path).map_err(|err| AppError::io(path, err))?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|err| AppError::io(path, err))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        let after = fs::metadata(path).map_err(|err| AppError::io(path, err))?;
        if after.len() == before_len
            && after.modified().ok() == before_modified
            && after.created().ok() == before_created
        {
            let finalized = hasher.finalize();
            let mut digest = [0u8; 32];
            digest.copy_from_slice(&finalized);
            if memoize && let Ok(mut memo) = FILE_DIGEST_MEMO.lock() {
                if memo.len() >= FILE_DIGEST_MEMO_LIMIT {
                    memo.clear();
                }
                memo.insert(
                    key,
                    FileDigestMemo {
                        len: before_len,
                        modified: before_modified,
                        created: before_created,
                        digest,
                    },
                );
            }
            return Ok(digest);
        }
    }

    Err(AppError::Other(format!(
        "file `{}` changed while computing translation cache key",
        path.display()
    )))
}

fn hash_bytes(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn hash_str(hasher: &mut Sha256, value: &str) {
    hash_bytes(hasher, value.as_bytes());
}

fn hash_u32(hasher: &mut Sha256, value: u32) {
    hasher.update(value.to_le_bytes());
}

fn hash_u64(hasher: &mut Sha256, value: u64) {
    hasher.update(value.to_le_bytes());
}

fn hash_bool(hasher: &mut Sha256, value: bool) {
    hasher.update([u8::from(value)]);
}

fn path_label(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
}

fn to_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}
