use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::output::writer::validate_dex_input;
use crate::toolchain::process::{ProcessRunner, ProcessSpec};
use crate::toolchain::{ToolForm, invocation};

pub struct BaksmaliTool {
    pub form: ToolForm,
    pub java: Option<PathBuf>,
}

impl BaksmaliTool {
    pub fn new(form: ToolForm, java: Option<PathBuf>) -> Self {
        Self { form, java }
    }

    /// Disassembles one or more DEX files into a Smali directory tree.
    pub async fn disassemble(
        &self,
        runner: &ProcessRunner,
        dex_files: &[PathBuf],
        output_dir: &Path,
    ) -> AppResult<()> {
        if dex_files.is_empty() {
            return Err(AppError::invalid_arguments(
                "at least one DEX file is required for disassembly",
            ));
        }
        for dex in dex_files {
            validate_dex_input(dex)?;
        }

        if output_dir.exists() {
            std::fs::remove_dir_all(output_dir).map_err(|err| AppError::io(output_dir, err))?;
        }
        std::fs::create_dir_all(output_dir).map_err(|err| AppError::io(output_dir, err))?;

        let total = dex_files.len();
        for (index, dex) in dex_files.iter().enumerate() {
            if total > 1 {
                tracing::info!(
                    "  Disassembling DEX {}/{}: `{}`",
                    index + 1,
                    total,
                    dex.display()
                );
            } else {
                tracing::debug!(dex = %dex.display(), "disassembling DEX file");
            }
            let args: Vec<OsString> = vec![
                OsString::from("disassemble"),
                OsString::from("-o"),
                output_dir.as_os_str().to_os_string(),
                dex.as_os_str().to_os_string(),
            ];
            let (program, full_args) =
                invocation(&self.form, self.java.as_deref(), "baksmali", args, None)?;
            let spec = ProcessSpec::new("DEX disassembly", "baksmali", program).args(full_args);
            let output = runner.run(spec).await?;
            output.ensure_success()?;
        }
        tracing::debug!(
            output = %output_dir.display(),
            dex_count = total,
            "DEX disassembly finished"
        );
        Ok(())
    }
}
