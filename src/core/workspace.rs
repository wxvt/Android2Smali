use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::config::ENV_WORK_DIR;
use crate::core::error::{AppError, AppResult};

static JOB_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Isolated temporary workspace for a single conversion job.
pub struct Workspace {
    root: PathBuf,
    keep: bool,
}

impl Workspace {
    pub fn create(keep: bool) -> AppResult<Self> {
        let base = work_base_dir()?;
        fs::create_dir_all(&base).map_err(|err| AppError::io(&base, err))?;

        let root = create_unique_job_dir(&base)?;
        let workspace = Self { root, keep };
        tracing::debug!(workspace = %workspace.root.display(), "created workspace");
        if keep {
            tracing::info!(workspace = %workspace.root.display(), "keeping intermediates");
        }
        Ok(workspace)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_kept(&self) -> bool {
        self.keep
    }

    pub fn subdir(&self, name: &str) -> AppResult<PathBuf> {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir).map_err(|err| AppError::io(&dir, err))?;
        Ok(dir)
    }

    pub fn classes_dir(&self) -> AppResult<PathBuf> {
        self.subdir("classes")
    }

    pub fn dex_dir(&self) -> AppResult<PathBuf> {
        self.subdir("dex")
    }

    pub fn smali_dir(&self) -> AppResult<PathBuf> {
        self.subdir("smali")
    }

    /// Consumes the workspace without deleting it and returns its path.
    pub fn keep(mut self) -> PathBuf {
        self.keep = true;
        self.root.clone()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

fn work_base_dir() -> AppResult<PathBuf> {
    if let Ok(value) = std::env::var(ENV_WORK_DIR)
        && !value.trim().is_empty()
    {
        return Ok(PathBuf::from(value));
    }
    let current = std::env::current_dir().map_err(|err| AppError::io(".", err))?;
    Ok(current.join(".Android2Smali").join("work"))
}

fn create_unique_job_dir(base: &Path) -> AppResult<PathBuf> {
    let pid = std::process::id();
    for _ in 0..64 {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let counter = JOB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("job-{millis}-{pid}-{counter}");
        let dir = base.join(name);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(AppError::io(&dir, err)),
        }
    }
    Err(AppError::Workspace {
        message: format!(
            "unable to create a unique job directory under `{}`",
            base.display()
        ),
    })
}
