use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::output::writer::{validate_apk_input, validate_apk_output};
use crate::toolchain::process::{ProcessRunner, ProcessSpec};
use crate::toolchain::{ToolForm, invocation};

pub struct ApktoolTool {
    pub form: ToolForm,
    pub java: Option<PathBuf>,
}

impl ApktoolTool {
    pub fn new(form: ToolForm, java: Option<PathBuf>) -> Self {
        Self { form, java }
    }

    /// Decodes an APK into a directory using Apktool.
    pub async fn decode(
        &self,
        runner: &ProcessRunner,
        apk: &Path,
        output_dir: &Path,
    ) -> AppResult<()> {
        validate_apk_input(apk)?;
        if let Some(parent) = output_dir.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
        }

        let args: Vec<OsString> = vec![
            OsString::from("decode"),
            OsString::from("-f"),
            OsString::from("-o"),
            output_dir.as_os_str().to_os_string(),
            apk.as_os_str().to_os_string(),
        ];
        let (program, full_args) =
            invocation(&self.form, self.java.as_deref(), "apktool", args, None)?;
        let spec = ProcessSpec::new("APK decoding", "apktool", program).args(full_args);
        let output = runner.run(spec).await?;
        output.ensure_success()?;

        if !output_dir.is_dir()
            || !output_dir.join("AndroidManifest.xml").is_file()
            || !output_dir.join("apktool.yml").is_file()
        {
            let details = combined_output(&output.stdout, &output.stderr);
            let reason = if details.is_empty() {
                "Apktool did not produce AndroidManifest.xml and apktool.yml".to_string()
            } else {
                format!(
                    "Apktool did not produce a valid decoded project:\n--- apktool output ---\n{details}"
                )
            };
            return Err(AppError::InvalidOutput {
                path: output_dir.to_path_buf(),
                reason,
            });
        }
        Ok(())
    }

    /// Rebuilds a decoded Apktool project into an APK.
    pub async fn build(
        &self,
        runner: &ProcessRunner,
        input_dir: &Path,
        output_apk: &Path,
    ) -> AppResult<()> {
        if !input_dir.is_dir() {
            return Err(AppError::InvalidInput {
                path: input_dir.to_path_buf(),
                reason: "decoded project must be an existing directory".to_string(),
            });
        }
        if !input_dir.join("apktool.yml").is_file() {
            return Err(AppError::InvalidInput {
                path: input_dir.to_path_buf(),
                reason: "not a decoded Apktool project (missing `apktool.yml`)".to_string(),
            });
        }
        if output_apk.exists() && output_apk.is_dir() {
            return Err(AppError::InvalidOutput {
                path: output_apk.to_path_buf(),
                reason: "output path exists and is a directory".to_string(),
            });
        }
        if let Some(parent) = output_apk.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
        }
        if output_apk.exists() {
            std::fs::remove_file(output_apk).map_err(|err| AppError::io(output_apk, err))?;
        }

        let args: Vec<OsString> = vec![
            OsString::from("build"),
            OsString::from("-o"),
            output_apk.as_os_str().to_os_string(),
            input_dir.as_os_str().to_os_string(),
        ];
        let (program, full_args) =
            invocation(&self.form, self.java.as_deref(), "apktool", args, None)?;
        let spec = ProcessSpec::new("APK rebuild", "apktool", program).args(full_args);
        let output = runner.run(spec).await?;
        output.ensure_success()?;
        if let Err(err) = validate_apk_output(output_apk) {
            let details = combined_output(&output.stdout, &output.stderr);
            let reason = if details.is_empty() {
                format!("Apktool did not produce a valid APK: {err}")
            } else {
                format!(
                    "Apktool did not produce a valid APK: {err}\n--- apktool output ---\n{details}"
                )
            };
            return Err(AppError::InvalidOutput {
                path: output_apk.to_path_buf(),
                reason,
            });
        }
        Ok(())
    }
}

fn combined_output(stdout: &str, stderr: &str) -> String {
    let mut combined = String::new();
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(stderr.trim_end());
    }
    combined
}
