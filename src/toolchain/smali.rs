use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::output::writer::validate_dex_output;
use crate::toolchain::process::{ProcessRunner, ProcessSpec};
use crate::toolchain::{ToolForm, invocation};

pub struct SmaliTool {
    pub form: ToolForm,
    pub java: Option<PathBuf>,
}

impl SmaliTool {
    pub fn new(form: ToolForm, java: Option<PathBuf>) -> Self {
        Self { form, java }
    }

    /// Assembles a directory of Smali files into a DEX file.
    pub async fn assemble(
        &self,
        runner: &ProcessRunner,
        input_dir: &Path,
        output_dex: &Path,
    ) -> AppResult<()> {
        if !input_dir.is_dir() {
            return Err(AppError::InvalidInput {
                path: input_dir.to_path_buf(),
                reason: "Smali input must be an existing directory".to_string(),
            });
        }
        if let Some(parent) = output_dex.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
        }
        if output_dex.exists() {
            if output_dex.is_dir() {
                return Err(AppError::InvalidOutput {
                    path: output_dex.to_path_buf(),
                    reason: "expected a DEX file path but found a directory".to_string(),
                });
            }
            std::fs::remove_file(output_dex).map_err(|err| AppError::io(output_dex, err))?;
        }

        let args: Vec<OsString> = vec![
            OsString::from("assemble"),
            OsString::from("-o"),
            output_dex.as_os_str().to_os_string(),
            input_dir.as_os_str().to_os_string(),
        ];
        let (program, full_args) =
            invocation(&self.form, self.java.as_deref(), "smali", args, None)?;
        let spec = ProcessSpec::new("Smali assembly", "smali", program).args(full_args);
        let output = runner.run(spec).await?;
        output.ensure_success()?;
        if let Err(err) = validate_dex_output(output_dex) {
            // Some smali releases report parse errors but still exit with status 0,
            // so treat missing/invalid DEX output as a tool failure with diagnostics.
            if !output.stdout.trim().is_empty() || !output.stderr.trim().is_empty() {
                return Err(AppError::tool_failed(
                    "Smali assembly",
                    "smali",
                    output.exit_code,
                    &output.stdout,
                    &output.stderr,
                ));
            }
            return Err(AppError::InvalidOutput {
                path: output_dex.to_path_buf(),
                reason: format!("smali did not produce a valid DEX file: {err}"),
            });
        }
        tracing::debug!(output = %output_dex.display(), "Smali assembly produced DEX");
        Ok(())
    }
}
