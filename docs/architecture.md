# Architecture

Android2Smali is a Rust binary/library that orchestrates upstream JVM and Android tools. Rust owns argument parsing, configuration, tool discovery, process execution, workspace management, validation, diagnostics, the Axum server, and the embedded frontend.

## Source layout

```text
src/
├── main.rs                 # exit code handling, JSON error envelope for CLI
├── lib.rs                  # library exports
├── cli/
│   └── mod.rs              # clap definitions, command dispatch, rendering, doctor/tools/platforms helpers
├── core/
│   ├── config.rs           # TOML config, env overrides, defaults
│   ├── error.rs            # AppError variants, exit codes, JSON error kinds
│   ├── paths.rs            # project root, managed/vendor paths, containment helper
│   ├── pipeline.rs         # conversion pipelines, platform resolution, publishing
│   └── workspace.rs        # isolated temporary job workspaces
├── toolchain/
│   ├── mod.rs              # tool resolution and command invocation
│   ├── process.rs          # shared subprocess runner, timeout, cancellation, output capture
│   ├── kotlin.rs           # kotlinc adapter
│   ├── java.rs             # javac adapter
│   ├── d8.rs               # D8 discovery and adapter
│   ├── baksmali.rs         # Baksmali adapter
│   ├── smali.rs            # Smali adapter
│   └── apktool.rs          # Apktool adapter
├── android/
│   ├── sdk.rs              # SDK discovery with managed fallback
│   ├── platform.rs         # platform/Build Tools listing and resolution
│   └── sable.rs            # Sable platform naming, vendored scanning, GitHub latest query
├── install/
│   ├── mod.rs              # install orchestration, validation, placement, retries
│   ├── artifacts.rs        # pinned URLs, sizes, SHA-256 checksums
│   ├── download.rs         # verified streaming download
│   └── archive.rs          # safe ZIP/tar.gz/JAR extraction and validation
├── output/
│   └── writer.rs           # validation, output clearing, publishing, metadata
├── translate.rs            # live Kotlin -> Smali translation APIs
├── translate/
│   └── cache.rs            # exact-input translation cache key, validation, storage
├── server/
│   ├── mod.rs              # Axum router, handlers, embedded assets, error mapping
│   ├── multipart.rs        # multipart parsing and upload path safety
│   └── outputs.rs          # web job directories, listings, ZIP, file downloads, deletion
└── ...
web/
├── index.html              # single-page workbench markup (embedded)
├── styles.css              # monochrome shadcn-style theme, JetBrains Mono (embedded)
└── app.js                  # vanilla JS API client and renderers (embedded)
```

## Conversion flow

1. CLI or HTTP handler loads config and constructs a `ProcessRunner`.
2. Pipeline validates inputs and resolves tools, platform, classpath, and options.
3. An isolated `Workspace` is created (`classes/`, `dex/`, `smali/` subdirectories as needed).
4. External tools run through adapters using argument vectors, never shell interpolation.
5. Intermediate outputs are validated (class files collected, DEX magic checked, Smali non-empty).
6. Output is published atomically enough to avoid stale artifacts:
   - Previous generated output in destination directories is cleared.
   - Validated files are copied into `smali/`, `dex/`, and `metadata.json` (or direct `.dex`/APK paths).
7. `PipelineReport` is returned; workspace is removed unless kept.

`translate` follows steps 1–5 and skips output publishing, returning collected Smali text instead.

## Process execution

All external tools go through `toolchain::process::ProcessRunner`:

- Executable and arguments are passed separately (`tokio::process::Command`), never via `cmd /c`, `sh -c`, or shell interpolation.
- Stdout and stderr are captured; failures preserve both in `ToolFailure`.
- Every run has a timeout (`[build].timeout_secs`), producing `ToolTimeout` with captured output.
- Cancellation is propagated through a cancel channel (Ctrl+C in CLI). A second Ctrl+C exits immediately.
- `--verbose` streams tool output on stderr and logs resolved invocations and timings.
- Paths with spaces and Unicode are passed as OS strings.
- Secret environment values are not logged.

## Workspace model

- Base directory: `ANDROID2SMALI_WORK_DIR` if set, otherwise `<cwd>/.Android2Smali/work`.
- Unique names: `job-<unix-millis>-<pid>-<counter>` created with `create_dir` retry loop (up to 64 attempts).
- Original source files are never modified.
- `Workspace::drop` removes the directory unless kept; retained workspaces are reported in `report.workspace`.

## Output validation

`output/writer.rs` provides shared checks:

- DEX: regular file, ≥ 112 bytes, starts with `dex\n`, version bytes `[4..7]` are digits and byte 7 is NUL.
- APK: regular file, ≥ 4 bytes, starts with `PK`.
- Smali tree: directory with at least one non-empty `.smali` file.
- Output cleanup: rejects output paths that are files instead of directories; removes previously generated artifacts before writing.
- Path checks prevent escaping the output directory for decoded projects.

## Error model

`AppError` maps to stable exit codes and JSON kinds (`core/error.rs`):

- Invalid arguments → `2`
- Missing tool/dependency/SDK/platform/config/prerequisites → `3`
- Spawn/tool failure/timeout → `4`
- Validation/workspace/I/O/install/other → `5`
- Cancelled → `130`

The HTTP server maps exit codes to HTTP statuses (see [HTTP API](api.md)) and wraps them in `{ success: false, error: { kind, message, exit_code } }`.

## ADB-free and offline conversion behavior

- Conversions never download tools.
- Managed downloads happen only in `install` / the installer endpoint, with pinned size and SHA-256 verification.
- Archive extraction strips a single common root and rejects traversal/escaping symlinks.
- The server uses per-request temporary directories for uploads and persistent job directories for successful conversion outputs.

## Web server

- `serve` is dispatched early in `cli::run`, bypassing CLI Ctrl+C cancellation handling and installing its own graceful shutdown.
- `AppState` stores the resolved config path, `keep_intermediates`, and `<project-root>/.Android2Smali/web-output`.
- Config is reloaded per request.
- Network/install work runs on `tokio::task::spawn_blocking`.
- Multipart requests are read fully into memory with a 512 MiB body limit; upload paths are sanitized before writing.
- Static frontend assets are compiled into the binary.

## Dependencies

Core dependencies in `Cargo.toml`:

- `axum` (0.8, `multipart`) — HTTP server and multipart parsing
- `clap` (derive) — CLI
- `tokio` — async runtime, processes, signals, TCP listener
- `serde` / `serde_json` / `toml` — serialization and configuration
- `thiserror` / `anyhow` — error types
- `tracing` / `tracing-subscriber` — diagnostics
- `which` — PATH executable discovery
- `tempfile` — staging, workspaces, uploads
- `walkdir` — recursive file collection
- `sha2` — artifact checksum verification
- `ureq` — HTTPS downloads and GitHub contents query
- `zip` / `flate2` / `tar` — archive handling

No GUI framework, bundler, web framework beyond Axum, or database is used.

## Non-goals

- Reimplementing Kotlin/Java compilers, D8, Baksmali, Smali, or Apktool.
- Generating illustrative or fabricated Smali.
- Automatic system-wide installation or `PATH` modification.
- Full Gradle/Android Gradle Plugin project builds (later phase).
- JADX integration in the required pipeline (JADX is a decompiler, not a Smali disassembler).
