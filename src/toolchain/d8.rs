use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::android::sdk::AndroidSdk;
use crate::core::config::Config;
use crate::core::error::{AppError, AppResult};
use crate::output::writer::validate_dex_output;
use crate::toolchain::process::{ProcessRunner, ProcessSpec};
use crate::toolchain::{D8_HINT, ToolForm, invocation, resolve_tool};

/// Resolves D8 from explicit configuration or from the selected Android Build Tools.
pub fn resolve_d8(config: &Config) -> AppResult<ToolForm> {
    if let Some(value) = config.tools.d8.as_deref() {
        return resolve_tool(value, "d8", D8_HINT);
    }

    let sdk = AndroidSdk::discover(config.android.sdk.as_deref())?;
    if let Some(requested) = config.android.build_tools.as_deref() {
        let build_tools = sdk.resolve_build_tools(Some(requested))?;
        return find_d8_in_dir(&build_tools.directory).ok_or_else(|| AppError::ToolNotFound {
            tool: "d8".to_string(),
            guidance: format!(
                "D8 was not found in build-tools `{}`. {D8_HINT}",
                build_tools.directory.display()
            ),
        });
    }

    let build_tools = sdk.list_build_tools()?;
    if build_tools.is_empty() {
        return Err(AppError::MissingDependency {
            tool: "build-tools".to_string(),
            reason: format!(
                "no build-tools versions were found in `{}`",
                sdk.build_tools_dir().display()
            ),
            guidance: format!("Install one with: sdkmanager \"build-tools;35.0.0\". {D8_HINT}"),
        });
    }
    for tool in &build_tools {
        if let Some(form) = find_d8_in_dir(&tool.directory) {
            return Ok(form);
        }
    }
    Err(AppError::ToolNotFound {
        tool: "d8".to_string(),
        guidance: format!(
            "D8 was not found in any installed Build Tools under `{}`. {D8_HINT}",
            sdk.root().display()
        ),
    })
}

/// Locates D8 within an installed Build Tools directory.
pub fn find_d8_in_dir(dir: &Path) -> Option<ToolForm> {
    let candidates: &[&str] = if cfg!(windows) {
        &["d8.bat", "d8.cmd", "d8.exe", "d8"]
    } else {
        &["d8", "d8.bat", "d8.cmd"]
    };
    for candidate in candidates {
        let path = dir.join(candidate);
        if path.is_file() {
            return Some(ToolForm::Executable(path));
        }
    }
    let jar = dir.join("lib").join("d8.jar");
    if jar.is_file() {
        return Some(ToolForm::Jar(jar));
    }
    None
}

pub struct D8Tool {
    pub form: ToolForm,
    pub java: Option<PathBuf>,
}

impl D8Tool {
    pub fn new(form: ToolForm, java: Option<PathBuf>) -> Self {
        Self { form, java }
    }

    /// Converts program inputs (`.class`, `.jar`, `.dex`) into fresh DEX files.
    pub async fn dex(
        &self,
        runner: &ProcessRunner,
        program_inputs: &[PathBuf],
        libraries: &[PathBuf],
        min_api: u32,
        output_dir: &Path,
    ) -> AppResult<Vec<PathBuf>> {
        if program_inputs.is_empty() {
            return Err(AppError::invalid_arguments(
                "D8 requires at least one program input",
            ));
        }
        for input in program_inputs.iter().chain(libraries.iter()) {
            if !input.exists() {
                return Err(AppError::InvalidInput {
                    path: input.clone(),
                    reason: "D8 input or library path does not exist".to_string(),
                });
            }
        }

        std::fs::create_dir_all(output_dir).map_err(|err| AppError::io(output_dir, err))?;
        clear_dex_files(output_dir)?;

        let mut args: Vec<OsString> = vec![
            OsString::from("--release"),
            OsString::from("--min-api"),
            OsString::from(min_api.to_string()),
            OsString::from("--output"),
            output_dir.as_os_str().to_os_string(),
        ];
        for library in libraries {
            args.push(OsString::from("--lib"));
            args.push(library.as_os_str().to_os_string());
        }
        for input in program_inputs {
            args.push(input.as_os_str().to_os_string());
        }

        let (program, full_args) = invocation(
            &self.form,
            self.java.as_deref(),
            "d8",
            args,
            Some("com.android.tools.r8.D8"),
        )?;
        let spec = ProcessSpec::new("D8 dexing", "d8", program).args(full_args);
        let output = runner.run(spec).await?;
        output.ensure_success()?;

        let dex_files = collect_dex_files(output_dir)?;
        if dex_files.is_empty() {
            return Err(AppError::InvalidOutput {
                path: output_dir.to_path_buf(),
                reason: "D8 reported success but produced no `.dex` files".to_string(),
            });
        }
        for dex in &dex_files {
            validate_dex_output(dex)?;
        }
        tracing::debug!(
            output = %output_dir.display(),
            dex_files = ?dex_files
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>(),
            "D8 output validated"
        );
        Ok(dex_files)
    }
}

fn clear_dex_files(dir: &Path) -> AppResult<()> {
    let entries = std::fs::read_dir(dir).map_err(|err| AppError::io(dir, err))?;
    for entry in entries {
        let entry = entry.map_err(|err| AppError::io(dir, err))?;
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
        {
            std::fs::remove_file(&path).map_err(|err| AppError::io(&path, err))?;
        }
    }
    Ok(())
}

fn collect_dex_files(dir: &Path) -> AppResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|err| AppError::io(dir, err))?;
    for entry in entries {
        let entry = entry.map_err(|err| AppError::io(dir, err))?;
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
        {
            files.push(path);
        }
    }
    files.sort_by_key(|path| dex_index(path));
    Ok(files)
}

fn dex_index(path: &Path) -> u64 {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return u64::MAX;
    };
    if name.eq_ignore_ascii_case("classes.dex") {
        return 1;
    }
    let lower = name.to_ascii_lowercase();
    if let Some(middle) = lower
        .strip_prefix("classes")
        .and_then(|rest| rest.strip_suffix(".dex"))
        && let Ok(index) = middle.parse::<u64>()
    {
        return index;
    }
    u64::MAX
}
