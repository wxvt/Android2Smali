# Android2Smali

Android2Smali is a Rust-based toolchain for converting Kotlin and Java code to Android DEX bytecode and Smali. It also provides workflows for working with existing DEX, Smali, JAR, and APK files.

Android2Smali does not implement its own Kotlin or Java compiler, DEX compiler, or Smali assembler. It coordinates established tools and manages the files and intermediate outputs between them.

> **Status:** Core pipelines are implemented: Kotlin/Java/bytecode → DEX → Smali, DEX → Smali, Smali → DEX, APK decode/build, SDK discovery, managed tool installation, and `doctor`/`tools`/`platforms`. A local Axum web server (`serve`) exposes every workflow through a monochrome black-and-white workbench UI and JSON API. Full Gradle/Android project builds remain a later phase.

Detailed documentation is in [`docs/README.md`](docs/README.md).

## What it does

| Input | Pipeline | Output |
|---|---|---|
| Kotlin source (`.kt`) | Kotlin compiler → JVM class files → D8 → DEX → Baksmali | Smali |
| Java source (`.java`) | `javac` → JVM class files → D8 → DEX → Baksmali | Smali |
| JAR or class files | D8 → DEX → Baksmali | Smali |
| DEX (`.dex`) | Baksmali | Smali |
| Smali files | Smali assembler | DEX |
| APK (`.apk`) | Apktool | Decoded project |
| Decoded APK project | Apktool | Rebuilt APK |

Full Gradle and Android project support is a later-stage feature. It is not the same as compiling a standalone Kotlin or Java file.

## Toolchain

Android2Smali relies on external tools:

- **Rust** for the application and process orchestration.
- **Kotlin command-line compiler** for Kotlin/JVM compilation.
- **JDK** for `javac` and Java runtime support.
- **Android SDK Build Tools** for D8.
- **Baksmali** for DEX disassembly.
- **Smali** for assembling Smali into DEX.
- **Apktool** for APK decoding and rebuilding.
- **Android SDK platforms** for API-specific `android.jar` libraries.

Android2Smali detects missing tools and reports what needs to be installed. It never silently downloads or replaces system dependencies or modifies `PATH`; downloads happen only through the explicit `Android2Smali install` command.

## Requirements

Install these tools before using the corresponding workflows:

1. Rust toolchain (`rustup`, `cargo`, and `rustc`).
2. A JDK that provides both `java` and `javac`.
3. Kotlin command-line compiler (`kotlinc`).
4. Android SDK command-line tools and at least one platform and Build Tools version.
5. Baksmali and Smali.
6. Apktool for APK operations.

The exact supported versions will be documented as compatibility is tested. The following commands can help check a local setup:

```powershell
rustc --version
cargo --version
java -version
javac -version
kotlinc -version
sdkmanager --list
```

Install an Android platform and Build Tools version with `sdkmanager`, for example:

```powershell
sdkmanager "platforms;android-35"
sdkmanager "build-tools;35.0.0"
```

These version numbers are examples, not a compatibility guarantee. Set `ANDROID_HOME` or `ANDROID_SDK_ROOT` to the SDK installation directory.

### Managed tool installation

Instead of installing tools system-wide, you can let Android2Smali check for existing tools and download only the missing ones with pinned versions and SHA-256 verification:

```powershell
Android2Smali install --dry-run
Android2Smali install
```

The installer checks configuration, environment variables (`JAVA_HOME`, `KOTLIN_HOME`, `ANDROID_HOME`/`ANDROID_SDK_ROOT`), `PATH`, and project-local tools first. Tools that are already available are reported as `present` and skipped. Missing tools are installed under the project root:

```text
tools/
├── jdk/                                   # Temurin JDK 21 (java, javac)
├── kotlin/                                # Kotlin compiler 2.5.0 + kotlin-stdlib
├── android-sdk/
│   ├── platforms/android-37/android.jar   # Sable Android 37 API definitions
│   ├── platforms/android-35/android.jar   # optional pinned Google API 35 fallback
│   └── build-tools/35.0.0/                # D8 and Build Tools
├── baksmali-3.0.10-fat.jar
├── smali-3.0.10-fat.jar
└── apktool_3.0.3.jar
```

The installer pins and verifies both Google's Android platform archive and Sable's Android 37 `android.jar` ([source](https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar)). When no platform is configured, it enumerates pinned platform metadata and project-local vendored APIs in a single pass and installs the highest verified version (currently `android-37`). Set `[android].platform = "android-35"` to use the pinned Google archive instead.

Downloads come from upstream HTTPS release URLs, are written to a temporary staging directory, verified against the pinned SHA-256 checksum, and only then extracted and moved into place. Existing project-local or ambient Android SDK components are combined with managed fallbacks, so a partial environment SDK does not prevent the installed tools from being used. No environment variables or `PATH` entries are modified. Set `ANDROID2SMALI_HOME` to override the project root used for managed tools.

### Vendored APIs and lightweight live translation

The repository's `vendor/` directory also supplies APIs without downloading during a conversion:

```text
vendor/
├── AndroidSDKPlatforms/
│   └── API_37/android.jar                 # same SHA-256 as Sable android-37/android.jar
└── kotlin/
    └── kotlinc/                           # Kotlin compiler + kotlin-stdlib
```

Kotlin compilation resolves `kotlinc`/`kotlin-stdlib` from managed, then vendored, then ambient installations. When no configured/ambient SDK platform is available, or when `--platform android-37` is requested without that platform in the SDK, Kotlin-to-Smali work falls back to the highest vendored `API_N/android.jar`.

For a lightweight conversion that returns Smali without writing an output directory, DEX copy, or metadata file:

```powershell
Android2Smali translate Main.kt
Android2Smali translate Main.kt --platform android-37 --json
```

The Rust library exposes the same behavior as `translate_kotlin_to_smali` (source files) and `translate_kotlin_source_to_smali` (in-memory Kotlin source text) in the `translate` module. Both still invoke the real upstream `kotlinc`, D8, and Baksmali tools; only the full output-packaging pipeline is skipped.

Successful live translations are cached by exact inputs (stable relative source labels and bytes, resolved platform `android.jar`, classpath contents, effective options/config, resolved toolchain files and companion JARs, Java runtime bytes, and relevant environment variables). Repeating the same translation returns the cached Smali immediately with `"cache_hit": true`; any change recomputes a different key, so stale output is never reused. Cache entries are stored under `<project-root>/.Android2Smali/cache/translate/v1/` and can be deleted at any time. `--keep-intermediates` bypasses the cache because a fresh workspace must be produced. Override the cache base directory with `ANDROID2SMALI_CACHE_DIR` (entries go under `<dir>/v1/`) or disable caching with `ANDROID2SMALI_DISABLE_CACHE=1`.

`Android2Smali platforms --available` performs one GitHub contents request to Sable's `android-platforms` repository and reports the highest published `android-N` directory. Local platform discovery itself remains a fast single-pass directory scan.

## Build

Clone the repository and build it with Cargo:

```powershell
git clone <repository-url>
cd Android2Smali
cargo build --release
```

Replace `<repository-url>` with the repository's actual Git URL.

During development:

```powershell
cargo check
cargo test
```

## Command-line interface

```text
Android2Smali serve [--host 127.0.0.1] [--port 3000]

Android2Smali install [--dry-run]
Android2Smali doctor [--json]
Android2Smali tools [--json]
Android2Smali platforms [--available] [--json]

Android2Smali kotlin Main.kt -o output [--platform android-37] [--min-api 21] [--classpath lib.jar]
Android2Smali translate Main.kt [--platform android-37] [--min-api 21] [--classpath lib.jar]
Android2Smali java Main.java -o output [--platform android-35] [--min-api 21] [--classpath lib.jar]
Android2Smali bytecode input.jar -o output [--platform android-35] [--min-api 21] [--classpath lib.jar]
Android2Smali dex classes.dex -o output
Android2Smali smali input-directory -o output.dex

Android2Smali apk decode app.apk -o decoded
Android2Smali apk build decoded -o app-rebuilt.apk
```

Global options: `--verbose`, `--quiet`, `--json`, `--config <FILE>`, `--keep-intermediates`.

Progress stages are printed to stderr for every conversion (compile, DEX, disassemble/assemble, publish, APK decode/rebuild). `--verbose` additionally streams external tool output live and logs resolved command lines, selected platforms, and per-stage timings. `--quiet` suppresses progress; `--json` keeps stdout strictly machine-readable while progress and diagnostics stay on stderr.

Kotlin/Java/bytecode output uses `output/smali/`, `output/dex/classes.dex` (plus additional multidex files), and `output/metadata.json`. For `smali`, an output path ending in `.dex` writes that DEX file directly; any other path uses the directory layout.

Exit codes: `0` success, `2` invalid arguments, `3` missing prerequisite/platform/config, `4` external tool failure or timeout, `5` validation/I/O/installation error, `130` cancelled.

## Web UI

Start the local Axum server and open the printed URL:

```powershell
Android2Smali serve
# Android2Smali web UI: http://127.0.0.1:3000
Android2Smali serve --host 127.0.0.1 --port 3000 --keep-intermediates
```

The browser workbench is a small dependency-free HTML/CSS/JS site served by the Rust binary. It uses a modern black-and-white shadcn-style theme with JetBrains Mono typography, a light/dark monochrome toggle, and exposes every CLI workflow:

- System: server health, `doctor`, resolved tools, installed Android platforms (including optional Sable latest lookup), and the managed installer with dry-run and real install modes.
- Kotlin → Smali, Java → Smali, Bytecode → Smali: upload files or folders, or paste source text, with platform, minimum API, classpath, and intermediate-workspace options.
- Live Kotlin → Smali: runs the same real `kotlinc → D8 → Baksmali` translation path as `translate` and displays the generated Smali by file or combined, with copy/download actions and no output-directory packaging. Repeats with identical inputs hit the exact-input cache and show a **Cache hit** badge.
- DEX → Smali, Smali → DEX (file or directory layout).
- APK Decode and APK Rebuild (folder uploads preserve relative paths).
- Every conversion result exposes file download links, a ZIP archive download, the JSON pipeline report, and an option to delete the stored job output.

Uploaded files are written to temporary per-request directories and removed after the request. Conversion outputs are stored under `<project-root>/.Android2Smali/web-output/<job-id>/` until deleted from the UI or via the API. The server binds to `127.0.0.1` by default and has no authentication; keep it on loopback unless you add your own access controls.

### JSON API

All API routes return JSON (`{ "success": false, "error": { "kind", "message", "exit_code" } }` on failure, with the matching CLI exit code).

| Method | Route | Description |
|---|---|---|
| `GET` | `/api/health` | Server version, project root, config and output paths. |
| `GET` | `/api/doctor` | Toolchain checks and overall readiness. |
| `GET` | `/api/tools` | How each external tool was resolved. |
| `GET` | `/api/platforms?available=true` | Installed platforms/Build Tools and optional Sable latest release. |
| `POST` | `/api/install` | JSON `{ "dry_run": true|false }`; dry-run makes no changes. |
| `POST` | `/api/translate` | Multipart Kotlin source → live Smali JSON (`KotlinTranslation`). |
| `POST` | `/api/kotlin`, `/api/java`, `/api/bytecode` | Multipart conversion jobs with `files`, optional pasted `source` + `filename`, `platform`, `min_api`, `classpath`, `classpath_files`, `keep_intermediates`. |
| `POST` | `/api/dex` | Multipart DEX disassembly. |
| `POST` | `/api/smali` | Multipart Smali assembly with `layout=dex_file|directory`. |
| `POST` | `/api/apk/decode`, `/api/apk/build` | Multipart Apktool decode/rebuild. |
| `GET` | `/api/outputs/{job}` | List stored output files. |
| `GET` | `/api/outputs/{job}/archive` | Download the job output as a ZIP archive. |
| `GET` | `/api/outputs/{job}/file/{path}` | Download a single stored output file. |
| `POST` | `/api/outputs/{job}/delete` | Delete a stored job output directory. |

Multipart file fields use the browser-supplied relative filename, including folder uploads (`webkitdirectory`); the server strips a common top-level folder and rejects absolute paths, parent traversal, and drive/colon paths before writing into its temporary workspace.

## Configuration

Precedence is defaults → TOML config → environment variables → CLI flags. Use `--config <FILE>`, set `ANDROID2SMALI_CONFIG`, or place the file at `%APPDATA%\android2smali\config.toml` (Windows) or `~/.config/android2smali/config.toml`.

```toml
[android]
sdk = "F:/androidSdk"
platform = "android-35"
build_tools = "35.0.0"

[tools]
java = "java"
javac = "javac"
kotlinc = "kotlinc"
kotlin_stdlib = "C:/kotlin/lib/kotlin-stdlib.jar"
baksmali = "C:/Android2Smali/tools/baksmali.jar"
smali = "C:/Android2Smali/tools/smali.jar"
apktool = "apktool"
d8 = "F:/androidSdk/build-tools/35.0.0/d8.bat"

[build]
min_api = 21
keep_intermediates = false
timeout_secs = 600
java_release = 8
include_kotlin_stdlib = true
```

Relative tool and SDK paths in a config file are resolved relative to the config file. Environment overrides: `ANDROID_HOME`/`ANDROID_SDK_ROOT`, `ANDROID2SMALI_CONFIG`, `ANDROID2SMALI_HOME`, `ANDROID2SMALI_WORK_DIR`, `ANDROID2SMALI_CACHE_DIR`, `ANDROID2SMALI_DISABLE_CACHE`, `ANDROID2SMALI_PLATFORM`, `ANDROID2SMALI_BUILD_TOOLS`, `ANDROID2SMALI_MIN_API`, `ANDROID2SMALI_TIMEOUT_SECS`, `A2S_JAVA`, `A2S_JAVAC`, `A2S_KOTLINC`, `A2S_KOTLIN_STDLIB`, `A2S_BAKSMALI`, `A2S_SMALI`, `A2S_APKTOOL`, `A2S_D8`. `JAVA_HOME` and `KOTLIN_HOME` are also discovered when they provide a complete distribution. JAR paths are run through `java -jar` (D8 via `-cp <jar> com.android.tools.r8.D8`).

Intermediate workspaces are created under `.Android2Smali/work/` and removed after successful or failed runs unless `--keep-intermediates` is passed. Successful live translations are cached under `<project-root>/.Android2Smali/cache/translate/v1/` (or `<ANDROID2SMALI_CACHE_DIR>/v1/`) keyed by the exact content of every input; cached entries are validated and can be deleted safely.

## Android API handling

The selected Android SDK platform supplies the `android.jar` library used when compiling code that references Android APIs.

`android.jar` contains API stubs for compilation. It is not an Android runtime and should not be packaged into the output.

D8's minimum Android API setting (`--min-api`) is separate from the SDK platform selected for compilation. Android2Smali should expose both settings rather than treating them as interchangeable.

## How the pipeline works

For Kotlin input, Android2Smali invokes the Kotlin compiler to produce JVM class files. D8 then converts those class files and their required program dependencies into DEX. Baksmali disassembles the resulting DEX into Smali source.

For Java input, `javac` produces the class files before the D8 and Baksmali stages.

For existing DEX or Smali input, Android2Smali runs only the relevant disassembly or assembly stage. APK operations are delegated to Apktool.

Each job should use an isolated temporary workspace. Intermediate files should remain separate from the user's source files and final output. External processes should be started with argument lists rather than shell-built command strings.

## Development checks

Run these checks before submitting changes:

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Integration tests should use small, redistributable fixtures and verify the actual output of the external tools. A successful process exit alone is not enough: tests should check that expected DEX or Smali files exist and are non-empty.

Useful cases include:

- A Kotlin file with a `main` function.
- A Java class with a `main` method.
- A valid DEX file.
- A valid Smali class.
- A test APK that can be decoded and rebuilt.
- Missing tools and missing SDK platforms.
- Invalid source, DEX, and Smali input.
- Paths containing spaces and non-ASCII characters.
- Repeated runs to catch stale intermediate files.

## Project principles

- Use existing compiler and bytecode tools instead of reimplementing them.
- Keep the Rust code responsible for orchestration, configuration, diagnostics, and file management.
- Pass process arguments safely; do not construct shell commands from user input.
- Preserve useful stdout and stderr when a tool fails.
- Report which pipeline stage failed and include the relevant tool output.
- Keep temporary workspaces isolated and clean them up reliably.
- Verify downloaded artifacts and pin tool versions where practical.
- Do not claim a conversion succeeded unless the expected output was produced.

## License

The project license has not been specified yet.
