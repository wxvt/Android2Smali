use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::toolchain::join_classpath;
use crate::toolchain::process::{ProcessOutput, ProcessRunner, ProcessSpec};

pub struct KotlinCompiler {
    pub kotlinc: PathBuf,
}

impl KotlinCompiler {
    pub fn new(kotlinc: PathBuf) -> Self {
        Self { kotlinc }
    }

    /// Invokes kotlinc to compile Kotlin sources into JVM `.class` files.
    pub async fn compile(
        &self,
        runner: &ProcessRunner,
        sources: &[PathBuf],
        classpath: &[PathBuf],
        destination: &Path,
        jvm_target: &str,
    ) -> AppResult<ProcessOutput> {
        if sources.is_empty() {
            return Err(AppError::invalid_arguments(
                "at least one Kotlin source file is required",
            ));
        }
        std::fs::create_dir_all(destination).map_err(|err| AppError::io(destination, err))?;

        let mut args: Vec<OsString> = Vec::new();
        args.push(OsString::from("-d"));
        args.push(destination.as_os_str().to_os_string());
        if !classpath.is_empty() {
            args.push(OsString::from("-classpath"));
            args.push(join_classpath(classpath, "kotlinc")?);
        }
        args.push(OsString::from("-jvm-target"));
        args.push(OsString::from(jvm_target));
        for source in sources {
            args.push(source.as_os_str().to_os_string());
        }

        let spec =
            ProcessSpec::new("Kotlin compilation", "kotlinc", self.kotlinc.clone()).args(args);
        let output = runner.run(spec).await?;
        output.ensure_success()?;
        Ok(output)
    }
}
