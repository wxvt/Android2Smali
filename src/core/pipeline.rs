use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use walkdir::WalkDir;

use crate::android::platform::Platform;
use crate::android::sable::{highest_vendor_platform, resolve_vendor_platform};
use crate::android::sdk::AndroidSdk;
use crate::core::config::Config;
use crate::core::error::{AppError, AppResult};
use crate::core::paths::project_root;
use crate::core::workspace::Workspace;
use crate::output::writer::{
    OutputMetadata, clear_conversion_output, copy_dir_recursive, prepare_apk_decode_output,
    sanitize_relative_subpath, validate_apk_input, validate_dex_input, validate_dex_output,
    validate_smali_input, validate_smali_tree, write_metadata,
};
use crate::toolchain::apktool::ApktoolTool;
use crate::toolchain::baksmali::BaksmaliTool;
use crate::toolchain::d8::{D8Tool, resolve_d8};
use crate::toolchain::java::JavaCompiler;
use crate::toolchain::kotlin::KotlinCompiler;
use crate::toolchain::process::ProcessRunner;
use crate::toolchain::smali::SmaliTool;
use crate::toolchain::{
    jvm_target_for_release, resolve_apktool, resolve_baksmali, resolve_java, resolve_javac,
    resolve_kotlin_stdlib, resolve_kotlinc, resolve_smali,
};

#[derive(Debug, Clone, Default)]
pub struct PipelineOptions {
    pub output: PathBuf,
    pub platform: Option<String>,
    pub min_api: Option<u32>,
    pub classpath: Vec<PathBuf>,
    pub keep_intermediates: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PipelineReport {
    pub success: bool,
    pub pipeline: String,
    pub output: PathBuf,
    pub metadata: OutputMetadata,
    pub workspace: Option<PathBuf>,
}

pub struct Pipeline<'a> {
    pub config: &'a Config,
    pub runner: &'a ProcessRunner,
}

impl<'a> Pipeline<'a> {
    pub fn new(config: &'a Config, runner: &'a ProcessRunner) -> Self {
        Self { config, runner }
    }

    pub async fn kotlin(
        &self,
        sources: &[PathBuf],
        options: &PipelineOptions,
    ) -> AppResult<PipelineReport> {
        validate_source_files(sources, "kt", "Kotlin")?;
        tracing::info!(
            "Kotlin -> Smali: {} source file(s), output `{}`",
            sources.len(),
            options.output.display()
        );
        let min_api = self.effective_min_api(options);
        let platform = self.resolve_platform_or_default(options.platform.as_deref())?;
        let libraries = compile_classpath(&options.classpath, &platform)?;
        let keep = self.keep_intermediates(options);

        let kotlinc = resolve_kotlinc(self.config)?;
        let stdlib = if self.config.build.include_kotlin_stdlib {
            Some(resolve_kotlin_stdlib(self.config, &kotlinc)?)
        } else {
            None
        };
        let d8_form = resolve_d8(self.config)?;
        let baksmali_form = resolve_baksmali(self.config)?;
        let java = resolve_java(self.config).ok();

        let workspace = Workspace::create(keep)?;
        let classes_dir = workspace.classes_dir()?;
        tracing::info!(
            "[1/4] Compiling {} Kotlin source file(s) with kotlinc (JVM target {})",
            sources.len(),
            jvm_target_for_release(self.config.build.java_release)
        );
        let compiler = KotlinCompiler::new(kotlinc);
        let jvm_target = jvm_target_for_release(self.config.build.java_release);
        compiler
            .compile(self.runner, sources, &libraries, &classes_dir, &jvm_target)
            .await?;

        let mut program_inputs = collect_class_files(&classes_dir)?;
        tracing::debug!(
            class_files = program_inputs.len(),
            include_kotlin_stdlib = stdlib.is_some(),
            "Kotlin compilation produced class files"
        );
        if let Some(stdlib) = stdlib {
            program_inputs.push(stdlib);
        }

        let dex_dir = workspace.dex_dir()?;
        tracing::info!("[2/4] Converting JVM bytecode to DEX with D8 (min API {min_api})");
        let d8 = D8Tool::new(d8_form, java.clone());
        let dex_files = d8
            .dex(self.runner, &program_inputs, &libraries, min_api, &dex_dir)
            .await?;

        let smali_dir = workspace.smali_dir()?;
        tracing::info!(
            "[3/4] Disassembling {} DEX file(s) into Smali with baksmali",
            dex_files.len()
        );
        let baksmali = BaksmaliTool::new(baksmali_form, java);
        baksmali
            .disassemble(self.runner, &dex_files, &smali_dir)
            .await?;

        tracing::info!(
            "[4/4] Writing Smali, DEX, and metadata to `{}`",
            options.output.display()
        );
        let mut metadata = OutputMetadata::new("kotlin", sources);
        metadata.platform = platform.map(|platform| platform.name);
        metadata.min_api = Some(min_api);
        publish_smali_and_dex(&options.output, Some(&smali_dir), &dex_files, &mut metadata)?;
        finish_report("kotlin", &options.output, metadata, workspace, keep)
    }

    pub async fn java(
        &self,
        sources: &[PathBuf],
        options: &PipelineOptions,
    ) -> AppResult<PipelineReport> {
        validate_source_files(sources, "java", "Java")?;
        tracing::info!(
            "Java -> Smali: {} source file(s), output `{}`",
            sources.len(),
            options.output.display()
        );
        let min_api = self.effective_min_api(options);
        let platform = self.resolve_platform_or_default(options.platform.as_deref())?;
        let libraries = compile_classpath(&options.classpath, &platform)?;
        let keep = self.keep_intermediates(options);

        let javac = resolve_javac(self.config)?;
        let d8_form = resolve_d8(self.config)?;
        let baksmali_form = resolve_baksmali(self.config)?;
        let java = resolve_java(self.config).ok();

        let workspace = Workspace::create(keep)?;
        let classes_dir = workspace.classes_dir()?;
        tracing::info!(
            "[1/4] Compiling {} Java source file(s) with javac (--release {})",
            sources.len(),
            self.config.build.java_release
        );
        let compiler = JavaCompiler::new(javac);
        compiler
            .compile(
                self.runner,
                sources,
                &libraries,
                &classes_dir,
                self.config.build.java_release,
            )
            .await?;

        let program_inputs = collect_class_files(&classes_dir)?;
        tracing::debug!(
            class_files = program_inputs.len(),
            "Java compilation produced class files"
        );

        let dex_dir = workspace.dex_dir()?;
        tracing::info!("[2/4] Converting JVM bytecode to DEX with D8 (min API {min_api})");
        let d8 = D8Tool::new(d8_form, java.clone());
        let dex_files = d8
            .dex(self.runner, &program_inputs, &libraries, min_api, &dex_dir)
            .await?;

        let smali_dir = workspace.smali_dir()?;
        tracing::info!(
            "[3/4] Disassembling {} DEX file(s) into Smali with baksmali",
            dex_files.len()
        );
        let baksmali = BaksmaliTool::new(baksmali_form, java);
        baksmali
            .disassemble(self.runner, &dex_files, &smali_dir)
            .await?;

        tracing::info!(
            "[4/4] Writing Smali, DEX, and metadata to `{}`",
            options.output.display()
        );
        let mut metadata = OutputMetadata::new("java", sources);
        metadata.platform = platform.map(|platform| platform.name);
        metadata.min_api = Some(min_api);
        publish_smali_and_dex(&options.output, Some(&smali_dir), &dex_files, &mut metadata)?;
        finish_report("java", &options.output, metadata, workspace, keep)
    }

    pub async fn bytecode(
        &self,
        inputs: &[PathBuf],
        options: &PipelineOptions,
    ) -> AppResult<PipelineReport> {
        let program_inputs = prepare_bytecode_inputs(inputs)?;
        tracing::info!(
            "Bytecode -> Smali: {} input(s), output `{}`",
            inputs.len(),
            options.output.display()
        );
        let min_api = self.effective_min_api(options);
        let platform = self.resolve_platform_or_default(options.platform.as_deref())?;
        let libraries = compile_classpath(&options.classpath, &platform)?;
        let keep = self.keep_intermediates(options);

        let d8_form = resolve_d8(self.config)?;
        let baksmali_form = resolve_baksmali(self.config)?;
        let java = resolve_java(self.config).ok();

        let workspace = Workspace::create(keep)?;
        let dex_dir = workspace.dex_dir()?;
        tracing::info!("[1/3] Converting bytecode to DEX with D8 (min API {min_api})");
        let d8 = D8Tool::new(d8_form, java.clone());
        let dex_files = d8
            .dex(self.runner, &program_inputs, &libraries, min_api, &dex_dir)
            .await?;

        let smali_dir = workspace.smali_dir()?;
        tracing::info!(
            "[2/3] Disassembling {} DEX file(s) into Smali with baksmali",
            dex_files.len()
        );
        let baksmali = BaksmaliTool::new(baksmali_form, java);
        baksmali
            .disassemble(self.runner, &dex_files, &smali_dir)
            .await?;

        tracing::info!(
            "[3/3] Writing Smali, DEX, and metadata to `{}`",
            options.output.display()
        );
        let mut metadata = OutputMetadata::new("bytecode", inputs);
        metadata.platform = platform.map(|platform| platform.name);
        metadata.min_api = Some(min_api);
        publish_smali_and_dex(&options.output, Some(&smali_dir), &dex_files, &mut metadata)?;
        finish_report("bytecode", &options.output, metadata, workspace, keep)
    }

    pub async fn dex(
        &self,
        inputs: &[PathBuf],
        options: &PipelineOptions,
    ) -> AppResult<PipelineReport> {
        let dex_inputs = expand_dex_inputs(inputs)?;
        tracing::info!(
            "DEX -> Smali: {} input path(s), output `{}`",
            inputs.len(),
            options.output.display()
        );
        let keep = self.keep_intermediates(options);
        let baksmali_form = resolve_baksmali(self.config)?;
        let java = resolve_java(self.config).ok();

        let workspace = Workspace::create(keep)?;
        let dex_dir = workspace.dex_dir()?;
        tracing::info!(
            "[1/3] Validating and staging {} DEX file(s)",
            dex_inputs.len()
        );
        let staged = stage_dex_inputs(&dex_inputs, &dex_dir)?;

        let smali_dir = workspace.smali_dir()?;
        tracing::info!(
            "[2/3] Disassembling {} DEX file(s) into Smali with baksmali",
            staged.len()
        );
        let baksmali = BaksmaliTool::new(baksmali_form, java);
        baksmali
            .disassemble(self.runner, &staged, &smali_dir)
            .await?;

        tracing::info!(
            "[3/3] Writing Smali, DEX, and metadata to `{}`",
            options.output.display()
        );
        let mut metadata = OutputMetadata::new("dex", inputs);
        publish_smali_and_dex(&options.output, Some(&smali_dir), &staged, &mut metadata)?;
        finish_report("dex", &options.output, metadata, workspace, keep)
    }

    pub async fn smali(
        &self,
        input_dir: &Path,
        options: &PipelineOptions,
    ) -> AppResult<PipelineReport> {
        validate_smali_input(input_dir)?;
        tracing::info!(
            "Smali -> DEX: `{}` -> `{}`",
            input_dir.display(),
            options.output.display()
        );
        let smali_form = resolve_smali(self.config)?;
        let java = resolve_java(self.config).ok();
        let keep = self.keep_intermediates(options);

        let workspace = Workspace::create(keep)?;
        let dex_dir = workspace.dex_dir()?;
        let output_dex = dex_dir.join("classes.dex");
        tracing::info!("[1/2] Assembling Smali files with smali");
        let tool = SmaliTool::new(smali_form, java);
        tool.assemble(self.runner, input_dir, &output_dex).await?;

        tracing::info!("[2/2] Writing DEX output to `{}`", options.output.display());
        let mut metadata = OutputMetadata::new("smali", &[input_dir.to_path_buf()]);
        if is_dex_file_output(&options.output) {
            publish_direct_dex(&options.output, &output_dex)?;
            metadata.dex_files = vec![options.output.display().to_string()];
        } else {
            publish_smali_and_dex(&options.output, None, &[output_dex], &mut metadata)?;
        }
        finish_report("smali", &options.output, metadata, workspace, keep)
    }

    pub async fn apk_decode(&self, input: &Path, output: &Path) -> AppResult<PipelineReport> {
        validate_apk_input(input)?;
        tracing::info!(
            "APK decode: `{}` -> `{}`",
            input.display(),
            output.display()
        );
        let apktool_form = resolve_apktool(self.config)?;
        let java = resolve_java(self.config).ok();
        prepare_apk_decode_output(output)?;

        tracing::info!("[1/2] Decoding APK with Apktool");
        let tool = ApktoolTool::new(apktool_form, java);
        tool.decode(self.runner, input, output).await?;

        tracing::info!("[2/2] Verifying decoded project");
        if !output.is_dir() || !output.join("AndroidManifest.xml").is_file() {
            return Err(AppError::InvalidOutput {
                path: output.to_path_buf(),
                reason: "Apktool did not produce a decoded AndroidManifest.xml".to_string(),
            });
        }
        if !output.join("apktool.yml").is_file() {
            return Err(AppError::InvalidOutput {
                path: output.to_path_buf(),
                reason: "Apktool did not produce apktool.yml".to_string(),
            });
        }
        tracing::info!("APK decode finished: output at `{}`", output.display());

        let metadata = OutputMetadata::new("apk-decode", &[input.to_path_buf()]);
        Ok(PipelineReport {
            success: true,
            pipeline: "apk-decode".to_string(),
            output: output.to_path_buf(),
            metadata,
            workspace: None,
        })
    }

    pub async fn apk_build(
        &self,
        input_dir: &Path,
        output: Option<&Path>,
    ) -> AppResult<PipelineReport> {
        if !input_dir.is_dir() {
            return Err(AppError::InvalidInput {
                path: input_dir.to_path_buf(),
                reason: "decoded project must be an existing directory".to_string(),
            });
        }
        let apktool_form = resolve_apktool(self.config)?;
        let java = resolve_java(self.config).ok();
        let output_path = match output {
            Some(path) => path.to_path_buf(),
            None => default_apk_output(input_dir),
        };
        tracing::info!(
            "APK rebuild: `{}` -> `{}`",
            input_dir.display(),
            output_path.display()
        );

        tracing::info!("[1/2] Rebuilding APK with Apktool");
        let tool = ApktoolTool::new(apktool_form, java);
        tool.build(self.runner, input_dir, &output_path).await?;

        tracing::info!("[2/2] Rebuilt APK verified at `{}`", output_path.display());
        let metadata = OutputMetadata::new("apk-build", &[input_dir.to_path_buf()]);
        Ok(PipelineReport {
            success: true,
            pipeline: "apk-build".to_string(),
            output: output_path,
            metadata,
            workspace: None,
        })
    }

    fn effective_min_api(&self, options: &PipelineOptions) -> u32 {
        options.min_api.unwrap_or(self.config.build.min_api)
    }

    fn keep_intermediates(&self, options: &PipelineOptions) -> bool {
        options.keep_intermediates || self.config.build.keep_intermediates
    }

    fn resolve_platform_or_default(&self, requested: Option<&str>) -> AppResult<Option<Platform>> {
        resolve_platform_or_default(self.config, requested)
    }
}

/// Resolves the compile-time Android platform.
///
/// Ambient/configured SDK platforms win, then project-local managed SDK
/// components, then vendored `vendor/AndroidSDKPlatforms/API_N/android.jar`
/// APIs as a lightweight fallback for Kotlin-to-Smali work.
pub(crate) fn resolve_platform_or_default(
    config: &Config,
    requested: Option<&str>,
) -> AppResult<Option<Platform>> {
    let requested = requested.or(config.android.platform.as_deref());
    let root = project_root();
    if let Some(requested) = requested {
        match AndroidSdk::discover(config.android.sdk.as_deref())
            .and_then(|sdk| sdk.resolve_platform(requested))
        {
            Ok(platform) => {
                tracing::debug!(platform = %platform.name, android_jar = %platform.android_jar.display(), "resolved Android platform");
                return Ok(Some(platform));
            }
            Err(err) => {
                if let Some(platform) = resolve_vendor_platform(&root, requested) {
                    tracing::debug!(platform = %platform.name, android_jar = %platform.android_jar.display(), "resolved vendored Android platform");
                    return Ok(Some(platform));
                }
                return Err(err);
            }
        }
    }

    match AndroidSdk::discover(config.android.sdk.as_deref()) {
        Ok(sdk) => match sdk.latest_platform() {
            Ok(platform) => {
                tracing::debug!(platform = %platform.name, android_jar = %platform.android_jar.display(), "auto-selected latest Android platform");
                return Ok(Some(platform));
            }
            Err(err) => {
                tracing::debug!(error = %err, "no installed SDK platform; checking vendored Android APIs");
            }
        },
        Err(err) => {
            tracing::debug!(error = %err, "Android SDK unavailable; checking vendored Android APIs");
        }
    }

    match highest_vendor_platform(&root) {
        Some(platform) => {
            tracing::debug!(platform = %platform.name, android_jar = %platform.android_jar.display(), "using vendored Android platform as API support");
            Ok(Some(platform))
        }
        None => Ok(None),
    }
}

fn finish_report(
    pipeline: &str,
    output: &Path,
    metadata: OutputMetadata,
    workspace: Workspace,
    keep: bool,
) -> AppResult<PipelineReport> {
    tracing::info!(
        "{} finished: {} DEX file(s), {} Smali file(s), output `{}`",
        pipeline,
        metadata.dex_files.len(),
        metadata.smali_file_count.unwrap_or(0),
        output.display()
    );
    let workspace_path = if keep {
        let path = workspace.keep();
        tracing::debug!(workspace = %path.display(), "keeping intermediate workspace");
        Some(path)
    } else {
        None
    };
    Ok(PipelineReport {
        success: true,
        pipeline: pipeline.to_string(),
        output: output.to_path_buf(),
        metadata,
        workspace: workspace_path,
    })
}

pub(crate) fn validate_source_files(
    sources: &[PathBuf],
    extension: &str,
    label: &str,
) -> AppResult<()> {
    if sources.is_empty() {
        return Err(AppError::invalid_arguments(format!(
            "at least one {label} source file is required"
        )));
    }
    for source in sources {
        if !source.is_file() {
            return Err(AppError::InvalidInput {
                path: source.clone(),
                reason: "source file does not exist or is not a regular file".to_string(),
            });
        }
        let matches = source
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension));
        if !matches {
            return Err(AppError::InvalidInput {
                path: source.clone(),
                reason: format!("expected a {label} source file (.{extension})"),
            });
        }
    }
    Ok(())
}

pub(crate) fn compile_classpath(
    user_classpath: &[PathBuf],
    platform: &Option<Platform>,
) -> AppResult<Vec<PathBuf>> {
    let mut classpath = Vec::new();
    if let Some(platform) = platform {
        classpath.push(platform.android_jar.clone());
    }
    for entry in user_classpath {
        if !entry.exists() {
            return Err(AppError::InvalidInput {
                path: entry.clone(),
                reason: "classpath entry does not exist".to_string(),
            });
        }
        classpath.push(entry.clone());
    }
    Ok(classpath)
}

pub(crate) fn collect_class_files(classes_dir: &Path) -> AppResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(classes_dir).follow_links(false) {
        let entry = entry.map_err(|err| {
            AppError::Other(format!(
                "failed to inspect compiler output `{}`: {err}",
                classes_dir.display()
            ))
        })?;
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("class"))
        {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    if files.is_empty() {
        return Err(AppError::InvalidOutput {
            path: classes_dir.to_path_buf(),
            reason: "compiler reported success but produced no `.class` files".to_string(),
        });
    }
    Ok(files)
}

fn prepare_bytecode_inputs(inputs: &[PathBuf]) -> AppResult<Vec<PathBuf>> {
    if inputs.is_empty() {
        return Err(AppError::invalid_arguments(
            "at least one bytecode input (.jar, .class, .zip, or class directory) is required",
        ));
    }
    let mut program_inputs = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut class_files = Vec::new();
            for entry in WalkDir::new(input).follow_links(false) {
                let entry = entry.map_err(|err| {
                    AppError::Other(format!("failed to inspect `{}`: {err}", input.display()))
                })?;
                if entry.file_type().is_file()
                    && entry
                        .path()
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("class"))
                {
                    class_files.push(entry.path().to_path_buf());
                }
            }
            if class_files.is_empty() {
                return Err(AppError::InvalidInput {
                    path: input.clone(),
                    reason: "directory contains no `.class` files".to_string(),
                });
            }
            class_files.sort();
            program_inputs.extend(class_files);
        } else if input.is_file() {
            let ext = input
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext != "jar" && ext != "class" && ext != "zip" {
                return Err(AppError::InvalidInput {
                    path: input.clone(),
                    reason: "expected a .jar, .class, or .zip file; use the `dex` command for .dex input"
                        .to_string(),
                });
            }
            program_inputs.push(input.clone());
        } else {
            return Err(AppError::InvalidInput {
                path: input.clone(),
                reason: "input does not exist".to_string(),
            });
        }
    }
    Ok(program_inputs)
}

fn expand_dex_inputs(inputs: &[PathBuf]) -> AppResult<Vec<PathBuf>> {
    if inputs.is_empty() {
        return Err(AppError::invalid_arguments(
            "at least one DEX file or directory of DEX files is required",
        ));
    }
    let mut dex_files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut found = Vec::new();
            let entries = fs::read_dir(input).map_err(|err| AppError::io(input, err))?;
            for entry in entries {
                let entry = entry.map_err(|err| AppError::io(input, err))?;
                let path = entry.path();
                if path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
                {
                    found.push(path);
                }
            }
            found.sort();
            if found.is_empty() {
                return Err(AppError::InvalidInput {
                    path: input.clone(),
                    reason: "directory contains no `.dex` files".to_string(),
                });
            }
            for dex in found {
                validate_dex_input(&dex)?;
                dex_files.push(dex);
            }
        } else if input.is_file() {
            validate_dex_input(input)?;
            dex_files.push(input.clone());
        } else {
            return Err(AppError::InvalidInput {
                path: input.clone(),
                reason: "input does not exist".to_string(),
            });
        }
    }
    Ok(dex_files)
}

fn stage_dex_inputs(inputs: &[PathBuf], dex_dir: &Path) -> AppResult<Vec<PathBuf>> {
    let mut used_names = HashSet::new();
    let mut staged = Vec::new();
    for input in inputs {
        validate_dex_input(input)?;
        let desired = input
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("classes.dex");
        let name = unique_name(desired, &mut used_names);
        let dest = sanitize_relative_subpath(dex_dir, Path::new(&name))?;
        fs::copy(input, &dest).map_err(|err| AppError::io(&dest, err))?;
        validate_dex_output(&dest)?;
        staged.push(dest);
    }
    Ok(staged)
}

fn unique_name(desired: &str, used: &mut HashSet<String>) -> String {
    if used.insert(desired.to_string()) {
        return desired.to_string();
    }
    let path = Path::new(desired);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("classes");
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("dex");
    let mut counter = 2u32;
    loop {
        let candidate = format!("{stem}-{counter}.{ext}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        counter += 1;
    }
}

fn publish_smali_and_dex(
    output_dir: &Path,
    smali_src: Option<&Path>,
    dex_src: &[PathBuf],
    metadata: &mut OutputMetadata,
) -> AppResult<()> {
    clear_conversion_output(output_dir)?;

    if let Some(smali_src) = smali_src {
        let smali_dst = output_dir.join("smali");
        copy_dir_recursive(smali_src, &smali_dst)?;
        let count = validate_smali_tree(&smali_dst)?;
        metadata.smali_root = Some("smali".to_string());
        metadata.smali_file_count = Some(count);
    }

    let dex_dst_dir = output_dir.join("dex");
    fs::create_dir_all(&dex_dst_dir).map_err(|err| AppError::io(&dex_dst_dir, err))?;
    let mut used_names = HashSet::new();
    for dex in dex_src {
        validate_dex_output(dex)?;
        let desired = dex
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("classes.dex");
        let name = unique_name(desired, &mut used_names);
        let relative = Path::new("dex").join(&name);
        let dest = sanitize_relative_subpath(output_dir, &relative)?;
        fs::copy(dex, &dest).map_err(|err| AppError::io(&dest, err))?;
        validate_dex_output(&dest)?;
        metadata
            .dex_files
            .push(relative.to_string_lossy().replace('\\', "/"));
    }

    write_metadata(output_dir, metadata)?;
    Ok(())
}

fn publish_direct_dex(output_file: &Path, dex_src: &Path) -> AppResult<()> {
    validate_dex_output(dex_src)?;
    if output_file.exists() && output_file.is_dir() {
        return Err(AppError::InvalidOutput {
            path: output_file.to_path_buf(),
            reason: "expected a DEX file path but found a directory".to_string(),
        });
    }
    if let Some(parent) = output_file.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
    }
    if output_file.exists() {
        fs::remove_file(output_file).map_err(|err| AppError::io(output_file, err))?;
    }
    fs::copy(dex_src, output_file).map_err(|err| AppError::io(output_file, err))?;
    validate_dex_output(output_file)?;
    Ok(())
}

fn is_dex_file_output(output: &Path) -> bool {
    if output.is_dir() {
        return false;
    }
    output
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
}

fn default_apk_output(input_dir: &Path) -> PathBuf {
    let name = input_dir
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("decoded");
    let file_name = format!("{name}_rebuilt.apk");
    match input_dir.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(file_name),
        _ => PathBuf::from(file_name),
    }
}
