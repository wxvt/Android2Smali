use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::core::config::Config;
use crate::core::error::{AppError, AppResult};
use crate::core::pipeline::{
    collect_class_files, compile_classpath, resolve_platform_or_default, validate_source_files,
};
use crate::core::workspace::Workspace;
use crate::toolchain::baksmali::BaksmaliTool;
use crate::toolchain::d8::{D8Tool, resolve_d8};
use crate::toolchain::kotlin::KotlinCompiler;
use crate::toolchain::process::ProcessRunner;
use crate::toolchain::{
    jvm_target_for_release, resolve_baksmali, resolve_java, resolve_kotlin_stdlib, resolve_kotlinc,
    resolve_launcher_java,
};

mod cache;

#[derive(Debug, Clone, Default)]
pub struct KotlinToSmaliOptions {
    pub platform: Option<String>,
    pub min_api: Option<u32>,
    pub classpath: Vec<PathBuf>,
    pub keep_intermediates: bool,
}

/// One translated Smali file, keyed by its path relative to the Smali root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslatedSmaliFile {
    pub path: String,
    pub contents: String,
}

/// Result of the lightweight Kotlin-to-Smali translation path.
///
/// Unlike the full `kotlin` pipeline, this does not create an output directory
/// or package DEX/metadata files; it returns the generated Smali in memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KotlinTranslation {
    pub success: bool,
    pub pipeline: String,
    pub platform: Option<String>,
    pub min_api: u32,
    pub files: Vec<TranslatedSmaliFile>,
    pub workspace: Option<PathBuf>,
    /// True when the result was served from the exact-input translation cache.
    #[serde(default)]
    pub cache_hit: bool,
}

impl KotlinTranslation {
    pub fn file(&self, path: &str) -> Option<&str> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.contents.as_str())
    }

    /// Concatenates translated Smali with a file-path header before each class.
    pub fn combined_smali(&self) -> String {
        let mut output = String::new();
        for (index, file) in self.files.iter().enumerate() {
            if index > 0 {
                output.push('\n');
            }
            output.push_str("// ");
            output.push_str(&file.path);
            output.push('\n');
            output.push_str(file.contents.trim_end());
            output.push('\n');
        }
        output
    }
}

/// Translates Kotlin source files into Smali text using the real upstream
/// `kotlinc`, D8, and Baksmali tools without publishing a full output tree.
///
/// The API resolves a compile-time Android platform from the configured SDK,
/// the managed SDK, or the project's vendored `vendor/AndroidSDKPlatforms`
/// JARs, and resolves the Kotlin compiler/stdlib from managed, vendored, or
/// ambient installations.
pub async fn translate_kotlin_to_smali(
    config: &Config,
    runner: &ProcessRunner,
    sources: &[PathBuf],
    options: &KotlinToSmaliOptions,
) -> AppResult<KotlinTranslation> {
    validate_source_files(sources, "kt", "Kotlin")?;
    let min_api = options.min_api.unwrap_or(config.build.min_api);
    if min_api == 0 {
        return Err(AppError::invalid_arguments(
            "minimum Android API level must be greater than 0",
        ));
    }
    tracing::info!(
        "Kotlin -> Smali live translation: {} source file(s), min API {min_api}",
        sources.len()
    );
    let platform = resolve_platform_or_default(config, options.platform.as_deref())?;
    let libraries = compile_classpath(&options.classpath, &platform)?;
    let keep = options.keep_intermediates || config.build.keep_intermediates;

    let kotlinc = resolve_kotlinc(config)?;
    let stdlib = if config.build.include_kotlin_stdlib {
        Some(resolve_kotlin_stdlib(config, &kotlinc)?)
    } else {
        None
    };
    let d8_form = resolve_d8(config)?;
    let baksmali_form = resolve_baksmali(config)?;
    let java = resolve_java(config).ok();
    let launcher_java = resolve_launcher_java();
    let jvm_target = jvm_target_for_release(config.build.java_release);

    // Exact-input cache: only reuse when no intermediate workspace must be kept.
    // Every source, platform/library byte, effective option, resolved tool, and
    // relevant environment value participates in the key.
    let cache_key = if !keep && cache::enabled() {
        match cache::compute_key(&cache::CacheKeyInputs {
            config,
            min_api,
            platform: platform.as_ref(),
            libraries: &libraries,
            sources,
            kotlinc: &kotlinc,
            stdlib: stdlib.as_deref(),
            d8: &d8_form,
            baksmali: &baksmali_form,
            java: java.as_deref(),
            launcher_java: launcher_java.as_deref(),
            jvm_target: &jvm_target,
        }) {
            Ok(key) => {
                if let Some(cached) = cache::load(&key) {
                    tracing::info!("Kotlin -> Smali live translation cache hit");
                    return Ok(cached);
                }
                tracing::debug!(cache_key = %key, "Kotlin -> Smali cache miss");
                Some(key)
            }
            Err(err) => {
                tracing::debug!(
                    error = %err,
                    "translation cache key unavailable; compiling without cache"
                );
                None
            }
        }
    } else {
        None
    };

    let workspace = Workspace::create(keep)?;
    let classes_dir = workspace.classes_dir()?;
    tracing::info!(
        "[1/3] Compiling {} Kotlin source file(s) with kotlinc (JVM target {})",
        sources.len(),
        jvm_target
    );
    let compiler = KotlinCompiler::new(kotlinc.clone());
    compiler
        .compile(runner, sources, &libraries, &classes_dir, &jvm_target)
        .await?;

    let mut program_inputs = collect_class_files(&classes_dir)?;
    if let Some(stdlib) = &stdlib {
        program_inputs.push(stdlib.clone());
    }

    let dex_dir = workspace.dex_dir()?;
    tracing::info!("[2/3] Converting bytecode to DEX with D8 (min API {min_api})");
    let d8 = D8Tool::new(d8_form.clone(), java.clone());
    let dex_files = d8
        .dex(runner, &program_inputs, &libraries, min_api, &dex_dir)
        .await?;

    let smali_dir = workspace.smali_dir()?;
    tracing::info!(
        "[3/3] Disassembling {} DEX file(s) into live Smali",
        dex_files.len()
    );
    let baksmali = BaksmaliTool::new(baksmali_form.clone(), java.clone());
    baksmali.disassemble(runner, &dex_files, &smali_dir).await?;

    let files = collect_smali_files(&smali_dir)?;
    let workspace_path = if keep { Some(workspace.keep()) } else { None };
    let platform_name = platform.as_ref().map(|platform| platform.name.clone());
    tracing::info!(
        "Kotlin -> Smali live translation produced {} file(s){}",
        files.len(),
        platform_name
            .as_deref()
            .map(|name| format!(" against {name}"))
            .unwrap_or_default()
    );

    let translation = KotlinTranslation {
        success: true,
        pipeline: "kotlin-smali-live".to_string(),
        platform: platform_name,
        min_api,
        files,
        workspace: workspace_path,
        cache_hit: false,
    };
    if let Some(key) = cache_key {
        match cache::compute_key(&cache::CacheKeyInputs {
            config,
            min_api,
            platform: platform.as_ref(),
            libraries: &libraries,
            sources,
            kotlinc: &kotlinc,
            stdlib: stdlib.as_deref(),
            d8: &d8_form,
            baksmali: &baksmali_form,
            java: java.as_deref(),
            launcher_java: launcher_java.as_deref(),
            jvm_target: &jvm_target,
        }) {
            Ok(current) if current == key => {
                if let Err(err) = cache::store(&key, &translation) {
                    tracing::debug!(
                        error = %err,
                        "translation succeeded but cache entry could not be written"
                    );
                }
            }
            Ok(_) => {
                tracing::debug!(
                    "translation inputs changed during compilation; skipping cache write"
                );
            }
            Err(err) => {
                tracing::debug!(
                    error = %err,
                    "could not revalidate translation inputs; skipping cache write"
                );
            }
        }
    }
    Ok(translation)
}

/// Translates in-memory Kotlin source text (kept live in the process) into Smali.
///
/// `source_name` must be a plain `.kt` file name with no directory components.
pub async fn translate_kotlin_source_to_smali(
    config: &Config,
    runner: &ProcessRunner,
    source_name: &str,
    source: &str,
    options: &KotlinToSmaliOptions,
) -> AppResult<KotlinTranslation> {
    let invalid = || AppError::InvalidInput {
        path: PathBuf::from(source_name),
        reason: "source name must be a plain .kt file name without directory components"
            .to_string(),
    };
    if source_name.is_empty()
        || source_name.contains('/')
        || source_name.contains('\\')
        || source_name.contains(':')
        || source_name == "."
        || source_name == ".."
        || !source_name.to_ascii_lowercase().ends_with(".kt")
    {
        return Err(invalid());
    }
    let temp = tempfile::tempdir().map_err(|err| {
        AppError::Other(format!(
            "failed to create temporary source directory for live translation: {err}"
        ))
    })?;
    let source_path = temp.path().join(source_name);
    fs::write(&source_path, source).map_err(|err| AppError::io(&source_path, err))?;
    translate_kotlin_to_smali(config, runner, &[source_path], options).await
}

fn collect_smali_files(smali_dir: &Path) -> AppResult<Vec<TranslatedSmaliFile>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(smali_dir).follow_links(false) {
        let entry = entry.map_err(|err| {
            AppError::Other(format!(
                "failed to inspect translated Smali in `{}`: {err}",
                smali_dir.display()
            ))
        })?;
        if !entry.file_type().is_file()
            || !entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("smali"))
        {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(smali_dir)
            .unwrap_or_else(|_| entry.path());
        let path = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let contents =
            fs::read_to_string(entry.path()).map_err(|err| AppError::io(entry.path(), err))?;
        files.push(TranslatedSmaliFile { path, contents });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if files.is_empty() {
        return Err(AppError::InvalidOutput {
            path: smali_dir.to_path_buf(),
            reason: "Kotlin translation produced no `.smali` files".to_string(),
        });
    }
    Ok(files)
}
