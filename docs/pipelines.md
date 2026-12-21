# Pipelines and Workflows

Every conversion is staged in an isolated temporary workspace and uses real external tools. Android2Smali validates inputs before invoking tools and validates generated outputs before publishing them.

## Toolchain stages

| Pipeline | Stages |
|---|---|
| Kotlin → Smali | `kotlinc` compiles `.kt` → JVM `.class` files → D8 produces `.dex` → Baksmali disassembles `.dex` → publish `smali/`, `dex/`, `metadata.json` |
| Live Kotlin translation | `kotlinc` → D8 → Baksmali → collect Smali text in memory (no output packaging) |
| Java → Smali | `javac --release <java_release>` → D8 → Baksmali → publish |
| Bytecode → Smali | D8 on `.jar`/`.class`/`.zip`/class directories → Baksmali → publish |
| DEX → Smali | Validate/stage DEX input → Baksmali → publish |
| Smali → DEX | Validate Smali tree → Smali assembler → validate DEX → publish DEX file or directory layout |
| APK decode | Apktool decode → verify `AndroidManifest.xml` and `apktool.yml` |
| APK build | Apktool build → publish APK |

## Kotlin pipeline

Command: `Android2Smali kotlin <SOURCE>... -o <DIR>` (or `POST /api/kotlin`).

Steps:

1. Validate each source is a regular `.kt` file.
2. Resolve `min_api` (CLI/option → config → default `21`, must be > 0).
3. Resolve the Android platform (see [Android platform resolution](#android-platform-resolution)).
4. Build the compile classpath: selected `android.jar` first, then user classpath entries (must exist), then Kotlin stdlib when `[build].include_kotlin_stdlib` is true (default).
5. Compile with `kotlinc` targeting `jvm_target_for_release(java_release)` (`1.8` for release ≤ 8, otherwise the number).
6. Collect generated `.class` files and add `kotlin-stdlib.jar` as a D8 program input when enabled, so the DEX includes the standard library.
7. Run D8 with `--release --min-api <n> --lib <android.jar and classpath> --output <dex dir> <program inputs>`.
8. Validate every produced DEX file (magic `dex\n`, numeric version, length ≥ 112 bytes).
9. Disassemble DEX files with Baksmali.
10. Validate the Smali tree (directory, non-empty `.smali` files) and publish.

Before publishing, previous generated artifacts in the output directory (`smali/`, `dex/`, `metadata.json`) are cleared so stale output from an earlier run cannot be returned.

## Live Kotlin → Smali translation (`translate`)

Command: `Android2Smali translate <SOURCE>...` (or `POST /api/translate`).

This is the lightweight version of the Kotlin pipeline:

- Invokes real `kotlinc`, D8, and Baksmali.
- Does not create an output directory, copy DEX files, or write `metadata.json`.
- Returns the generated Smali files keyed by path relative to the Smali root, sorted by path.
- Preserves tool diagnostics and returns a structured error on failure.
- Fails with `invalid_output` if no `.smali` files are produced.

Successful translations are cached by exact input identity, so repeating an identical translation returns the same Smali immediately without invoking `kotlinc`, D8, or Baksmali:

- The SHA-256 cache key covers the pipeline/cache schema and crate version, effective `min_api`/JVM target/stdlib flag, selected Android platform name and `android.jar` bytes, ordered source labels (stable paths relative to their common source root) and exact source bytes, ordered user classpath entries after the platform JAR (directory trees recursively by relative path and exact file bytes), kotlinc launcher plus all adjacent and distribution `lib` JARs, Kotlin stdlib bytes, D8/Baksmali tools and companion JARs, the configured and launcher-selected Java runtimes (binary bytes, `release` bytes, and `lib/modules` / `rt.jar` bytes when present), and tracked environment variables (`JAVA_HOME`, `JDK_HOME`, `KOTLIN_HOME`, Java/Kotlin option and launcher variables, `CLASSPATH`, `PATH`, `PATHEXT`, and locale variables). Source and classpath bytes are always read fresh; large distribution files are hashed once per running process and reused while their metadata is unchanged.
- Entries are stored atomically under `<project-root>/.Android2Smali/cache/translate/v1/<key-prefix>/<key>.json` with a deterministic integrity digest. Missing, malformed, mismatched, or tampered entries are ignored (and corrupt files removed), then the real tools run again.
- Only successful, non-workspace results are stored. Failures are never cached.
- `--keep-intermediates` (CLI, config, or request flag) bypasses both cache reads and writes so a fresh workspace path is always produced.
- `ANDROID2SMALI_CACHE_DIR` overrides the cache base directory (entries live under its `v1/` subdirectory). `ANDROID2SMALI_DISABLE_CACHE=1|true|yes|on` disables caching. Deleting the cache directory is always safe.
- The JSON result adds `"cache_hit": true` for validated cache hits and `"cache_hit": false` for fresh compiles. Cached results have `"workspace": null`.

The Rust library exposes:

- `translate::translate_kotlin_to_smali(config, runner, &[source_paths], &options)`
- `translate::translate_kotlin_source_to_smali(config, runner, source_name, source_text, &options)`

`KotlinToSmaliOptions` contains `platform`, `min_api`, `classpath`, and `keep_intermediates`. The second function requires `source_name` to be a plain `.kt` filename with no directory components, colon, or NUL.

## Java pipeline

Command: `Android2Smali java <SOURCE>... -o <DIR>` (or `POST /api/java`).

- Uses the real JDK `javac` with `--release <java_release>` (default `8`).
- Resolves the Android platform and classpath the same way as Kotlin.
- Runs D8 on generated `.class` files, validates DEX, disassembles with Baksmali, and publishes `smali/`, `dex/`, and `metadata.json`.

## Bytecode pipeline

Command: `Android2Smali bytecode <INPUT>... -o <DIR>` (or `POST /api/bytecode`).

- Program inputs are `.jar`, `.class`, `.zip`, or class directories.
- User classpath entries are passed as D8 library inputs and are separate from program inputs.
- D8 → validate DEX → Baksmali → publish `smali/`, `dex/`, and `metadata.json`.

## DEX disassembly

Command: `Android2Smali dex <INPUT>... -o <DIR>` (or `POST /api/dex`).

- Accepts standalone `.dex` files or directories containing `.dex` files.
- Validates inputs before calling Baksmali.
- Supports multidex; all staged DEX files are disassembled.
- Publishes `smali/`, `dex/` (the staged DEX inputs), and `metadata.json`.

## Smali assembly

Command: `Android2Smali smali <INPUT> -o <DEX_OR_DIR>` (or `POST /api/smali`).

- Input must be a directory containing at least one non-empty `.smali` file.
- Smali assembler output is validated before publishing.
- Output ending in `.dex` writes that file directly and records it in metadata.
- Any other output path uses the directory layout: `dex/classes.dex` and `metadata.json`.

## APK workflows

### Decode

`Android2Smali apk decode <APK> -o <DIR>` (or `POST /api/apk/decode`).

- Requires a regular file with ZIP/APK magic (`PK`) and minimum size.
- Existing decoded output is prepared/cleared before running Apktool.
- Success requires both `AndroidManifest.xml` and `apktool.yml` in the output directory.
- Apktool diagnostics are preserved on failure.

### Rebuild

`Android2Smali apk build <PROJECT> [-o <APK>]` (or `POST /api/apk/build`).

- Requires an existing decoded project directory (for example one containing `apktool.yml` and `AndroidManifest.xml`).
- Default output is `<project>_rebuilt.apk` next to the project.
- Apktool output is not guaranteed to match the original APK byte-for-byte.

## Android platform resolution

Compile-time platform resolution order:

1. If a platform is requested (`--platform` / API field / config `[android].platform`):
   1. Search configured/ambient SDK (`--config`, `ANDROID_HOME`/`ANDROID_SDK_ROOT`) with project-managed SDK components (`tools/android-sdk`) as fallback.
   2. If not found there, search vendored `vendor/AndroidSDKPlatforms/API_N/android.jar` by name (`android-37`) or API number (`37`).
   3. Otherwise fail with `platform_not_found` or `missing_dependency` if the platform directory exists but `android.jar` is missing.
2. If no platform is requested:
   1. Use the newest installed SDK platform (configured, ambient, or project-managed).
   2. If the SDK is unavailable or has no usable platform, use the highest vendored `vendor/AndroidSDKPlatforms/API_N/android.jar`.
   3. If none exists, proceed without an `android.jar` (compilation may still work for pure JVM code).

### `android.jar` is compile-time only

`android.jar` supplies API stubs for compilation and D8 library resolution. It is not the Android runtime and must not be packaged into an APK/DEX.

### `--min-api` vs `--platform`

- `--platform` selects the compile-time API definitions.
- `--min-api` controls D8 DEX compatibility.
- Compile-time API availability does not guarantee runtime availability on every Android version.

## Output validation summary

- Kotlin/Java source extensions and existence are checked before compiling.
- DEX inputs are checked for the `dex\n` header and minimum size.
- DEX outputs are validated before publishing.
- Smali trees must contain non-empty `.smali` files.
- APK inputs and rebuilt APKs are checked for ZIP magic (`PK`).
- Output directory collisions with non-directories and unsafe relative paths are rejected.
- No conversion reports success unless expected files were produced and validated.
