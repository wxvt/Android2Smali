# Web UI

Android2Smali includes a local Axum server and a dependency-free HTML/CSS/JS workbench embedded into the Rust binary.

```powershell
Android2Smali serve
# Android2Smali web UI: http://127.0.0.1:3000
```

Options:

```powershell
Android2Smali serve --host 127.0.0.1 --port 3000 --keep-intermediates --config path/to/config.toml
```

- Default bind: `127.0.0.1:3000`.
- `--keep-intermediates` makes web conversion jobs keep their intermediate workspaces.
- The resolved config file is reused for all requests.
- Ctrl+C triggers graceful server shutdown.

The frontend assets are embedded in the binary (`include_str!` from `web/`) and served at `/`, `/styles.css`, and `/app.js`. No Node.js or bundler is required. The page loads JetBrains Mono from Google Fonts when online and falls back to locally installed JetBrains Mono, Cascadia Mono, or system monospace fonts when offline.

## Security warning

The server has **no authentication and no CSRF protection**. It can run conversions and download/install tools using the host's environment and filesystem access. Keep it bound to loopback (`127.0.0.1`) and do not expose it to untrusted networks or browsers without your own access controls.

## Theme and layout

The UI is a single-page monochrome workbench with a modern shadcn-style component language:

- Pure black-and-white palette only (black, white, and neutral alpha layers; no accent hues).
- JetBrains Mono across headings, body copy, controls, tables, and code viewers.
- Light and dark monochrome themes with a persisted topbar toggle.
- Sidebar hash-based navigation between views.
- Rounded cards, outline controls, pill badges, tables, and a Smali tab viewer.
- Safe DOM rendering (`textContent`, no untrusted HTML injection).
- Responsive layout, visible keyboard focus, loading states, and reduced-motion support.

## Views

### Overview (System)

- **Server**: health card showing version, project root, output root, config path, intermediate retention, and refresh.
- **Doctor**: prerequisite checks from `/api/doctor` with status and details.
- **Resolved Tools**: how every tool was resolved from `/api/tools`.
- **Android Platforms**: installed platforms and Build Tools from `/api/platforms`, plus a separate action to query Sable's latest published platform (`?available=true`).
- **Managed Installer**: dry-run (`{ "dry_run": true }`) and real install buttons showing the 7 install items and statuses. Dry-run modifies nothing.

### Conversions

Every conversion view has a form and a result panel with a ZIP download link, per-file download links, a lazily expanded raw JSON report, and a delete-output action.

| View | Backend route | Notes |
|---|---|---|
| Kotlin → Smali | `POST /api/kotlin` | Upload `.kt` files/folders or paste source; optional platform, min API, classpath, keep intermediates |
| Live Kotlin → Smali | `POST /api/translate` | Real `kotlinc → D8 → Baksmali` translation; displays generated Smali with file tabs (or a selector for large outputs), all-files tab, copy, per-file download, combined download, and a cache-hit indicator for exact-input repeats |
| Java → Smali | `POST /api/java` | Upload `.java` files/folders or paste source |
| Bytecode → Smali | `POST /api/bytecode` | Upload `.jar`, `.class`, `.zip`, or class files |
| DEX → Smali | `POST /api/dex` | Upload one or more `.dex` files/folders |
| Smali → DEX | `POST /api/smali` | Upload a Smali folder/files; choose direct `classes.dex` or directory layout |
| APK Decode | `POST /api/apk/decode` | Upload exactly one `.apk` |
| APK Rebuild | `POST /api/apk/build` | Upload a decoded Apktool project folder (relative paths preserved) |

### Folder uploads

Folder inputs use `webkitdirectory`. The browser submits each file with its relative path (`file.webkitRelativePath || file.name`) as the multipart filename.

The server:

1. Normalizes `\` to `/`.
2. Rejects absolute paths, `..`, drive/colon paths, and NUL bytes.
3. Preserves safe nested relative paths.
4. If every uploaded path has a common first directory component, strips that single top-level folder so the upload becomes the input root (for example, a folder named `decoded` becomes the Apktool project root containing `apktool.yml`).

Duplicate upload paths are rejected.

### Classpath and source options

- `platform`: compile-time Android platform (for example `android-37`).
- `min_api`: positive integer; passed to D8. Empty uses config/default.
- `classpath`: newline-separated host-side paths (server process access required).
- Classpath file uploads: uploaded JAR/ZIP/class files written to the request temp directory and added to the classpath.
- Source paste: used only when no source files are uploaded; requires a plain filename such as `Main.kt` or `Main.java`.
- `keep_intermediates`: checkbox; combined with the server's `--keep-intermediates`.

## Output storage and downloads

Successful conversion jobs are stored under:

```text
<project-root>/.Android2Smali/web-output/job-<millis>-<counter>/
```

Examples of listed files (paths relative to the job directory):

| Job | Files |
|---|---|
| Kotlin / Java / bytecode / DEX | `output/smali/...`, `output/dex/classes.dex`, `output/metadata.json` |
| Smali (direct DEX layout) | `classes.dex` |
| Smali (directory layout) | `output/dex/classes.dex`, `output/metadata.json` |
| APK decode | `decoded/...` |
| APK rebuild | `rebuilt.apk` |

From the UI you can:

- Download the entire job as `<job-id>.zip` (`/api/outputs/{job}/archive`).
- Download individual files (`/api/outputs/{job}/file/{path}`).
- Delete the stored job directory (`POST /api/outputs/{job}/delete`).

Stored outputs persist until deleted manually or by API; there is no automatic expiration. Failed jobs remove their job directory. Uploaded request files are written to a per-request temporary directory that is removed when the request ends. Workspaces follow the normal `<cwd>/.Android2Smali/work` rules unless `--keep-intermediates` is used.

## Live translation viewer

`POST /api/translate` returns `{ files: [{ path, contents }], cache_hit }` and does not create a stored job.

- Exact-input caching: successful translations are persisted under `<project-root>/.Android2Smali/cache/translate/v1/` (override with `ANDROID2SMALI_CACHE_DIR`) and reused only when the SHA-256 key matches every relevant input: source filenames/bytes, resolved platform JAR, classpath contents, effective `min_api`/JVM target/stdlib settings, resolved tool files/distributions, and tracked environment variables. Cached entries are integrity-checked before use, and corrupt entries are discarded.
- The result panel shows a **Cache hit** badge and a `Cache` row (`hit (exact-input reuse)` or `miss (fresh compile)`). `keep_intermediates` bypasses the cache; disable globally with `ANDROID2SMALI_DISABLE_CACHE=1`.
- For up to 40 files, file tabs are rendered; for larger outputs a file selector is used.
- An "All files" tab shows combined Smali with file headers.
- Copy copies the active view; download saves the active Smali file or combined output.

## Manual testing checklist

1. Start `Android2Smali serve` and open `http://127.0.0.1:3000`.
2. Check Server health, Doctor, Tools, and Platforms.
3. Run an installer dry-run and confirm no files change.
4. Convert Kotlin, live-translate Kotlin, convert Java, bytecode, DEX, and Smali.
5. Decode `examples/apk/test.apk`, download the ZIP, then re-upload the decoded folder to APK Rebuild.
6. Download a single nested file (for example `output/dex/classes.dex`) to verify wildcard path handling.
7. Delete a stored output and confirm it disappears from `.Android2Smali/web-output/`.
8. Confirm invalid input shows the structured error message.
