use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::core::error::{AppError, AppResult};

const DEFAULT_MAX_CAPTURE_BYTES: usize = 128 * 1024;
const READER_GRACE: Duration = Duration::from_secs(5);

/// Cooperative cancellation handle shared by the CLI and the process layer.
#[derive(Debug, Clone)]
pub struct CancelHandle {
    tx: Arc<watch::Sender<bool>>,
}

impl CancelHandle {
    /// Creates a cancel handle together with the receiver used by runners.
    pub fn channel() -> (Self, watch::Receiver<bool>) {
        let (tx, rx) = watch::channel(false);
        (Self { tx: Arc::new(tx) }, rx)
    }

    /// Requests cancellation of any active and future tool invocations.
    pub fn cancel(&self) {
        let _ = self.tx.send(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.tx.borrow()
    }
}

/// Description of a single external process invocation.
#[derive(Debug, Clone)]
pub struct ProcessSpec {
    /// Human-readable pipeline stage, e.g. "Kotlin compilation".
    pub stage: String,
    /// Logical tool name, e.g. "kotlinc".
    pub tool: String,
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(OsString, OsString)>,
    pub timeout: Option<Duration>,
}

impl ProcessSpec {
    pub fn new(
        stage: impl Into<String>,
        tool: impl Into<String>,
        program: impl Into<PathBuf>,
    ) -> Self {
        Self {
            stage: stage.into(),
            tool: tool.into(),
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            timeout: None,
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}

/// Captured result of an external process invocation.
#[derive(Debug, Clone)]
pub struct ProcessOutput {
    pub stage: String,
    pub tool: String,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

impl ProcessOutput {
    /// Returns an error with preserved diagnostics when the process failed.
    pub fn ensure_success(&self) -> AppResult<&Self> {
        if self.success {
            Ok(self)
        } else {
            Err(AppError::tool_failed(
                self.stage.clone(),
                self.tool.clone(),
                self.exit_code,
                &self.stdout,
                &self.stderr,
            ))
        }
    }
}

/// Shared process execution layer. Never invokes a shell.
#[derive(Clone)]
pub struct ProcessRunner {
    cancellation: watch::Receiver<bool>,
    timeout: Duration,
    max_capture_bytes: usize,
    stream_output: bool,
}

impl ProcessRunner {
    pub fn new(cancellation: watch::Receiver<bool>, timeout: Duration) -> Self {
        Self {
            cancellation,
            timeout,
            max_capture_bytes: DEFAULT_MAX_CAPTURE_BYTES,
            stream_output: false,
        }
    }

    pub fn with_max_capture_bytes(mut self, bytes: usize) -> Self {
        self.max_capture_bytes = bytes.max(1024);
        self
    }

    /// Streams captured standard output and error lines through `tracing` as debug events.
    pub fn with_streaming(mut self, enabled: bool) -> Self {
        self.stream_output = enabled;
        self
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Runs a process with captured, bounded stdout/stderr, timeout and cancellation.
    pub async fn run(&self, spec: ProcessSpec) -> AppResult<ProcessOutput> {
        if *self.cancellation.borrow() {
            return Err(AppError::Cancelled {
                stage: spec.stage.clone(),
            });
        }

        let arg_display: Vec<String> = spec
            .args
            .iter()
            .map(|arg| sanitize_arg(&arg.to_string_lossy()))
            .collect();

        tracing::debug!(
            stage = %spec.stage,
            tool = %spec.tool,
            executable = %spec.program.display(),
            args = ?arg_display,
            "starting external tool"
        );
        let started = Instant::now();

        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        cmd.kill_on_drop(true);
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        for (key, value) in &spec.env {
            cmd.env(key, value);
        }

        let mut child = cmd.spawn().map_err(|err| spawn_error(&spec, err))?;

        let stdout_pipe = child.stdout.take().ok_or_else(|| AppError::ProcessSpawn {
            tool: spec.tool.clone(),
            executable: spec.program.clone(),
            reason: "stdout pipe was not available".to_string(),
        })?;
        let stderr_pipe = child.stderr.take().ok_or_else(|| AppError::ProcessSpawn {
            tool: spec.tool.clone(),
            executable: spec.program.clone(),
            reason: "stderr pipe was not available".to_string(),
        })?;

        let cap = self.max_capture_bytes;
        let stream = self.stream_output;
        let stdout_task = tokio::spawn(read_capped(stdout_pipe, cap, "stdout", stream));
        let stderr_task = tokio::spawn(read_capped(stderr_pipe, cap, "stderr", stream));

        let timeout = spec.timeout.unwrap_or(self.timeout);
        let mut cancel_rx = self.cancellation.clone();

        let outcome = {
            let sleep = tokio::time::sleep(timeout);
            tokio::pin!(sleep);
            tokio::select! {
                biased;
                _ = wait_for_cancel(&mut cancel_rx) => WaitOutcome::Cancelled,
                _ = &mut sleep => WaitOutcome::TimedOut,
                result = child.wait() => WaitOutcome::Exited(result),
            }
        };

        let was_cancelled = matches!(&outcome, WaitOutcome::Cancelled);
        match outcome {
            WaitOutcome::Exited(result) => {
                let status = result.map_err(|err| AppError::ProcessSpawn {
                    tool: spec.tool.clone(),
                    executable: spec.program.clone(),
                    reason: format!("failed while waiting for process: {err}"),
                })?;
                let (stdout, stdout_truncated) = collect_reader(stdout_task).await;
                let (stderr, stderr_truncated) = collect_reader(stderr_task).await;
                tracing::debug!(
                    stage = %spec.stage,
                    tool = %spec.tool,
                    success = status.success(),
                    exit_code = ?status.code(),
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    stdout_bytes = stdout.len(),
                    stderr_bytes = stderr.len(),
                    stdout_truncated,
                    stderr_truncated,
                    "external tool finished"
                );
                Ok(ProcessOutput {
                    stage: spec.stage,
                    tool: spec.tool,
                    executable: spec.program,
                    args: arg_display,
                    success: status.success(),
                    exit_code: status.code(),
                    stdout,
                    stderr,
                    stdout_truncated,
                    stderr_truncated,
                })
            }
            WaitOutcome::TimedOut | WaitOutcome::Cancelled => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                let (stdout, _stdout_truncated) = collect_reader(stdout_task).await;
                let (stderr, _stderr_truncated) = collect_reader(stderr_task).await;

                if was_cancelled {
                    tracing::debug!(
                        stage = %spec.stage,
                        tool = %spec.tool,
                        elapsed_ms = started.elapsed().as_millis() as u64,
                        "external tool cancelled"
                    );
                    return Err(AppError::Cancelled { stage: spec.stage });
                }

                tracing::debug!(
                    stage = %spec.stage,
                    tool = %spec.tool,
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    timeout_secs = timeout.as_secs().max(1),
                    "external tool timed out"
                );
                Err(AppError::tool_timeout(
                    spec.stage,
                    spec.tool,
                    timeout.as_secs().max(1),
                    &stdout,
                    &stderr,
                ))
            }
        }
    }
}

enum WaitOutcome {
    Exited(std::io::Result<std::process::ExitStatus>),
    TimedOut,
    Cancelled,
}

fn spawn_error(spec: &ProcessSpec, err: std::io::Error) -> AppError {
    match err.kind() {
        std::io::ErrorKind::NotFound => AppError::ToolNotFound {
            tool: spec.tool.clone(),
            guidance: format!(
                "Executable `{}` was not found. Verify it is installed and configured correctly.",
                spec.program.display()
            ),
        },
        std::io::ErrorKind::PermissionDenied => AppError::InvalidTool {
            tool: spec.tool.clone(),
            path: spec.program.clone(),
            reason: "permission denied while starting the executable".to_string(),
        },
        _ => AppError::ProcessSpawn {
            tool: spec.tool.clone(),
            executable: spec.program.clone(),
            reason: err.to_string(),
        },
    }
}

async fn read_capped<R>(
    reader: R,
    cap: usize,
    stream_label: &'static str,
    stream_lines: bool,
) -> (String, bool)
where
    R: AsyncRead + Unpin,
{
    let mut reader = BufReader::new(reader);
    let mut collected = Vec::new();
    let mut truncated = false;
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if stream_lines {
            let text = String::from_utf8_lossy(&line);
            let trimmed = text.trim_end_matches(['\r', '\n']);
            if !trimmed.is_empty() {
                tracing::debug!("[{stream_label}] {trimmed}");
            }
        }
        if collected.len() < cap {
            let remaining = cap - collected.len();
            let take = line.len().min(remaining);
            collected.extend_from_slice(&line[..take]);
            if take < line.len() {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    (String::from_utf8_lossy(&collected).into_owned(), truncated)
}

async fn collect_reader(handle: JoinHandle<(String, bool)>) -> (String, bool) {
    match tokio::time::timeout(READER_GRACE, handle).await {
        Ok(Ok(result)) => result,
        _ => (String::new(), false),
    }
}

async fn wait_for_cancel(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    loop {
        match rx.changed().await {
            Ok(()) => {
                if *rx.borrow() {
                    return;
                }
            }
            Err(_) => {
                // The handle was dropped without cancelling; never resolve.
                std::future::pending::<()>().await;
            }
        }
    }
}

fn sanitize_arg(arg: &str) -> String {
    let lower = arg.to_ascii_lowercase();
    const SENSITIVE: [&str; 6] = ["password", "passwd", "secret", "token", "apikey", "api_key"];
    if SENSITIVE.iter().any(|needle| lower.contains(needle)) {
        "<redacted>".to_string()
    } else {
        arg.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slow_spec() -> ProcessSpec {
        #[cfg(windows)]
        {
            ProcessSpec::new("test stage", "ping", "ping")
                .arg("-n")
                .arg("10")
                .arg("127.0.0.1")
        }
        #[cfg(not(windows))]
        {
            ProcessSpec::new("test stage", "sleep", "sleep").arg("10")
        }
    }

    #[tokio::test]
    async fn pre_cancelled_runner_does_not_spawn() {
        let (handle, rx) = CancelHandle::channel();
        handle.cancel();
        let runner = ProcessRunner::new(rx, Duration::from_secs(5));
        let spec = ProcessSpec::new(
            "test stage",
            "missing-tool",
            "definitely-not-a-real-program-xyz",
        );
        let err = runner.run(spec).await.unwrap_err();
        assert!(matches!(err, AppError::Cancelled { .. }));
    }

    #[tokio::test]
    async fn running_process_times_out_and_is_killed() {
        let (_handle, rx) = CancelHandle::channel();
        let runner = ProcessRunner::new(rx, Duration::from_secs(5));
        let spec = slow_spec().timeout(Duration::from_millis(200));
        let err = runner.run(spec).await.unwrap_err();
        match err {
            AppError::ToolTimeout(timeout) => assert_eq!(timeout.stage, "test stage"),
            other => panic!("expected ToolTimeout, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn running_process_can_be_cancelled() {
        let (handle, rx) = CancelHandle::channel();
        let runner = ProcessRunner::new(rx, Duration::from_secs(10));
        let spec = slow_spec();
        let task = tokio::spawn(async move { runner.run(spec).await });
        tokio::time::sleep(Duration::from_millis(150)).await;
        handle.cancel();
        let err = task.await.expect("task join").unwrap_err();
        assert!(matches!(err, AppError::Cancelled { .. }));
    }

    #[test]
    fn sensitive_arguments_are_redacted() {
        assert_eq!(sanitize_arg("--password=hunter2"), "<redacted>");
        assert_eq!(sanitize_arg("/path/to/file.jar"), "/path/to/file.jar");
    }
}
