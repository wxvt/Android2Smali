# Getting Started

## Requirements

Android2Smali is a Rust application that delegates work to external JVM and Android tools. You can either provide those tools yourself or let the explicit managed installer fetch verified copies into the project directory.

### Rust

Install Rust with [rustup](https://rustup.rs/) and verify:

```powershell
rustc --version
cargo --version
```

The crate uses the Rust 2024 edition.

### External tools

| Tool | Used for |
|---|---|
| JDK (`java`, `javac`) | Java compilation and running JAR-based tools (Baksmali, Smali, Apktool, D8 JAR) |
| Kotlin CLI compiler (`kotlinc`, `kotlin-stdlib.jar`) | Kotlin compilation and live translation |
| Android SDK platform (`platforms/android-*/android.jar`) | Compile-time Android API definitions |
| Android SDK Build Tools (`d8`) | JVM bytecode → DEX |
| Baksmali | DEX → Smali |
| Smali | Smali → DEX |
| Apktool | APK decode and rebuild |

D8's minimum API setting (`--min-api`, default `21`) is independent from the compile-time Android platform selected with `--platform`.

## Build

```powershell
git clone <repository-url>
cd android2smali
cargo build --release
```

`Cargo.toml` declares Axum 0.8 with the `multipart` feature for the web server. The first Cargo command resolves dependencies and updates `Cargo.lock` if needed.

During development:

```powershell
cargo check --workspace
cargo test --workspace
```

## Check your environment

```powershell
Android2Smali doctor
Android2Smali tools
Android2Smali platforms
```

- `doctor` prints required checks (`java`, `javac`, `kotlinc`, `kotlin-stdlib`, Android SDK/platforms/Build Tools, `d8`, `baksmali`, `smali`, `apktool`) and exits nonzero when any are missing.
- `tools` shows how each tool path was resolved without requiring a ready platform.
- `platforms` lists installed Android platforms and Build Tools. Add `--available` to query Sable's `android-platforms` repository for its highest published platform.

Use `--json` on any of these commands for machine-readable output.

## Install tools explicitly

Android2Smali never downloads or installs tools during a conversion and never modifies `PATH` or system environment variables. Installation only happens when you invoke:

```powershell
Android2Smali install --dry-run
Android2Smali install
```

`--dry-run` reports what would be installed without downloading or creating files. A real install:

1. Checks configuration, environment variables, `PATH`, and project-local tools first.
2. Skips tools that are already available (`present`).
3. Downloads only missing components into `<project-root>/tools/` with pinned URLs, sizes, and SHA-256 checksums.

See [Managed Installation](install.md) for pinned versions, platform selection, and layout.

## Vendored fallbacks

The checkout may contain local fallbacks that require no download:

```text
vendor/
├── AndroidSDKPlatforms/API_37/android.jar   # Sable Android 37 API definitions
└── kotlin/kotlinc/                          # Kotlin compiler + kotlin-stdlib
```

- Kotlin compilation resolves `kotlinc` from managed, vendored, then ambient installations (after configured `[tools]` and `KOTLIN_HOME` checks).
- If no configured/ambient SDK platform is usable for the requested platform, Kotlin-to-Smali work can fall back to a matching vendored `API_N/android.jar`; with no platform requested it uses the highest vendored API when the SDK has no platform.
- The vendored files are optional. Removing `vendor/` does not break a fresh checkout as long as you run `Android2Smali install` (or provide tools through configuration/environment) before converting.

## First conversions

### Kotlin → Smali

```powershell
Android2Smali kotlin examples/kotlin/Hello.kt -o out/hello
```

Writes:

```text
out/hello/
├── smali/            # generated .smali files
├── dex/classes.dex   # validated DEX output
└── metadata.json     # input, tool, platform, DEX, and Smali metadata
```

### Live Kotlin → Smali translation

```powershell
Android2Smali translate examples/kotlin/Hello.kt
```

Prints generated Smali to stdout without creating an output directory. Add `--json` for structured `{ files: [{ path, contents }] }` output.

### Java → Smali

```powershell
Android2Smali java examples/java/Hello.java -o out/hello-java
```

### DEX → Smali and Smali → DEX

```powershell
Android2Smali dex out/hello/dex/classes.dex -o out/disassembled
Android2Smali smali out/disassembled/smali -o out/reassembled.dex
```

### APK workflows

```powershell
Android2Smali apk decode examples/apk/test.apk -o out/decoded
Android2Smali apk build out/decoded -o out/rebuilt.apk
```

`apk build` without `-o` writes `<project>_rebuilt.apk` next to the decoded project directory.

### Web GUI

```powershell
Android2Smali serve
# open http://127.0.0.1:3000
```

The server binds to loopback by default and has no authentication. Do not expose it to untrusted networks. See [Web UI](web-ui.md) and [HTTP API](api.md).
