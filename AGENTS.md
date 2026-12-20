# Android2Smali — AGENTS.md

## WARNING: DON'T INSTALL ANYTHING IF IT EXISTS ALREADY, FIRST CHECK THEN TELL THE HUMAN TO DO THAT. DON'T WASTE TOKENS UNLESS YOU CODE. 

## 1. Mission

Build Android2Smali as a native Rust CLI integrating established open-source JVM and Android tooling.

Android2Smali must support:

- Kotlin source → JVM bytecode → DEX → Smali.
- Java source → JVM bytecode → DEX → Smali.
- DEX → Smali.
- Smali → DEX.
- APK → decoded resources, manifest and Smali.
- Android SDK/platform discovery and Android API classpaths.
- JAR/class → DEX → Smali.
- Optional full Android Gradle project support in a later phase.

**Do not implement compilers, parsers, assemblers, disassemblers or APK decoders from scratch. Integrate existing projects.**

Rust owns orchestration, configuration, process management, validation, diagnostics and output handling.

## 2. Existing open-source stack

Use upstream tools rather than reinventing functionality.

| Tool | Responsibility |
|---|---|
| Kotlin CLI compiler | Kotlin → JVM bytecode |
| JDK `javac` | Java → JVM bytecode |
| Android D8 | JVM bytecode → DEX |
| Baksmali | DEX → Smali |
| Smali | Smali → DEX |
| Apktool | APK decoding/rebuilding |
| Android SDK | Android platforms, `android.jar`, Build Tools |
| Gradle + Android Gradle Plugin | Optional full Android project builds |

Official repositories/documentation:

- Kotlin: https://github.com/JetBrains/kotlin
- OpenJDK: https://github.com/openjdk/jdk
- Android SDK: https://developer.android.com/tools
- D8: https://developer.android.com/tools/d8
- Smali/Baksmali: https://github.com/google/smali
- Apktool: https://github.com/iBotPeaches/Apktool
- Gradle: https://github.com/gradle/gradle
- Android Gradle Plugin: https://developer.android.com/build

Verify repository ownership, releases, artifact coordinates, compatibility and licenses before selecting versions.

Do not integrate JADX into the required conversion pipeline. It is an optional DEX/APK-to-Java decompiler, not a Smali disassembler.

## 3. Architecture

Use a modular Rust application.

```text
READ ARCHITECTURE.md```

Do not create empty modules or unnecessary abstractions. Introduce files when implementing their functionality.

### Module responsibilities

- `main.rs`: initialize logging, parse arguments, dispatch commands and set exit codes.
- `cli/mod.rs`: CLI definitions, arguments, validation and command dispatch.
- `core/pipeline.rs`: coordinate conversion stages.
- `core/workspace.rs`: isolated temporary directories and cleanup.
- `core/config.rs`: configuration, defaults and tool paths.
- `core/error.rs`: application errors and structured tool failures.
- `toolchain/process.rs`: safe subprocess execution, timeout, cancellation and output capture.
- `toolchain/kotlin.rs`: Kotlin compiler adapter.
- `toolchain/java.rs`: Java compiler adapter.
- `toolchain/d8.rs`: D8 adapter.
- `toolchain/smali.rs`: Smali assembler adapter.
- `toolchain/baksmali.rs`: Baksmali disassembler adapter.
- `toolchain/apktool.rs`: Apktool adapter.
- `android/sdk.rs`: Android SDK discovery.
- `android/platform.rs`: installed platform and Build Tools resolution.
- `output/writer.rs`: output layout, validation and packaging.

Keep the CLI independent of the compiler implementation. Future interfaces must reuse `core`.

## 4. Rust dependencies

Start with a small dependency set.

```toml
[dependencies]
clap = { version = "4", features = ["derive"] }
tokio = { version = "1", features = ["full"] }
anyhow = "1"
thiserror = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
which = "7"
tempfile = "3"
walkdir = "2"
```

Add dependencies only when a concrete requirement exists.

Use `cargo add` for dependency installation and commit `Cargo.lock`.

Do not add an HTTP framework, GUI framework, database, plugin framework or download manager to the initial CLI.

## 5. Human environment setup

Document and verify these prerequisites. Do not silently install system-wide software.

### Rust

Install Rust using:

https://rustup.rs/

Verify:

```powershell
rustc --version
cargo --version
```

### Java

Install a supported JDK distribution.

Required commands:

```powershell
java -version
javac -version
```

Verify compatibility with the selected Kotlin compiler, D8 and Apktool versions. Do not assume every tool supports the same Java version.

### Kotlin compiler

Install the official Kotlin command-line compiler:

https://kotlinlang.org/docs/command-line.html

Verify:

```powershell
kotlinc -version
```

### Android SDK

Install Android SDK Command-line Tools and required platform/build-tools packages.

Example:

```powershell
sdkmanager --list
sdkmanager "platform-tools"
sdkmanager "platforms;android-35"
sdkmanager "build-tools;35.0.0"
```

These are example versions, not guaranteed latest versions. Select and pin versions verified to exist and work.

Set SDK environment variables:

```powershell
$env:ANDROID_HOME = "F:\androidSdk"
$env:ANDROID_SDK_ROOT = "F:\androidSdk"
```

Verify:

```powershell
Test-Path "$env:ANDROID_HOME\platforms\android-35\android.jar"
```

D8 should be resolved from the selected Build Tools installation.

### Baksmali and Smali

Use compatible upstream releases.

Verify the selected release provides the required CLI commands:

```text
disassemble
assemble
```

Configure JAR locations explicitly if they are not on PATH.

### Apktool

Install a supported official release and verify:

```powershell
apktool --version
```

### Human installation policy

- Android2Smali must not silently modify PATH or system environment variables.
- Android2Smali must not silently install Java, Kotlin or Android SDK components.
- `Android2Smali doctor` must explain missing prerequisites and provide installation guidance.
- Allow explicit configuration of tool paths.
- Support environment variables and a user configuration file.
- Never download and execute unverified binaries.
- Pin tool versions and verify SHA-256 checksums for managed downloads.
- Respect upstream licenses and redistribution requirements.

## 6. Conversion pipelines

### Kotlin → Smali

```text
.kt
 │
 ▼
Kotlin/JVM compiler
 │
 ▼
.class files
 │
 ▼
D8 + required program dependencies
 │
 ▼
.dex
 │
 ▼
Baksmali
 │
 ▼
.smali
```

Requirements:

- Invoke the real Kotlin compiler.
- Preserve compiler diagnostics.
- Support Kotlin standard-library dependencies.
- Support multiple source files.
- Support user-supplied classpaths.
- Support Android platform APIs through the selected `android.jar`.
- Verify generated class files before D8.
- Verify fresh DEX output before disassembly.
- Never generate illustrative or fabricated Smali.

### Java → Smali

```text
.java
 │
 ▼
javac
 │
 ▼
.class files
 │
 ▼
D8
 │
 ▼
.dex
 │
 ▼
Baksmali
 │
 ▼
.smali
```

Requirements:

- Use the actual JDK compiler.
- Support classpaths and multiple source files.
- Support Android platform APIs.
- Handle Java language/API compatibility.
- Verify compiler output before continuing.

### DEX → Smali

```text
.dex → Baksmali → .smali
```

Requirements:

- Support standalone DEX files.
- Support multidex inputs.
- Preserve class descriptors and method information.
- Produce deterministic output paths.
- Report invalid or unsupported DEX files accurately.

### Smali → DEX

```text
.smali → Smali assembler → .dex
```

Requirements:

- Support directories of Smali files.
- Support configurable output paths.
- Preserve assembler diagnostics.
- Validate generated DEX files.

### APK → decoded project

Use Apktool.

```text
.apk → Apktool → decoded resources + manifest + Smali
```

Requirements:

- Support decode operations.
- Support rebuild operations where applicable.
- Preserve Apktool diagnostics.
- Do not claim Apktool output is identical to the original APK.
- Do not implement APK resource decoding manually.

### JAR / class → Smali

```text
.class / .jar → D8 → .dex → Baksmali → .smali
```

Support classpath and dependency handling. Clearly distinguish program inputs from library inputs.

## 7. Android SDK integration

Android support is a core feature.

Implement:

- `ANDROID_HOME` and `ANDROID_SDK_ROOT` discovery.
- SDK directory validation.
- Installed platform enumeration.
- `android.jar` resolution.
- Build Tools version enumeration.
- D8 resolution.
- Platform selection by API level.
- Explicit user overrides.
- Useful diagnostics when a requested platform is missing.

Example:

```powershell
Android2Smali platforms
Android2Smali doctor
Android2Smali kotlin Main.kt --platform android-35
```

Important distinctions:

- `android.jar` provides Android API definitions for compilation and D8 library resolution.
- It is not the Android runtime implementation to package into an application.
- D8's minimum API option controls DEX compatibility and is separate from compile-time platform selection.
- Compile-time API availability does not guarantee runtime availability on every Android version.
- Kotlin runtime dependencies must be handled separately from Android framework libraries.

Do not automatically bundle Android platform JARs without checking licensing and distribution terms.

## 8. Process execution

All external tools must go through a shared process layer.

Use `tokio::process::Command` or standard `std::process::Command` where appropriate.

Requirements:

- Pass executable and arguments separately.
- Never concatenate shell commands.
- Never use `sh -c`, `cmd /c`, PowerShell command interpolation or `shell: true` for tool invocation.
- Capture stdout and stderr.
- Preserve exit status.
- Support timeouts and cancellation.
- Handle Ctrl+C and terminate child processes.
- Handle paths containing spaces and Unicode.
- Avoid leaking environment secrets.
- Limit captured output where necessary.
- Include executable path and sanitized arguments in verbose diagnostics.

Every adapter must return structured results.

Example conceptual result:

```rust
pub struct ProcessOutput {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}
```

Do not discard stderr when a process fails.

## 9. Workspace and output management

Each compilation must use an isolated workspace.

Example:

```text
.Android2Smali/
└── work/
    └── job-unique-id/
        ├── source/
        ├── classes/
        ├── dex/
        ├── smali/
        └── logs/
```

Requirements:

- Unique workspace per job.
- No collisions between concurrent jobs.
- Do not mutate original source files.
- Prevent path traversal.
- Remove stale generated output before rebuilding.
- Clean temporary workspaces after completion unless retention is requested.
- Support `--keep-intermediates`.
- Never return stale output from previous runs.
- Ensure generated paths remain within the selected output directory.

Recommended output:

```text
output/
├── smali/
├── dex/
│   └── classes.dex
└── metadata.json
```

Intermediate JVM classes should be retained only when requested or configured.

## 10. CLI interface

Implement a consistent command structure.

```text
Android2Smali kotlin <source> -o <output>
Android2Smali java <source> -o <output>
Android2Smali dex <input> -o <output>
Android2Smali smali <input> -o <output>
Android2Smali apk decode <input> -o <output>
Android2Smali apk build <input>
Android2Smali bytecode <input> -o <output>
Android2Smali platforms
Android2Smali doctor
Android2Smali tools
Android2Smali --version
Android2Smali --help
```

Support common options:

```text
--platform
--min-api
--classpath
--output
--verbose
--quiet
--keep-intermediates
--config
```

CLI requirements:

- Helpful usage messages.
- Consistent exit codes.
- Errors written to stderr.
- Machine-readable JSON mode where useful.
- Progress messages must not corrupt JSON output.
- Never report success before validating output files.

## 11. Toolchain configuration

Support:

1. Environment variables.
2. User configuration file.
3. Automatic discovery.
4. Explicit command-line overrides.

Example conceptual configuration:

```toml
[android]
sdk = "C:/Android/Sdk"
platform = "android-35"

[tools]
java = "java"
javac = "javac"
kotlinc = "kotlinc"
baksmali = "C:/Android2Smali/tools/baksmali.jar"
smali = "C:/Android2Smali/tools/smali.jar"
apktool = "apktool"

[build]
min_api = 21
keep_intermediates = false
```

D8 should normally be resolved from the selected Android Build Tools version.

Never hardcode a developer's local paths into source code.

## 12. Testing requirements

Use unit tests for Rust logic and integration tests for actual external tools.

### Required Rust checks

Run:

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Run these checks after meaningful changes.

### Kotlin integration fixture

`examples/kotlin/Hello.kt`:

```kotlin
fun main() {
    println("HI")
}
```

Expected:

- Kotlin compiler succeeds.
- JVM class output exists.
- D8 succeeds.
- DEX output exists and is non-empty.
- Baksmali succeeds.
- At least one `.smali` file exists.
- Output contains the compiled entry-point method.

### Java integration fixture

`examples/java/Hello.java`:

```java
public class Hello {
    public static void main(String[] args) {
        System.out.println("HI");
    }
}
```

Expected:

- `javac` succeeds.
- Class output exists.
- D8 produces DEX.
- Baksmali produces Smali.

### DEX integration test

Use DEX generated by a previous successful integration test.

Expected:

- Baksmali succeeds.
- Smali files exist.
- Invalid DEX input produces a clear failure.

### Smali assembly test

Use valid Smali fixture files.

Expected:

- Smali assembler succeeds.
- DEX output exists.
- Generated DEX can be disassembled again.

### APK integration test

Use a small, legally redistributable test APK.

Expected:

- Apktool decodes it.
- Manifest and resource directories exist.
- Smali output exists when the APK contains DEX code.

### Toolchain tests

Verify:

- Missing executable.
- Invalid executable path.
- Missing Android SDK.
- Missing Android platform.
- Missing `android.jar`.
- Missing D8.
- Missing Baksmali.
- Incompatible tool version.
- Invalid input file.
- Invalid output directory.

### Failure tests

Verify:

- Invalid Kotlin source.
- Invalid Java source.
- Invalid DEX.
- Invalid Smali.
- Missing dependency.
- Compiler timeout.
- Child process cancellation.
- Permission error.
- Output directory collision.
- Repeated compilation after changing source.
- Concurrent independent compilation jobs.

### Test integrity

- Never replace real integration tests with fabricated outputs.
- Mocks are permitted for process-layer unit tests.
- Real compiler tools must be used for integration tests.
- Skip environment-dependent tests only with explicit reasons.
- Report every test actually executed.
- Never claim a test passed if it was not run.

## 13. Security and reliability

- Never execute user-provided shell commands.
- Never use shell interpolation for tool execution.
- Validate input and output paths.
- Prevent path traversal.
- Use isolated workspaces.
- Bound subprocess execution time.
- Handle process cancellation.
- Verify downloaded artifacts and checksums.
- Do not execute unverified JAR files.
- Do not expose arbitrary filesystem access.
- Do not log source code unnecessarily.
- Respect upstream licenses.

## 14. Implementation order

Work incrementally. Prove each stage before adding more functionality.

### Phase 1 — Foundation

- Create Rust modules.
- Implement CLI.
- Implement shared process execution.
- Implement structured errors.
- Implement toolchain discovery.
- Implement `Android2Smali doctor`.

### Phase 2 — Kotlin pipeline

- Invoke Kotlin compiler.
- Verify JVM bytecode.
- Resolve Kotlin runtime dependencies.
- Invoke D8.
- Invoke Baksmali.
- Validate output.
- Add real integration test.

This is the first end-to-end milestone.

### Phase 3 — Java pipeline

- Implement `javac` adapter.
- Reuse D8 and Baksmali.
- Add integration tests.

### Phase 4 — DEX and Smali

- Implement DEX disassembly.
- Implement Smali assembly.
- Add round-trip tests.

### Phase 5 — Android SDK

- Implement platform discovery.
- Resolve `android.jar`.
- Resolve Build Tools and D8.
- Add API-level selection.
- Test Android API references.

### Phase 6 — APK support

- Integrate Apktool.
- Implement decode and build commands.
- Add APK fixtures and tests.

### Phase 7 — Advanced project support

- Investigate Gradle and Android Gradle Plugin integration.
- Support full Android project builds only after basic pipelines are stable.
- Avoid duplicating Gradle's dependency resolution and build logic.

## 15. Coding-agent instructions

- Inspect the existing repository before modifying it.
- Preserve useful existing assets.
- Do not rewrite working upstream tools.
- Do not create a custom Kotlin, Java, DEX or Smali parser.
- Do not generate fake Smali.
- Do not add unnecessary dependencies.
- Do not create placeholder modules just to match the directory tree.
- Keep functions focused and modules independently testable.
- Prefer small, compiling changes.
- Use idiomatic Rust and handle errors explicitly.
- Run formatting, compilation, lint and relevant tests.
- Verify external command syntax against the installed tool versions.
- Document compatibility limitations.
- Do not silently install system dependencies.
- Do not claim unexecuted tests passed.

Implement working code, not just documentation or architecture diagrams.

## 16. Definition of done

The initial Android2Smali release must:

1. Build successfully with Cargo.
2. Provide a working `Android2Smali doctor`.
3. Detect Kotlin, Java, Android SDK, D8 and Baksmali.
4. Compile actual Kotlin source into JVM bytecode.
5. Convert that bytecode into real DEX using D8.
6. Disassemble that DEX into real Smali using Baksmali.
7. Compile Java source through the same D8 and Baksmali stages.
8. Disassemble standalone DEX files.
9. Assemble valid Smali into DEX.
10. Report genuine diagnostics and nonzero exit codes on failures.
11. Pass the documented integration tests on a correctly configured machine.

Prioritize correctness, reuse and reproducibility over feature count.
