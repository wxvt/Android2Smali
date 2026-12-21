# CLI Reference

The binary name is `Android2Smali` (the Cargo package/binary target is `android2smali`).

## Global options

Global options may be used with any subcommand:

| Option | Description |
|---|---|
| `--verbose` | Verbose diagnostics on stderr: resolved commands, timings, and live external-tool output. Conflicts with `--quiet`. |
| `--quiet` | Suppress progress and non-essential informational output (logging level `warn`; suppresses human conversion/install/translation reports). |
| `--json` | Emit machine-readable JSON on stdout. Progress and diagnostics remain on stderr. Errors are emitted as JSON on stderr. |
| `--config <FILE>` | Explicit TOML configuration file. |
| `--keep-intermediates` | Keep the temporary workspace after the command finishes. |

By default, stage progress and diagnostics go to stderr and human results go to stdout. `RUST_LOG` can override the default tracing filter. With `--json`, stdout is never mixed with progress output.

## Commands

### `install`

```text
Android2Smali install [--dry-run]
```

Checks for required tools and installs missing ones into the project `tools/` directory. `--dry-run` makes no downloads or file changes. See [Managed Installation](install.md).

### `doctor`

```text
Android2Smali doctor
```

Checks all required prerequisites and prints installation guidance. Exits with code `3` when any required check is missing. With `--json`, prints `{ success, config_path, checks: [{ name, status, detail }] }`; statuses are `ok`, `skipped`, or `missing`.

### `tools`

```text
Android2Smali tools
```

Shows how each external tool was resolved. With `--json`, prints `{ config_path, tools: [{ name, status, detail }] }`. Unlike `doctor`, it exits successfully even when tools are missing.

### `platforms`

```text
Android2Smali platforms [--available]
```

Lists installed Android platforms and Build Tools under the configured SDK (with managed SDK fallback). `--available` performs one GitHub contents request to Sable's `android-platforms` repository and adds `highest_sable_platform: { name, api_level, jar_url }` to the JSON report.

JSON fields: `sdk_root`, `platforms: [{ name, api_level, directory, android_jar }]`, `build_tools: [{ version, directory }]`, and optional `highest_sable_platform`.

### `serve`

```text
Android2Smali serve [--host <HOST>] [--port <PORT>]
```

Starts the embedded Axum web UI and JSON API. Defaults: `--host 127.0.0.1`, `--port 3000`. Prints `Android2Smali web UI: http://<address>` on startup and shuts down gracefully on Ctrl+C. See [Web UI](web-ui.md) and [HTTP API](api.md).

### `kotlin`

```text
Android2Smali kotlin <SOURCE>... -o <DIR> [--platform <PLATFORM>] [--min-api <API>] [--classpath <PATH>]...
```

Compiles one or more `.kt` files through `kotlinc → D8 → Baksmali` and publishes:

```text
<DIR>/
├── smali/
├── dex/classes.dex    # plus classes2.dex, … for multidex output
└── metadata.json
```

### `translate`

```text
Android2Smali translate <SOURCE>... [--platform <PLATFORM>] [--min-api <API>] [--classpath <PATH>]...
```

Runs the same real `kotlinc → D8 → Baksmali` path and returns Smali without writing an output directory, DEX copy, or metadata file.

- Human output: concatenated Smali with a `// <relative-path>` header before each file.
- Caching: successful translations are cached by exact inputs and reused on identical repeats. Never stale: changing any source byte/name, platform `android.jar`, classpath bytes, effective option (`min_api`, `java_release`, `include_kotlin_stdlib`), resolved toolchain file, or tracked environment variable produces a new key. `--keep-intermediates` bypasses the cache. Disable with `ANDROID2SMALI_DISABLE_CACHE=1`, override location with `ANDROID2SMALI_CACHE_DIR`, or delete `<project-root>/.Android2Smali/cache/translate/`.
- `--json`: `KotlinTranslation`:

```json
{
  "success": true,
  "pipeline": "kotlin-smali-live",
  "platform": "android-37",
  "min_api": 21,
  "files": [{ "path": "HelloKt.smali", "contents": ".class ..." }],
  "workspace": null,
  "cache_hit": false
}
```

`workspace` is populated only when intermediates are kept. `cache_hit` is `true` when the result came from the validated exact-input cache.

### `java`

```text
Android2Smali java <SOURCE>... -o <DIR> [--platform <PLATFORM>] [--min-api <API>] [--classpath <PATH>]...
```

Compiles `.java` sources with `javac` using `--release <java_release>` (default 8), then runs D8 and Baksmali. Output layout matches `kotlin`.

### `bytecode`

```text
Android2Smali bytecode <INPUT>... -o <DIR> [--platform <PLATFORM>] [--min-api <API>] [--classpath <PATH>]...
```

Accepts `.jar`, `.class`, `.zip`, or class directories as program inputs, runs D8 and Baksmali, and writes the standard `smali/`, `dex/`, and `metadata.json` layout.

`--classpath` entries are library inputs for compilation/D8 library resolution. `--classpath` is repeatable.

### `dex`

```text
Android2Smali dex <INPUT>... -o <DIR>
```

Disassembles standalone `.dex` files or directories containing `.dex` files with Baksmali. Supports multidex. Writes the standard `smali/`, `dex/`, and `metadata.json` layout.

### `smali`

```text
Android2Smali smali <INPUT> -o <DEX_OR_DIR>
```

Assembles a directory of `.smali` files with Smali.

- If `-o` ends with `.dex`, writes that DEX file directly.
- Otherwise treats `-o` as an output directory and writes `dex/classes.dex` plus `metadata.json` (no `smali/` directory).

### `apk decode`

```text
Android2Smali apk decode <APK> -o <DIR>
```

Decodes an `.apk` with Apktool into resources, `AndroidManifest.xml`, `apktool.yml`, and Smali (when DEX code is present). The input must be a regular file starting with ZIP/APK magic (`PK`).

### `apk build`

```text
Android2Smali apk build <PROJECT> [-o <APK>]
```

Rebuilds a decoded Apktool project directory into an APK. When `-o` is omitted, the output is `<project>_rebuilt.apk` next to the project directory. Apktool output is not guaranteed to be byte-identical to the original APK.

## Output metadata

`metadata.json` written for directory layouts contains:

```json
{
  "tool": "Android2Smali",
  "version": "0.1.0",
  "pipeline": "kotlin",
  "inputs": ["examples/kotlin/Hello.kt"],
  "platform": "android-37",
  "min_api": 21,
  "dex_files": ["out/dex/classes.dex"],
  "smali_root": "out/smali",
  "smali_file_count": 3
}
```

Fields not applicable to a pipeline are `null` or empty. `apk-decode` and `apk-build` reports carry metadata without DEX/Smali fields.

## JSON reports

Conversion commands with `--json` print `PipelineReport`:

```json
{
  "success": true,
  "pipeline": "kotlin",
  "output": "out/hello",
  "metadata": { "...": "..." },
  "workspace": null
}
```

Pipeline names: `kotlin`, `java`, `bytecode`, `dex`, `smali`, `apk-decode`, `apk-build`. Live translation uses `kotlin-smali-live`.

On failure with `--json`, stderr receives:

```json
{
  "success": false,
  "error": {
    "kind": "tool_failed",
    "message": "Kotlin compilation failed ...",
    "exit_code": 4
  }
}
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `2` | Invalid command-line arguments or invalid arguments |
| `3` | Missing prerequisite, tool, SDK, platform, or configuration error |
| `4` | External tool failure, spawn failure, or timeout |
| `5` | Validation, workspace, I/O, installation, or other error |
| `130` | Cancelled (Ctrl+C) |

Error kinds in JSON output include `invalid_arguments`, `tool_not_found`, `invalid_tool`, `missing_dependency`, `process_spawn_failed`, `tool_failed`, `tool_timeout`, `cancelled`, `invalid_input`, `invalid_output`, `sdk_not_found`, `prerequisites_missing`, `platform_not_found`, `config_error`, `workspace_error`, `io_error`, `install_error`, and `error`.

## Cancellation and timeouts

- Ctrl+C requests cancellation of the running child process; a second Ctrl+C exits immediately with code `130`.
- Every external tool invocation is bounded by `[build].timeout_secs` (default `600`). Timeouts produce a `tool_timeout` error including captured stdout/stderr.

## Workspace

Temporary workspaces are created under `<current-directory>/.Android2Smali/work/job-<millis>-<pid>-<counter>/` unless `ANDROID2SMALI_WORK_DIR` is set. They are removed on success or failure unless `--keep-intermediates` or `[build].keep_intermediates = true` is active. Kept workspaces are reported in the `workspace` field and printed in human output.
