use std::path::{Path, PathBuf};

use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

/// Detailed diagnostics for a failed external tool invocation.
#[derive(Debug, Error)]
#[error("{stage} failed while running `{tool}`{exit_suffix}:\n{details}")]
pub struct ToolFailure {
    pub stage: String,
    pub tool: String,
    pub exit_code: Option<i32>,
    pub exit_suffix: String,
    pub details: String,
    pub stdout: String,
    pub stderr: String,
}

/// Detailed diagnostics for a timed-out external tool invocation.
#[derive(Debug, Error)]
#[error("{stage} timed out after {timeout_secs}s while running `{tool}`:\n{details}")]
pub struct ToolTimeout {
    pub stage: String,
    pub tool: String,
    pub timeout_secs: u64,
    pub details: String,
    pub stdout: String,
    pub stderr: String,
}

/// Structured application error with a stable exit code mapping.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    InvalidArguments(String),

    #[error("required tool `{tool}` was not found. {guidance}")]
    ToolNotFound { tool: String, guidance: String },

    #[error("tool `{tool}` at `{path}` is not usable: {reason}")]
    InvalidTool {
        tool: String,
        path: PathBuf,
        reason: String,
    },

    #[error("missing dependency for `{tool}`: {reason}. {guidance}")]
    MissingDependency {
        tool: String,
        reason: String,
        guidance: String,
    },

    #[error("failed to start `{tool}` ({executable}): {reason}")]
    ProcessSpawn {
        tool: String,
        executable: PathBuf,
        reason: String,
    },

    #[error("{0}")]
    ToolFailed(Box<ToolFailure>),

    #[error("{0}")]
    ToolTimeout(Box<ToolTimeout>),

    #[error("operation cancelled during {stage}")]
    Cancelled { stage: String },

    #[error("invalid input `{path}`: {reason}")]
    InvalidInput { path: PathBuf, reason: String },

    #[error("invalid output path `{path}`: {reason}")]
    InvalidOutput { path: PathBuf, reason: String },

    #[error("Android SDK not found: {reason}. {guidance}")]
    SdkNotFound { reason: String, guidance: String },

    #[error("{0}")]
    PrerequisitesMissing(String),

    #[error("Android platform `{requested}` is not available. Installed platforms: {available}")]
    PlatformNotFound {
        requested: String,
        available: String,
    },

    #[error("{message}")]
    Config {
        path: Option<PathBuf>,
        message: String,
    },

    #[error("workspace error: {message}")]
    Workspace { message: String },

    #[error("I/O error for `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{message}")]
    Install { message: String },

    #[error("{0}")]
    Other(String),
}

impl AppError {
    pub fn invalid_arguments(message: impl Into<String>) -> Self {
        AppError::InvalidArguments(message.into())
    }

    pub fn install(message: impl Into<String>) -> Self {
        AppError::Install {
            message: message.into(),
        }
    }

    /// Stable process exit code for scripting.
    pub fn exit_code(&self) -> u8 {
        match self {
            AppError::InvalidArguments(_) => 2,
            AppError::ToolNotFound { .. }
            | AppError::InvalidTool { .. }
            | AppError::MissingDependency { .. }
            | AppError::SdkNotFound { .. }
            | AppError::PrerequisitesMissing(_)
            | AppError::PlatformNotFound { .. }
            | AppError::Config { .. } => 3,
            AppError::ProcessSpawn { .. } | AppError::ToolFailed(_) | AppError::ToolTimeout(_) => 4,
            AppError::Cancelled { .. } => 130,
            AppError::InvalidInput { .. }
            | AppError::InvalidOutput { .. }
            | AppError::Workspace { .. }
            | AppError::Io { .. }
            | AppError::Install { .. }
            | AppError::Other(_) => 5,
        }
    }

    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        AppError::Io {
            path: path.into(),
            source,
        }
    }

    pub fn config(path: Option<&Path>, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        let message = match path {
            Some(path) => format!("configuration error ({}): {detail}", path.display()),
            None => format!("configuration error: {detail}"),
        };
        AppError::Config {
            path: path.map(Path::to_path_buf),
            message,
        }
    }

    pub fn tool_failed(
        stage: impl Into<String>,
        tool: impl Into<String>,
        exit_code: Option<i32>,
        stdout: &str,
        stderr: &str,
    ) -> Self {
        let exit_suffix = match exit_code {
            Some(code) => format!(" (exit code {code})"),
            None => " (terminated by signal)".to_string(),
        };
        AppError::ToolFailed(Box::new(ToolFailure {
            stage: stage.into(),
            tool: tool.into(),
            exit_code,
            exit_suffix,
            details: format_tool_details(stdout, stderr),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }))
    }

    pub fn tool_timeout(
        stage: impl Into<String>,
        tool: impl Into<String>,
        timeout_secs: u64,
        stdout: &str,
        stderr: &str,
    ) -> Self {
        AppError::ToolTimeout(Box::new(ToolTimeout {
            stage: stage.into(),
            tool: tool.into(),
            timeout_secs,
            details: format_tool_details(stdout, stderr),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }))
    }

    /// Short machine-readable error kind for `--json` mode.
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::InvalidArguments(_) => "invalid_arguments",
            AppError::ToolNotFound { .. } => "tool_not_found",
            AppError::InvalidTool { .. } => "invalid_tool",
            AppError::MissingDependency { .. } => "missing_dependency",
            AppError::ProcessSpawn { .. } => "process_spawn_failed",
            AppError::ToolFailed(_) => "tool_failed",
            AppError::ToolTimeout(_) => "tool_timeout",
            AppError::Cancelled { .. } => "cancelled",
            AppError::InvalidInput { .. } => "invalid_input",
            AppError::InvalidOutput { .. } => "invalid_output",
            AppError::SdkNotFound { .. } => "sdk_not_found",
            AppError::PrerequisitesMissing(_) => "prerequisites_missing",
            AppError::PlatformNotFound { .. } => "platform_not_found",
            AppError::Config { .. } => "config_error",
            AppError::Workspace { .. } => "workspace_error",
            AppError::Io { .. } => "io_error",
            AppError::Install { .. } => "install_error",
            AppError::Other(_) => "error",
        }
    }
}

fn format_tool_details(stdout: &str, stderr: &str) -> String {
    let mut details = String::new();
    if !stderr.trim().is_empty() {
        details.push_str("--- stderr ---\n");
        details.push_str(stderr.trim_end());
        details.push('\n');
    }
    if !stdout.trim().is_empty() {
        details.push_str("--- stdout ---\n");
        details.push_str(stdout.trim_end());
        details.push('\n');
    }
    if details.is_empty() {
        details.push_str("(tool produced no output)\n");
    }
    details
}
