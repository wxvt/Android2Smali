# Configuration

Android2Smali loads configuration in this order:

1. Built-in defaults
2. Optional TOML config file
3. Environment variable overrides
4. Explicit CLI flags / request fields

Unknown config keys are rejected (`deny_unknown_fields`).

## Config file discovery

1. `--config <FILE>` (must exist; otherwise configuration error).
2. `ANDROID2SMALI_CONFIG` (must point to an existing file).
3. Default user config path, if it exists:
   - Windows: `%APPDATA%\android2smali\config.toml`
   - Otherwise: `$XDG_CONFIG_HOME/android2smali/config.toml`, or `$HOME/.config/android2smali/config.toml`

When running `serve`, the resolved config path is recorded and passed to the server; the server reloads config per request so config/environment changes are picked up on the next request.

## Schema

```toml
[android]
sdk = "F:/androidSdk"        # optional Android SDK root
platform = "android-37"      # optional compile-time platform (e.g. android-37)
build_tools = "35.0.0"       # optional Build Tools version for D8

[tools]
java = "java"
javac = "javac"
kotlinc = "kotlinc"
kotlin_stdlib = "C:/kotlin/lib/kotlin-stdlib.jar"
baksmali = "C:/Android2Smali/tools/baksmali-3.0.10-fat.jar"
smali = "C:/Android2Smali/tools/smali-3.0.10-fat.jar"
apktool = "apktool"
d8 = "F:/androidSdk/build-tools/35.0.0/d8.bat"

[build]
min_api = 21
keep_intermediates = false
timeout_secs = 600
java_release = 8
include_kotlin_stdlib = true
```

### `[android]`

| Key | Default | Description |
|---|---|---|
| `sdk` | none | Android SDK root. Must contain `platforms/` or `build-tools/` when discovered. |
| `platform` | none | Platform name such as `android-35` or `android-37`; also accepts an API number in SDK resolution. |
| `build_tools` | none | Build Tools version to use for D8; when unset, installed versions are tried. |

### `[tools]`

Tool entries may be commands on `PATH`, explicit executable/script paths, or `.jar` paths for Baksmali, Smali, Apktool, and D8.

- JAR tools run as `java -jar <jar>`.
- D8 JAR runs as `java -cp <jar> com.android.tools.r8.D8`.
- `kotlinc` must be a launcher executable/script, not a JAR.
- `kotlin_stdlib` is a path to `kotlin-stdlib.jar`.

### `[build]`

| Key | Default | Validation | Description |
|---|---|---|---|
| `min_api` | `21` | > 0 | D8 `--min-api` value |
| `keep_intermediates` | `false` | — | Keep temporary workspaces |
| `timeout_secs` | `600` | > 0 | Per-external-process timeout |
| `java_release` | `8` | > 0 | `javac --release` and Kotlin JVM target (`1.8` for ≤ 8) |
| `include_kotlin_stdlib` | `true` | — | Include/resolve `kotlin-stdlib.jar` as a program input and compile-classpath dependency |

### Relative paths in config files

- Relative `[android].sdk` paths are resolved relative to the config file's directory.
- Relative `[tools]` values that contain `/`, `\`, or start with `.` are resolved relative to the config file's directory.
- Bare command names such as `java`, `javac`, `kotlinc`, or `apktool` remain command lookups on `PATH`.
- Other relative paths are resolved relative to the process working directory.

## Environment variables

| Variable | Effect |
|---|---|
| `ANDROID_HOME`, `ANDROID_SDK_ROOT` | Override `[android].sdk` (`ANDROID_HOME` preferred when both set) |
| `ANDROID2SMALI_PLATFORM` | Override `[android].platform` |
| `ANDROID2SMALI_BUILD_TOOLS` | Override `[android].build_tools` |
| `ANDROID2SMALI_MIN_API` | Override `[build].min_api` (positive integer) |
| `ANDROID2SMALI_KEEP_INTERMEDIATES` | Override `[build].keep_intermediates` (`1/true/yes/on` or `0/false/no/off`) |
| `ANDROID2SMALI_TIMEOUT_SECS` | Override `[build].timeout_secs` (positive integer) |
| `ANDROID2SMALI_CONFIG` | Config file path (used when `--config` is not given) |
| `ANDROID2SMALI_HOME` | Project root for managed `tools/`, `vendor/`, and web output storage |
| `ANDROID2SMALI_WORK_DIR` | Base directory for temporary conversion workspaces (default `<cwd>/.Android2Smali/work`) |
| `ANDROID2SMALI_CACHE_DIR` | Override the exact-input translation cache root (default `<project-root>/.Android2Smali/cache/translate`, with entries under `v1/`) |
| `ANDROID2SMALI_DISABLE_CACHE` | Set to `1/true/yes/on` to bypass reading and writing the translation cache |
| `A2S_JAVA` | Override `[tools].java` |
| `A2S_JAVAC` | Override `[tools].javac` |
| `A2S_KOTLINC` | Override `[tools].kotlinc` |
| `A2S_KOTLIN_STDLIB` | Override `[tools].kotlin_stdlib` |
| `A2S_BAKSMALI` | Override `[tools].baksmali` |
| `A2S_SMALI` | Override `[tools].smali` |
| `A2S_APKTOOL` | Override `[tools].apktool` |
| `A2S_D8` | Override `[tools].d8` |
| `JAVA_HOME` | Discovered when its `bin/` contains both `java` and `javac` |
| `KOTLIN_HOME` | Discovered when `bin/` has `kotlinc` (and `lib/kotlin-stdlib.jar` when stdlib inclusion is enabled) |
| `RUST_LOG` | Overrides tracing filter for CLI logging |

## Tool resolution order

### `java` / `javac`

1. Configured `[tools].java` / `[tools].javac` or `A2S_*`
2. `JAVA_HOME/bin` when both `java` and `javac` exist there
3. Project-managed `tools/jdk/bin`
4. `PATH`

### `kotlinc`

1. Configured `[tools].kotlinc` or `A2S_KOTLINC`
2. `KOTLIN_HOME/bin` when usable
3. Project-managed `tools/kotlin/bin`
4. Vendored `vendor/kotlin/kotlinc/bin`
5. `PATH`

### `kotlin-stdlib`

1. Configured `[tools].kotlin_stdlib` or `A2S_KOTLIN_STDLIB`
2. `KOTLIN_HOME/lib/kotlin-stdlib.jar`
3. Relative to the resolved `kotlinc`: `<home>/lib/kotlin-stdlib.jar`, `<bin>/lib/kotlin-stdlib.jar`, or `<bin>/kotlin-stdlib.jar`
4. Managed `tools/kotlin/lib/kotlin-stdlib.jar`
5. Vendored `vendor/kotlin/kotlinc/lib/kotlin-stdlib.jar`

### `baksmali` / `smali` / `apktool`

1. Configured `[tools].*` or `A2S_*` (executable or JAR)
2. Managed locations:
   - `tools/baksmali-3.0.10-fat.jar`, `tools/baksmali.jar`, `tools/baksmali/baksmali-3.0.10-fat.jar`
   - `tools/smali-3.0.10-fat.jar`, `tools/smali.jar`, `tools/smali/smali-3.0.10-fat.jar`
   - `tools/apktool_3.0.3.jar`, `tools/apktool.jar`, `tools/apktool/apktool_3.0.3.jar`
3. Command on `PATH`

### `d8`

1. Configured `[tools].d8` or `A2S_D8`
2. Android SDK resolution:
   - Discover SDK root: configured path, then `ANDROID_HOME`, then `ANDROID_SDK_ROOT`, then project-managed `tools/android-sdk` (if it has `platforms/` or `build-tools/`). The managed SDK is also searched as fallback when an ambient SDK is incomplete.
   - If `[android].build_tools` is set, use that version; otherwise try installed versions newest-first.
   - Within a Build Tools directory, look for `d8.bat`, `d8.cmd`, `d8.exe`, `d8` (platform-dependent), or `lib/d8.jar`.

## Android SDK discovery

`AndroidSdk::discover` accepts an SDK root when it is a directory containing `platforms/` or `build-tools/`. Search roots are the primary configured/ambient SDK first, then `<project-root>/tools/android-sdk` if different.

Platforms are discovered from `platforms/android-N` directories and sorted newest API first. Build Tools are discovered from `build-tools/<version>` directories. All managed files are project-local; no environment or `PATH` changes are made.

## Logging

- Default CLI level: `info` on stderr.
- `--verbose`: `debug` plus live external-tool output streaming.
- `--quiet`: `warn`.
- `RUST_LOG` overrides the default filter; `--json` keeps stdout clean regardless.
