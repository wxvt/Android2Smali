# Development

## Checks

Run these before submitting changes:

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`Cargo.toml` declares Axum 0.8 with the `multipart` feature. Running `cargo check`/`cargo test` resolves dependencies and updates `Cargo.lock` as needed.

The web frontend is plain static files with no build step. A quick syntax check when Node.js is available:

```powershell
node --check web/app.js
```

## Test suites

Integration tests live under `tests/` and use real tools where possible:

| File | Focus |
|---|---|
| `tests/kotlin_pipeline.rs` | Kotlin source → DEX → Smali |
| `tests/java_pipeline.rs` | Java source → DEX → Smali |
| `tests/dex_disassembly.rs` | DEX → Smali, invalid DEX failure |
| `tests/smali_assembly.rs` | Smali → DEX and round-trip disassembly |
| `tests/apk_decode.rs` | Apktool decode (and rebuild where covered) |
| `tests/kotlin_translate.rs` | Live translation: vendored Android 37 fallback, human Smali output, compiler diagnostics, non-Kotlin rejection |
| `tests/install.rs` | Managed installer: present tools skip (7 items), dry-run makes no changes, managed SDK fallback |
| `tests/toolchain_detection.rs` | Missing tools, SDK/platform resolution, config/env errors |

Unit tests inside `src/` cover pieces such as Sable version parsing, GitHub JSON parsing, vendored platform scanning, and pinned artifact metadata.

### Test integrity

- Tests must use the real upstream tools for integration coverage; do not fabricate tool outputs.
- Mocks are acceptable for process-layer unit tests.
- Environment-dependent tests may skip only with an explicit reason; report what actually ran.
- Never claim a test passed unless it was executed.

## Fixtures

```text
examples/
├── kotlin/Hello.kt            # fun main() { println("HI") }
├── java/Hello.java            # public class Hello { main ... }
├── smali/com/example/Hello.smali
└── apk/test.apk               # small redistributable APK fixture
```

## Local environment

A configured checkout may rely on:

- A system JDK and Android SDK (`ANDROID_HOME`/`ANDROID_SDK_ROOT`), or
- Project-local `vendor/AndroidSDKPlatforms/API_37/android.jar` + `vendor/kotlin/kotlinc/` + `tools/baksmali-3.0.10-fat.jar`, `tools/smali-3.0.10-fat.jar`, and D8 from an installed SDK/build tools, or
- Fully managed project-local tools installed by `Android2Smali install`.

Configuration precedence is documented in [Configuration](configuration.md).

## Manual verification checklist

CLI:

```powershell
Android2Smali doctor
Android2Smali tools --json
Android2Smali platforms
Android2Smali install --dry-run --json
Android2Smali translate examples/kotlin/Hello.kt --platform android-37
Android2Smali kotlin examples/kotlin/Hello.kt -o out/verify-kotlin --platform android-37
Android2Smali java examples/java/Hello.java -o out/verify-java
Android2Smali dex out/verify-kotlin/dex/classes.dex -o out/verify-dex
Android2Smali smali examples/smali -o out/verify-smali.dex
Android2Smali apk decode examples/apk/test.apk -o out/verify-decoded
Android2Smali apk build out/verify-decoded -o out/verify-rebuilt.apk
```

Web:

```powershell
Android2Smali serve --host 127.0.0.1 --port 3000
```

Exercise `/api/health`, doctor/tools/platforms, installer dry-run, each conversion route, live translation, nested file download, archive download, and deletion. See [Web UI](web-ui.md) for the UI checklist and [HTTP API](api.md) for request formats.

## Code guidelines

- Integrate upstream tools; do not implement compilers, parsers, assemblers, disassemblers, or APK decoders from scratch.
- Pass arguments separately; never build shell command strings.
- Preserve stdout/stderr on tool failures and include stage/tool/exit information.
- Keep changes consistent with module boundaries and focused functions.
- Do not add dependencies without a concrete requirement.
- Do not silently modify system environment or `PATH`.
- Add tests for new behavior; keep environment-dependent tests explicit about skips.
