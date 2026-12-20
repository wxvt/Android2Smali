# Managed Installation

`Android2Smali install` is the only command that downloads tools. Conversions never download anything, and Android2Smali never modifies `PATH` or system environment variables.

```powershell
Android2Smali install --dry-run
Android2Smali install
Android2Smali install --json
```

## What it does

1. Determines the project root (see [Project root](#project-root)).
2. Checks for each component in this order: explicit configuration, environment variables (`JAVA_HOME`, `KOTLIN_HOME`, `ANDROID_HOME`/`ANDROID_SDK_ROOT`), project-local managed tools, and `PATH`.
3. Reports already-available components as `present` and skips them.
4. For missing components, plans or installs a pinned artifact into `<project-root>/tools/`.
5. After a real install, re-resolves each component and validates downloaded content before moving it into place.

`--dry-run` performs checks and prints planned destinations (`would_install`) without creating directories, downloading, or modifying files.

## Report format

Human output prints one line per item:

```text
[present]     java                 java: ...; javac: ...
[would install] kotlinc            Kotlin compiler 2.5.0 (kotlinc + kotlin-stdlib) into `...`
```

`--json` output:

```json
{
  "success": true,
  "project_root": "C:/work/android2smali",
  "dry_run": false,
  "items": [
    {
      "name": "java",
      "status": "present",
      "detail": "...",
      "path": "...",
      "version": null
    }
  ]
}
```

Item names (7 total, always emitted in this order):

1. `java` (JDK providing both `java` and `javac`)
2. `kotlinc` (compiler + `kotlin-stdlib`)
3. `android-platform`
4. `android-build-tools`
5. `baksmali`
6. `smali`
7. `apktool`

Statuses: `present`, `installed`, `would_install`.

## Managed layout

```text
<project-root>/
└── tools/
    ├── jdk/                                   # Temurin JDK 21 (bin/java, bin/javac)
    ├── kotlin/                                # Kotlin 2.5.0 (bin/kotlinc, lib/kotlin-stdlib.jar)
    ├── android-sdk/
    │   ├── platforms/
    │   │   ├── android-37/android.jar         # Sable Android 37 API definitions
    │   │   └── android-35/android.jar         # Google API 35 if pinned/requested
    │   └── build-tools/35.0.0/                # D8 and Build Tools
    ├── baksmali-3.0.10-fat.jar
    ├── smali-3.0.10-fat.jar
    └── apktool_3.0.3.jar
```

The managed SDK can be combined with an incomplete ambient SDK: discovery searches the configured/ambient SDK first, then `tools/android-sdk` for missing platforms or Build Tools.

## Project root

Managed tools, vendor lookup, and web output storage use the project root resolved in this order:

1. `ANDROID2SMALI_HOME` environment variable, if set and non-empty.
2. Current working directory, if it looks like an Android2Smali checkout (contains `android2smali.toml`, `vendor/kotlin/`, `src/core/paths.rs`, or a `Cargo.toml` with `name = "android2smali"`).
3. Nearest ancestor of the running executable that looks like a checkout.
4. Current working directory.

For third-party use outside a checkout, set `ANDROID2SMALI_HOME` to select where managed tools live.

## Pinned artifacts

All downloads use pinned HTTPS URLs, expected byte sizes, and SHA-256 checksums. A mismatch fails the install (`install_error`, exit code `5`) before extraction or placement.

| Component | Version | Source | SHA-256 |
|---|---|---|---|
| JDK (Windows x64) | Temurin `21.0.13.1+2` | Adoptium GitHub release ZIP | `bbebea1469996b276683c9299c227b294f85c847039c82633218186a4ad4fbf2` |
| JDK (Windows arm64) | Temurin `21.0.12.1+1` | Adoptium GitHub release ZIP | `ccf2e51f527d542a70ba5794a600d3aac04b4e967950e227834c7566cb1bec7b` |
| JDK (Linux x64) | Temurin `21.0.13.1+2` | Adoptium GitHub release tar.gz | `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e` |
| JDK (Linux arm64) | Temurin `21.0.13.1+2` | Adoptium GitHub release tar.gz | `8c72816a6b308842d5ed1f13e5826b69c567da4784f7238d7e800efa71fe54b1` |
| JDK (macOS x64) | Temurin `21.0.13.1+2` | Adoptium GitHub release tar.gz | `1b5eff1741bb83d32e2e19aade71452bb42e40f047c01d3e178d438304c9a26d` |
| JDK (macOS arm64) | Temurin `21.0.13.1+2` | Adoptium GitHub release tar.gz | `48067f2b7c958ed104a9d8a5749be7d25220b0a356b4d1bcfaab3e16ad0b14` |
| Kotlin compiler | `2.5.0` | `kotlin-compiler-2.5.0.zip` from JetBrains GitHub release (91,490,731 bytes) | `eed3e0c994d7588d27f74e80c5623a97118006d78ed2c5bb756af97903815a27` |
| Baksmali | `3.0.10` | `baksmali-3.0.10-fat.jar` from `baksmali/smali` release (4,447,943 bytes) | `37ae4a41a8886e15c20b8362fa4250f96bbdb55e1a608199ad8b5dff068b588f` |
| Smali | `3.0.10` | `smali-3.0.10-fat.jar` from `baksmali/smali` release (5,384,623 bytes) | `32fa0e88a6c397b3922201adf5f3e534fbaed5a663c71d0c558c3ddce0af844a` |
| Apktool | `3.0.3` | `apktool_3.0.3.jar` from `iBotPeaches/Apktool` release (15,478,013 bytes) | `dbf930b076c6b9be08d57c449cacefc3bdd6b71ebd59b3066fc0e1f5b14f9423` |
| Android Build Tools (Windows) | `35.0.0` | `build-tools_r35_windows.zip` (59,878,107 bytes) | `5753c679a1b90bcf6fbc9945a2ce39dfb9e74f1df0831a1e1866ae5b594326f0` |
| Android Build Tools (Linux) | `35.0.0` | `build-tools_r35_linux.zip` (61,958,799 bytes) | `bd3a4966912eb8b30ed0d00b0cda6b6543b949d5ffe00bea54c04c81e1561d88` |
| Android Build Tools (macOS) | `35.0.0` | `build-tools_r35_macosx.zip` (76,857,898 bytes) | `530cdbd1ec315e1477624d7ed2f0f2962108d69f36eddba5894cef9ea2cedb48` |
| Android platform 37 (Sable) | `android-37` | `https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar` (43,044,472 bytes) | `bf1b4387cc7ca94fc6ef684f040d9d16fbf16248e181819f020736ea2053f177` |
| Android platform 35 (Google) | `android-35` | `https://dl.google.com/android/repository/platform-35_r02.zip` (64,273,788 bytes) | `0988cacad01b38a18a47bac14a0695f246bc76c1b06c0eeb8eb0dc825ab0c8e0` |

Unsupported OS/architecture combinations fail with an install error instead of guessing a download.

## Android platform selection during install

- If `[android].platform` is set:
  - If that platform with `android.jar` is already installed in the SDK/managed SDK, it is reported `present`.
  - Otherwise the installer looks for a pinned artifact for that name (`android-37` Sable JAR or `android-35` Google archive).
  - Unsupported or unpinned names fail and list the pinned platforms; install them with `sdkmanager` or change the configuration.
- If no platform is configured:
  - If the SDK/managed SDK already has a platform with `android.jar`, the first such platform (platforms are listed newest API first) is reported `present`.
  - Otherwise pinned platform metadata and local `vendor/AndroidSDKPlatforms/API_N` directories are enumerated and the highest version with a pinned verified artifact is installed. Currently this is Sable `android-37`.

Platform names are validated to prevent path traversal.

## Android Build Tools selection during install

- If `[android].build_tools` is set and that version is installed with D8, it is reported `present`.
- If it requests a version other than the pinned managed `35.0.0` and it is missing, installation fails rather than downloading an unverified version.
- Otherwise the first installed Build Tools version containing D8 is reported `present`; if none exists, pinned `35.0.0` is installed.

## Download and extraction safety

- Downloads stream to a temporary staging directory with the artifact's expected byte count enforced.
- SHA-256 is verified before any extraction or placement.
- Archive extraction:
  - Strips a single common top-level directory.
  - Rejects absolute paths, parent-directory traversal, and escaping symlinks.
  - Validates expected contents (`bin/java` + `bin/javac`, `bin/kotlinc` + `lib/kotlin-stdlib.jar`, `android.jar`, or D8) before and after placement.
- JAR downloads are checked as valid ZIP/JAR archives before placement.
- Existing destination files are replaced only after the staged download validates.
- On Windows, transient rename/permission errors are retried and fall back to a staged copy with post-install validation.

## Vendored files are not required

`vendor/AndroidSDKPlatforms/API_37/android.jar` (same SHA-256 as Sable's `android-37/android.jar`) and `vendor/kotlin/kotlinc/` are optional local fallbacks for development. If `vendor/` is removed, a fresh user can still run `Android2Smali install` to fetch verified managed copies into `tools/`. Nothing is downloaded automatically on the first conversion.

## JSON and API

- CLI: `Android2Smali install --dry-run --json`
- Web/API: `POST /api/install` with JSON `{ "dry_run": true }` (or `false`). The installer runs on a blocking task; dry-run makes no changes.

See [HTTP API](api.md) for response statuses.
