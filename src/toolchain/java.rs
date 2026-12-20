use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::core::error::{AppError, AppResult};
use crate::toolchain::join_classpath;
use crate::toolchain::process::{ProcessOutput, ProcessRunner, ProcessSpec};

pub struct JavaCompiler {
    pub javac: PathBuf,
}

impl JavaCompiler {
    pub fn new(javac: PathBuf) -> Self {
        Self { javac }
    }

    /// Invokes javac to compile Java sources into JVM `.class` files.
    pub async fn compile(
        &self,
        runner: &ProcessRunner,
        sources: &[PathBuf],
        classpath: &[PathBuf],
        destination: &Path,
        release: u32,
    ) -> AppResult<ProcessOutput> {
        if sources.is_empty() {
            return Err(AppError::invalid_arguments(
                "at least one Java source file is required",
            ));
        }
        std::fs::create_dir_all(destination).map_err(|err| AppError::io(destination, err))?;

        let mut args: Vec<OsString> = vec![
            OsString::from("-encoding"),
            OsString::from("UTF-8"),
            OsString::from("-d"),
            destination.as_os_str().to_os_string(),
            OsString::from("--release"),
            OsString::from(release.to_string()),
        ];
        if !classpath.is_empty() {
            args.push(OsString::from("-classpath"));
            args.push(join_classpath(classpath, "javac")?);
        }
        for source in sources {
            args.push(source.as_os_str().to_os_string());
        }

        let spec = ProcessSpec::new("Java compilation", "javac", self.javac.clone()).args(args);
        let output = runner.run(spec).await?;
        output.ensure_success()?;
        Ok(output)
    }
}
