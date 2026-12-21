# Android2Smali Documentation

Android2Smali is a Rust CLI and local web workbench that converts between Kotlin, Java, JVM bytecode, Android DEX, Smali, and APK projects by orchestrating real upstream tools (`kotlinc`, `javac`, D8, Baksmali, Smali, Apktool, and the Android SDK).

It does not implement compilers, bytecode assemblers/disassemblers, or APK decoders from scratch.

## Documentation map

| Document | Contents |
|---|---|
| [Getting Started](getting-started.md) | Requirements, first build, checking the toolchain, and a first conversion |
| [CLI Reference](cli.md) | Every command, option, output layout, JSON mode, and exit code |
| [Pipelines](pipelines.md) | Input/output behavior and validation for each conversion workflow |
| [Managed Installation](install.md) | `install`, pinned artifacts, checksum verification, platform selection, and vendored fallbacks |
| [Configuration](configuration.md) | Config file schema, environment variables, precedence, and resolution order |
| [Web UI](web-ui.md) | `serve`, the black-and-white shadcn-style browser workbench, uploads, downloads, and stored outputs |
| [HTTP API](api.md) | Endpoints, multipart fields, JSON response shapes, errors, and output job lifecycle |
| [Architecture](architecture.md) | Module responsibilities, workspace model, process execution, and validation |
| [Development](development.md) | Checks, test suites, fixtures, and manual verification |
| [Troubleshooting](troubleshooting.md) | Common errors, exit codes, and fixes |

## Quick commands

```powershell
# Build
cargo build --release

# Check a local toolchain
Android2Smali doctor
Android2Smali tools

# Install missing tools into the project tools/ directory (verified downloads)
Android2Smali install --dry-run
Android2Smali install

# Conversion examples
Android2Smali kotlin examples/kotlin/Hello.kt -o out/hello
Android2Smali translate examples/kotlin/Hello.kt
Android2Smali java examples/java/Hello.java -o out/hello-java
Android2Smali dex classes.dex -o out/smali
Android2Smali smali examples/smali -o out/classes.dex
Android2Smali apk decode app.apk -o out/decoded
Android2Smali apk build out/decoded -o out/rebuilt.apk

# Local web UI + JSON API
Android2Smali serve
# http://127.0.0.1:3000
```

## Project status

Implemented:

- Kotlin source → JVM bytecode → DEX → Smali
- Live Kotlin → Smali translation without output packaging (`translate`)
- Java source → JVM bytecode → DEX → Smali
- JAR / `.class` / ZIP / class directory → DEX → Smali
- DEX → Smali (standalone and multidex)
- Smali directory → DEX (direct `.dex` or directory layout)
- APK decode and rebuild via Apktool
- Android SDK, platform, Build Tools, and D8 discovery
- Managed tool installation with pinned versions and SHA-256 verification
- Sable Android 37 platform support plus vendored API/Kotlin fallbacks
- `doctor`, `tools`, `platforms`, and `platforms --available`
- Local Axum web server with embedded monochrome black-and-white GUI and JSON API

Not yet implemented:

- Full Gradle / Android Gradle Plugin project builds
- Authentication or multi-user isolation for the web server
- Automatic background downloads (installation is always explicit via `install` or the web Installer)
