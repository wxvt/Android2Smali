# Troubleshooting

## First checks

```powershell
Android2Smali doctor
Android2Smali tools
Android2Smali platforms
Android2Smali --verbose <command>
```

For machine-readable diagnostics:

```powershell
Android2Smali --json doctor
Android2Smali --json <command>
```

With `--json`, errors are printed to stderr as `{ success: false, error: { kind, message, exit_code } }`.

## Exit codes

| Code | Meaning | Typical causes |
|---|---|---|
| `0` | Success | — |
| `2` | Invalid arguments | Bad flags, `--min-api 0`, invalid platform name |
| `3` | Missing prerequisite/config | Missing tool, SDK, platform, `android.jar`, invalid config |
| `4` | External tool failure | Compilation error, D8/Baksmali/Smali/Apktool failure, timeout, spawn error |
| `5` | Validation/I/O/install | Invalid input/output, unsafe path, checksum mismatch, download/I/O failure |
| `130` | Cancelled | Ctrl+C |

## Common issues

### `required tool '...' was not found`

The corresponding external tool is not on `PATH`, in `JAVA_HOME`/`KOTLIN_HOME`, or in project-local managed/vendor locations.

- Run `Android2Smali install --dry-run` to see what is missing.
- Run `Android2Smali install` to fetch verified managed copies into `tools/`.
- Or configure `[tools].*` / `A2S_*` environment variables.

### Android SDK not found / no platforms

`AndroidSdk::discover` requires a directory containing `platforms/` or `build-tools/`. It checks configured `[android].sdk`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`, then project `tools/android-sdk`.

Fixes:

- Run `Android2Smali install` to create `tools/android-sdk`.
- Set `ANDROID_HOME`/`ANDROID_SDK_ROOT` or `[android].sdk`.
- Install a platform and Build Tools with `sdkmanager`:
  ```powershell
  sdkmanager "platforms;android-35"
  sdkmanager "build-tools;35.0.0"
  ```

### `Android platform '...' is not available`

The requested platform has no `platforms/<name>/android.jar` in the discovered SDK/managed SDK and no matching vendored `vendor/AndroidSDKPlatforms/API_N/android.jar`.

- Use an installed platform (`Android2Smali platforms`), or
- Run `Android2Smali install` with `[android].platform = "android-37"` (Sable JAR) or `"android-35"` (Google archive), or install it with `sdkmanager`.
- `platform "..." is missing android.jar` means the platform directory exists but the JAR is absent; reinstall it.

### D8 not found / no build-tools versions

D8 lives in Android SDK Build Tools. Ensure at least one `build-tools/<version>` directory contains `d8`, `d8.bat`/`d8.cmd`, or `lib/d8.jar`.

- Run `Android2Smali install` to install pinned Build Tools `35.0.0`.
- Or configure `[tools].d8` / `A2S_D8` or `[android].build_tools`.

### Installer: checksum/size mismatch or download failure

Downloads are verified against pinned SHA-256 and byte size. A mismatch or interrupted download leaves nothing installed and returns `install_error` (exit `5`). Check network access/proxy/firewall and retry. Do not bypass verification by editing checksums unless you have independently verified a new upstream artifact.

### Installer: Windows `Access is denied` or replace failure

Placement retries renames and falls back to a staged copy with validation. If it still fails:

- Close processes using files under `tools/` (for example running `java`/`kotlinc`).
- Ensure the project directory is writable.
- Re-run `Android2Smali install`.

### Installer: requested platform/Build Tools has no pinned artifact

Only `android-37` (Sable) and `android-35` (Google) have pinned platform artifacts; managed Build Tools are pinned to `35.0.0`. Other versions must already be installed in the SDK or installed with `sdkmanager`.

### Invalid DEX / invalid Smali / invalid APK input

- DEX inputs must start with `dex\n`, have a numeric version, and be at least 112 bytes.
- Smali input must be a directory containing non-empty `.smali` files.
- APK input must be a regular file starting with `PK`.
- Kotlin/Java inputs must be existing `.kt`/`.java` files.

### External tool failed

Exit code `4` preserves the stage, tool, exit status, and captured stdout/stderr. Common causes are source compilation errors, missing classpath dependencies, unsupported language/API level, or incompatible tool versions. Re-run with `--verbose` to see resolved commands and live output.

For live translation failures, stderr shows compiler diagnostics (for example `Kotlin compilation failed while running kotlinc`).

### Tool timeout / cancellation

`[build].timeout_secs` (default 600) bounds each external invocation; increase it for very large builds. Ctrl+C cancels child processes; a second Ctrl+C exits immediately with `130`.

### Stale or unexpected output

Conversion pipelines clear previous generated artifacts (`smali/`, `dex/`, `metadata.json`) before publishing, and never return output from earlier runs. If an output path exists as a file instead of a directory, the pipeline fails with an invalid-output/I/O error; remove or choose another output path.

### Web server fails to bind

`failed to bind web server to <host>:<port>` usually means the port is in use or the address is unavailable. Choose another port:

```powershell
Android2Smali serve --port 3001
```

### Web upload returns 413 / body too large

Multipart requests are limited to 512 MiB. Reduce APK/bytecode upload size or raise the limit in code if needed.

### `POST /api/install` returns 415/400

The install endpoint expects `Content-Type: application/json` with a JSON body such as `{}` or `{"dry_run":true}`. Empty bodies or form-encoded requests are rejected before the handler.

### Output job/file not found (404)

Stored outputs persist under `<project-root>/.Android2Smali/web-output/` until deleted. A 404 can mean:

- The job ID does not exist (typo, deleted, or server restarted with a different project root/`ANDROID2SMALI_HOME`).
- The relative file path is wrong (`GET /api/outputs/{job}` lists exact paths) or the file was deleted.
- The path attempted traversal and was rejected/not found.

### Web UI shows an error as plain text

Malformed multipart or framework rejections may not use the JSON error envelope. The UI displays the raw status/text when JSON parsing fails. Check request format and server logs.

### Third-party setup without `vendor/`

Removing `vendor/` is supported. Fresh users should run `Android2Smali install` once; conversions do not download automatically. If running outside the repository, set `ANDROID2SMALI_HOME` so managed tools and web output use a writable project root.

## Diagnostics to collect

When reporting an issue, include:

- Operating system and `rustc`/`cargo` versions
- `Android2Smali --version`
- Output of `Android2Smali --json doctor` and `Android2Smali --json tools`
- The failing command with `--verbose` (redact sensitive paths/content)
- For server issues: startup output, route, status code, and response body
