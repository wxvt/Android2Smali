# HTTP API

The Axum server exposes the same workflows as the CLI plus output storage routes. All API routes except downloads return JSON. Routes use Axum 0.8 path syntax (`{job}`, `{*path}`).

Base URL with defaults: `http://127.0.0.1:3000`.

## Error envelope

Handler errors return the matching HTTP status with:

```json
{
  "success": false,
  "error": {
    "kind": "tool_failed",
    "message": "Kotlin compilation failed while running `kotlinc` ...",
    "exit_code": 4
  }
}
```

`kind` and `exit_code` match the CLI error mapping:

| CLI exit code | HTTP status |
|---|---|
| `2` | `400 Bad Request` |
| `3` | `412 Precondition Failed` |
| `4` | `502 Bad Gateway` |
| `130` | `408 Request Timeout` |
| other (`5`, …) | `500 Internal Server Error` |

Additional handler errors:

- Bad request/validation: `400`, `kind: "invalid_request"`, `exit_code: 2`
- Missing output job/file: `404`, `kind: "not_found"`, `exit_code: 5`
- Internal task failure: `500`, `kind: "server_error"`, `exit_code: 5`

Framework-level rejections (malformed JSON, missing multipart boundaries, oversized bodies, wrong content type) may return Axum's plain-text error responses before a handler runs. The bundled UI falls back to displaying the response text/status.

## Limits and request rules

- Maximum request body: **512 MiB** (`DefaultBodyLimit`, applies to all routes).
- Conversion, translate, and APK routes accept `multipart/form-data`.
- `POST /api/install` accepts JSON (`Content-Type: application/json`), body `{ "dry_run": true|false }`. Send `{}` for a real install.
- Text form fields are trimmed; empty text is treated as absent.
- Boolean fields accept `1`, `true`, `yes`, or `on` (case-insensitive).
- Integer fields (`min_api`) must parse as non-negative `u32`; `0` is rejected with `min_api must be greater than 0`.
- Uploaded file fields with an empty filename are ignored (matching empty browser file inputs).
- Duplicate upload paths are rejected.

## Multipart fields

| Field | Used by | Description |
|---|---|---|
| `files` | all multipart conversion/translate routes | Uploaded file(s), with browser-supplied relative filename. Required for bytecode, DEX, Smali, and APK routes; optional for source routes if `source` is provided. |
| `source` | `/api/kotlin`, `/api/translate`, `/api/java` | Pasted source text; used only when `files` is absent/empty. |
| `filename` | source routes with pasted `source` | Plain filename without directories; defaults to `Main.kt` or `Main.java`. |
| `platform` | kotlin/translate/java/bytecode | Compile-time Android platform (for example `android-37`). |
| `min_api` | kotlin/translate/java/bytecode | Positive D8 minimum API. |
| `classpath` | kotlin/translate/java/bytecode | Text field: one host-side classpath path per line. |
| `classpath_files` or `classpath` (file part) | kotlin/translate/java/bytecode | Uploaded classpath files/JARs written under the request temp directory. |
| `keep_intermediates` | all conversion/translate routes | Keep workspaces; effective if true here or server started with `--keep-intermediates`. |
| `layout` | `/api/smali` | `dex_file` (default; alias `dex`) writes `classes.dex`; `directory` writes `output/`. |

### Upload path sanitization

Every uploaded filename is normalized (`\` → `/`) and validated:

- Rejects empty names, leading `/`, `..`, `:` (drive/colon), NUL, and absolute path parts.
- Skips empty and `.` segments.
- If all uploaded paths share a single common first component **and** every path has at least two components, that first directory is stripped.
- Writes files below a per-request temporary directory; duplicate target paths are rejected.

## Read-only endpoints

### `GET /api/health`

```json
{
  "status": "ok",
  "version": "0.1.0",
  "project_root": "C:/work/android2smali",
  "output_root": "C:/work/android2smali/.Android2Smali/web-output",
  "config_path": "C:/work/android2smali/android2smali.toml",
  "keep_intermediates": false
}
```

`config_path` is `null` when no config file is active.

### `GET /api/doctor`

Returns HTTP 200 with a report; `success` is `false` when checks are missing (unlike the CLI, which exits `3`):

```json
{
  "success": true,
  "config_path": null,
  "checks": [
    { "name": "java", "status": "ok", "detail": "C:/.../java.exe" }
  ]
}
```

Check names include `java`, `javac`, `kotlinc`, `kotlin-stdlib`, `android-sdk`, `android-platforms`, `android-build-tools`, `d8`, `baksmali`, `smali`, and `apktool`. Statuses: `ok`, `skipped`, `missing`.

### `GET /api/tools`

```json
{
  "config_path": null,
  "tools": [
    { "name": "java", "status": "ok", "detail": "C:/.../java.exe" },
    { "name": "d8", "status": "missing", "detail": "..." }
  ]
}
```

### `GET /api/platforms`

Query `?available=true` (any other/absent value means false) adds `highest_sable_platform`.

```json
{
  "sdk_root": "C:/work/android2smali/tools/android-sdk",
  "platforms": [
    {
      "name": "android-37",
      "api_level": 37,
      "directory": "C:/work/android2smali/tools/android-sdk/platforms/android-37",
      "android_jar": "C:/work/android2smali/tools/android-sdk/platforms/android-37/android.jar"
    }
  ],
  "build_tools": [
    {
      "version": "35.0.0",
      "directory": "C:/work/android2smali/tools/android-sdk/build-tools/35.0.0"
    }
  ],
  "highest_sable_platform": {
    "name": "android-37",
    "api_level": 37,
    "jar_url": "https://raw.githubusercontent.com/Sable/android-platforms/refs/heads/master/android-37/android.jar"
  }
}
```

`highest_sable_platform` is omitted unless `available=true`. With `available=true`, the GitHub contents request runs on a blocking task.

## Installation endpoint

### `POST /api/install`

JSON request:

```json
{ "dry_run": true }
```

Returns `InstallReport` (see [Managed Installation](install.md)):

```json
{
  "success": true,
  "project_root": "C:/work/android2smali",
  "dry_run": true,
  "items": [
    {
      "name": "java",
      "status": "would_install",
      "detail": "Temurin JDK 21 (java + javac) into `...`",
      "path": "...",
      "version": "21"
    }
  ]
}
```

Real installs run on a blocking task and may take several minutes depending on downloads.

## Live translation endpoint

### `POST /api/translate`

Multipart request with Kotlin source (`files` or `source` + `filename`), optional `platform`, `min_api`, classpath fields, and `keep_intermediates`.

Returns `KotlinTranslation` directly (no job directory or output files):

```json
{
  "success": true,
  "pipeline": "kotlin-smali-live",
  "platform": "android-37",
  "min_api": 21,
  "files": [
    {
      "path": "MainKt.smali",
      "contents": ".class public final LMainKt;\n..."
    }
  ],
  "workspace": null,
  "cache_hit": false
}
```

Successful responses are cached under `<project-root>/.Android2Smali/cache/translate/v1/` using a SHA-256 key over source names/bytes, platform `android.jar`, classpath contents, effective options, resolved toolchain files, and relevant environment variables. An identical repeat returns quickly with `"cache_hit": true`; any input change misses and recompiles. Cache entries carry an integrity digest and are ignored/removed if corrupt. `keep_intermediates=true` bypasses the cache. `ANDROID2SMALI_CACHE_DIR` overrides the location and `ANDROID2SMALI_DISABLE_CACHE=1` disables it.

## Conversion endpoints

All conversion endpoints return `ConversionResponse`:

```json
{
  "success": true,
  "job_id": "job-1766000000000-0",
  "archive_url": "/api/outputs/job-1766000000000-0/archive",
  "files": [
    { "path": "output/dex/classes.dex", "size": 1234 },
    { "path": "output/metadata.json", "size": 456 },
    { "path": "output/smali/MainKt.smali", "size": 789 }
  ],
  "report": {
    "success": true,
    "pipeline": "kotlin",
    "output": "C:/.../.Android2Smali/web-output/job-.../output",
    "metadata": { "...": "..." },
    "workspace": null
  }
}
```

`files` are sorted by relative path (using `/` separators) and include everything under the job directory, including `output/metadata.json` where applicable.

### `POST /api/kotlin`

Compiles Kotlin sources and publishes `output/smali/`, `output/dex/`, `output/metadata.json`.

### `POST /api/java`

Compiles Java sources and publishes `output/smali/`, `output/dex/`, `output/metadata.json`.

### `POST /api/bytecode`

Requires `files` (JAR, class, ZIP, or class files). Publishes `output/smali/`, `output/dex/`, `output/metadata.json`.

### `POST /api/dex`

Requires `files` (`.dex`). Publishes `output/smali/`, `output/dex/`, `output/metadata.json`.

### `POST /api/smali`

Requires `files` (Smali files/folder). Output depends on `layout`:

- `dex_file` (default; `dex` accepted): writes `classes.dex` at the job root.
- `directory`: writes `output/dex/classes.dex` and `output/metadata.json`.
- Any other layout value returns `400 invalid_request` and removes the job directory.

### `POST /api/apk/decode`

Requires exactly one uploaded `.apk` in `files`. Output is stored under `decoded/`.

### `POST /api/apk/build`

Requires decoded Apktool project files in `files`. The uploaded tree is written under a temporary `decoded/` directory and built to `rebuilt.apk` at the job root.

## Output job endpoints

Job IDs must be 1–128 ASCII characters from letters, digits, `-`, and `_`.

### `GET /api/outputs/{job}`

Returns `OutputListing` (no `success` wrapper):

```json
{
  "job_id": "job-1766000000000-0",
  "files": [{ "path": "output/dex/classes.dex", "size": 1234 }],
  "archive_url": "/api/outputs/job-1766000000000-0/archive"
}
```

Missing jobs return `404`.

### `GET /api/outputs/{job}/archive`

Builds an in-memory ZIP (`application/zip`, deflate) of every file in the job directory, preserving relative paths, with `Content-Disposition: attachment; filename="<job>.zip"`.

### `GET /api/outputs/{job}/file/{*path}`

Downloads one stored file. The captured path has any leading route slash trimmed, is validated against traversal/absolute/colon/NUL paths, and must canonicalize inside the job directory. Missing files return `404`.

Content-Type by extension: `.json` → `application/json`; `.smali`, `.xml`, `.yml`, `.yaml`, `.txt` → `text/plain; charset=utf-8`; `.html`, `.css`, `.js`, `.png`, `.jpg`/`.jpeg`, `.webp`; everything else `application/octet-stream`. Response is an attachment with the file's basename (quotes removed).

### `POST /api/outputs/{job}/delete`

Deletes the job directory recursively and returns:

```json
{ "success": true, "deleted": "job-1766000000000-0" }
```

## Job lifecycle

- A job ID and directory are created under `<project-root>/.Android2Smali/web-output/` before pipeline execution.
- If the pipeline fails, the job directory is removed and the error envelope is returned.
- If it succeeds (or produces a report), the directory remains until the delete endpoint is called.
- Uploaded request files live in a `tempfile::TempDir` and are cleaned up when the handler returns.
- Intermediate workspaces use the normal `.Android2Smali/work` base unless configured; they are separate from stored web outputs.

## Example requests

```bash
# Health
curl http://127.0.0.1:3000/api/health

# Live translation from a file
curl -F "files=@Main.kt" -F "platform=android-37" \
  http://127.0.0.1:3000/api/translate

# Kotlin conversion
curl -F "files=@Main.kt" -F "min_api=24" \
  http://127.0.0.1:3000/api/kotlin

# Installer dry run
curl -H "Content-Type: application/json" \
  -d '{"dry_run":true}' \
  http://127.0.0.1:3000/api/install

# Delete output
curl -X POST http://127.0.0.1:3000/api/outputs/job-1766000000000-0/delete
```
