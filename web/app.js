(() => {
  "use strict";

  const VIEW_META = {
    overview: {
      title: "System",
      subtitle: "Inspect the local server, toolchain, Android platforms, and managed installer.",
    },
    kotlin: {
      title: "Kotlin → Smali",
      subtitle: "Compile Kotlin source to JVM bytecode, convert to DEX with D8, and disassemble to Smali with Baksmali.",
    },
    translate: {
      title: "Live Kotlin → Smali",
      subtitle: "Run the real translation pipeline and inspect Smali text directly without an output directory.",
    },
    java: {
      title: "Java → Smali",
      subtitle: "Compile Java source with javac, convert to DEX with D8, and disassemble with Baksmali.",
    },
    bytecode: {
      title: "Bytecode → Smali",
      subtitle: "Convert JAR, ZIP, or class files to DEX and Smali.",
    },
    dex: {
      title: "DEX → Smali",
      subtitle: "Disassemble DEX files into Smali with Baksmali.",
    },
    smali: {
      title: "Smali → DEX",
      subtitle: "Assemble Smali sources into a DEX file or output directory.",
    },
    "apk-decode": {
      title: "APK Decode",
      subtitle: "Decode an APK with Apktool into resources, manifest, and Smali.",
    },
    "apk-build": {
      title: "APK Rebuild",
      subtitle: "Rebuild a decoded Apktool project into an APK.",
    },
  };

  const PIPELINE_LABELS = {
    kotlin: "Kotlin → Smali",
    java: "Java → Smali",
    bytecode: "Bytecode → Smali",
    dex: "DEX → Smali",
    smali: "Smali → DEX",
    "apk-decode": "APK Decode",
    "apk-build": "APK Rebuild",
    "kotlin-smali-live": "Live Kotlin → Smali",
  };

  class ApiRequestError extends Error {
    constructor(status, kind, message, exitCode) {
      super(message);
      this.name = "ApiRequestError";
      this.status = status;
      this.kind = kind;
      this.exitCode = exitCode;
    }
  }

  const THEME_STORAGE_KEY = "android2smali-theme";

  function currentTheme() {
    return document.documentElement.dataset.theme === "dark" ? "dark" : "light";
  }

  function applyTheme(theme, persist = true) {
    const resolved = theme === "dark" ? "dark" : "light";
    document.documentElement.dataset.theme = resolved;
    if (persist) {
      try {
        window.localStorage.setItem(THEME_STORAGE_KEY, resolved);
      } catch {
        // Storage can be unavailable in hardened browser contexts.
      }
    }
    const button = byId("theme-toggle");
    const label = byId("theme-toggle-label");
    if (button) {
      const next = resolved === "dark" ? "Light" : "Dark";
      button.setAttribute("aria-label", `Switch to ${next.toLowerCase()} theme`);
      if (label) label.textContent = next;
    }
  }

  function initTheme() {
    applyTheme(currentTheme(), false);
    const button = byId("theme-toggle");
    if (!button) return;
    button.addEventListener("click", () => {
      applyTheme(currentTheme() === "dark" ? "light" : "dark");
    });
  }

  function byId(id) {
    return document.getElementById(id);
  }

  function h(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function kvList(rows) {
    const dl = h("dl", "kv");
    for (const [label, value] of rows) {
      const display = value === undefined || value === null || value === "" ? "—" : String(value);
      dl.append(h("dt", null, label), h("dd", null, display));
    }
    return dl;
  }

  function rawDetails(payload, summary = "Raw JSON") {
    const details = h("details", "raw");
    details.append(h("summary", null, summary));
    const pre = h("pre", "json-raw");
    details.append(pre);
    details.addEventListener("toggle", () => {
      if (details.open && !pre.textContent) {
        pre.textContent = JSON.stringify(payload ?? null, null, 2);
      }
    });
    return details;
  }

  function clearBanner() {
    const banner = byId("banner");
    banner.textContent = "";
    banner.hidden = true;
  }

  function showBanner(message) {
    const banner = byId("banner");
    banner.textContent = message;
    banner.hidden = !message;
  }

  function setBusy(button, busy, busyLabel = "Running…") {
    if (!button) return;
    if (busy) {
      if (!button.dataset.idleLabel) button.dataset.idleLabel = button.textContent;
      button.disabled = true;
      button.textContent = busyLabel;
    } else {
      button.disabled = false;
      button.textContent = button.dataset.idleLabel || "Run";
    }
  }

  function renderRunning(container, message) {
    container.replaceChildren();
    const box = h("div", "running");
    box.append(h("span", "spinner"), h("span", null, message));
    container.append(box);
  }

  function renderError(container, error, heading = "Request failed") {
    container.replaceChildren();
    const box = h("div", "error-box");
    const head = h("div", "result-head");
    const title = h("div", "result-title", heading);
    const status = error && error.status ? `HTTP ${error.status}` : "Check input";
    head.append(title, h("span", `pill ${error && error.status ? "err" : "warn"}`, status));
    box.append(head);

    const metaParts = [];
    if (error && error.kind) metaParts.push(`kind: ${error.kind}`);
    if (error && error.exitCode !== null && error.exitCode !== undefined) {
      metaParts.push(`exit code: ${error.exitCode}`);
    }
    if (metaParts.length) box.append(h("div", "meta", metaParts.join(" · ")));
    box.append(h("pre", null, error && error.message ? error.message : String(error)));
    container.append(box);
  }

  async function apiFetchJson(url, options = {}) {
    let response;
    try {
      response = await fetch(url, options);
    } catch (error) {
      throw new ApiRequestError(
        0,
        "network_error",
        `Could not reach the Android2Smali server: ${error && error.message ? error.message : error}`,
        null,
      );
    }

    const text = await response.text();
    let data = null;
    if (text) {
      try {
        data = JSON.parse(text);
      } catch {
        data = null;
      }
    }

    if (!response.ok) {
      const envelope = data && data.error ? data.error : null;
      const message =
        (envelope && envelope.message) ||
        (data ? JSON.stringify(data) : text) ||
        response.statusText ||
        `HTTP ${response.status}`;
      throw new ApiRequestError(
        response.status,
        (envelope && envelope.kind) || (data ? "request_failed" : "http_error"),
        message,
        envelope && envelope.exit_code !== undefined ? envelope.exit_code : null,
      );
    }

    if (data === null) {
      throw new ApiRequestError(
        response.status,
        "invalid_response",
        text || "The server returned an empty or non-JSON response.",
        null,
      );
    }
    return data;
  }

  function activateView(name, updateUrl = true) {
    const resolved = VIEW_META[name] ? name : "overview";
    document.querySelectorAll(".view").forEach((view) => {
      view.hidden = view.dataset.view !== resolved;
    });
    document.querySelectorAll("[data-view-target]").forEach((target) => {
      const active = target.dataset.viewTarget === resolved;
      target.classList.toggle("is-active", active);
      if (active) target.setAttribute("aria-current", "page");
      else target.removeAttribute("aria-current");
    });
    byId("view-title").textContent = VIEW_META[resolved].title;
    byId("view-subtitle").textContent = VIEW_META[resolved].subtitle;
    if (updateUrl && location.hash !== `#${resolved}`) {
      history.replaceState(null, "", `#${resolved}`);
    }
  }

  function initNavigation() {
    document.querySelectorAll("[data-view-target]").forEach((target) => {
      target.addEventListener("click", (event) => {
        event.preventDefault();
        activateView(target.dataset.viewTarget);
        window.scrollTo(0, 0);
      });
    });
    window.addEventListener("hashchange", () => {
      activateView(location.hash.slice(1), false);
    });
    const initialHash = location.hash.slice(1);
    activateView(VIEW_META[initialHash] ? initialHash : "overview", false);
  }

  async function runButtonAction(button, target, busyMessage, action) {
    clearBanner();
    setBusy(button, true, "Running…");
    renderRunning(target, busyMessage);
    try {
      await action();
    } catch (error) {
      renderError(target, error, "Request failed");
    } finally {
      setBusy(button, false);
    }
  }

  function renderChecks(container, checks, options = {}) {
    const list = Array.isArray(checks) ? checks : [];
    const hasMissing = list.some((check) => check.status !== "ok" && check.status !== "skipped");
    const attention = options.success === false || (options.success === undefined && hasMissing);

    container.replaceChildren();
    const card = h("div", "result-card");
    const head = h("div", "result-head");
    const title = h("div", "result-title");
    title.append(
      h("span", `pill ${attention ? "warn" : "ok"}`, attention ? "Attention" : "Ready"),
      h("span", null, options.title || "Checks"),
    );
    head.append(title);
    card.append(head);

    if (!list.length) {
      card.append(h("p", "hint", "No checks were reported."));
    } else {
      const wrap = h("div", "table-wrap");
      const table = h("table", "data");
      const thead = h("thead");
      const headerRow = h("tr");
      for (const label of ["Status", options.nameHeader || "Tool", "Detail"]) {
        headerRow.append(h("th", null, label));
      }
      thead.append(headerRow);
      table.append(thead);

      const tbody = h("tbody");
      for (const check of list) {
        const status = String(check.status || "unknown");
        const pillClass = status === "ok" ? "ok" : status === "skipped" ? "info" : "err";
        const statusCell = h("td");
        statusCell.append(h("span", `pill ${pillClass}`, status));
        const row = h("tr");
        row.append(
          statusCell,
          h("td", "mono", check.name || "—"),
          h("td", null, check.detail || "—"),
        );
        tbody.append(row);
      }
      table.append(tbody);
      wrap.append(table);
      card.append(wrap);
    }

    if (options.footer) card.append(h("p", "hint spaced", options.footer));
    card.append(rawDetails(options.payload ?? { checks: list }));
    container.append(card);
  }

  function renderPlatforms(container, data) {
    const platforms = Array.isArray(data.platforms) ? data.platforms : [];
    const buildTools = Array.isArray(data.build_tools) ? data.build_tools : [];

    container.replaceChildren();
    const card = h("div", "result-card");
    const head = h("div", "result-head");
    const title = h("div", "result-title");
    title.append(h("span", "pill ok", "SDK"), h("span", null, "Installed Android SDK"));
    head.append(title);
    card.append(head);
    card.append(
      kvList([
        ["SDK root", data.sdk_root],
        ["Platforms", platforms.length],
        ["Build Tools", buildTools.length],
      ]),
    );

    card.append(h("h3", "section-title", "Platforms"));
    if (!platforms.length) {
      card.append(h("p", "hint", "No Android platforms were found."));
    } else {
      const wrap = h("div", "table-wrap");
      const table = h("table", "data");
      const thead = h("thead");
      const headerRow = h("tr");
      for (const label of ["Name", "API", "android.jar", "Directory"]) {
        headerRow.append(h("th", null, label));
      }
      thead.append(headerRow);
      table.append(thead);
      const tbody = h("tbody");
      for (const platform of platforms) {
        const row = h("tr");
        row.append(
          h("td", "mono", platform.name || "—"),
          h("td", "mono", platform.api_level ?? "—"),
          h("td", "mono", platform.android_jar || "—"),
          h("td", "mono", platform.directory || "—"),
        );
        tbody.append(row);
      }
      table.append(tbody);
      wrap.append(table);
      card.append(wrap);
    }

    card.append(h("h3", "section-title", "Build Tools"));
    if (!buildTools.length) {
      card.append(h("p", "hint", "No Build Tools were found."));
    } else {
      const wrap = h("div", "table-wrap");
      const table = h("table", "data");
      const thead = h("thead");
      const headerRow = h("tr");
      for (const label of ["Version", "Directory"]) {
        headerRow.append(h("th", null, label));
      }
      thead.append(headerRow);
      table.append(thead);
      const tbody = h("tbody");
      for (const tool of buildTools) {
        const row = h("tr");
        row.append(h("td", "mono", tool.version || "—"), h("td", "mono", tool.directory || "—"));
        tbody.append(row);
      }
      table.append(tbody);
      wrap.append(table);
      card.append(wrap);
    }

    if (data.highest_sable_platform) {
      const sable = data.highest_sable_platform;
      card.append(h("h3", "section-title", "Highest Sable Release"));
      card.append(
        kvList([
          ["Release", sable.name],
          ["API level", sable.api_level],
          ["JAR URL", sable.jar_url],
        ]),
      );
    }

    card.append(rawDetails(data));
    container.append(card);
  }

  function renderInstall(container, data) {
    const items = Array.isArray(data.items) ? data.items : [];
    const installedCount = items.filter((item) => item.status === "installed").length;
    const wouldInstallCount = items.filter((item) => item.status === "would_install").length;

    container.replaceChildren();
    const card = h("div", "result-card");
    const head = h("div", "result-head");
    const title = h("div", "result-title");
    title.append(h("span", null, data.dry_run ? "Install dry run" : "Installer finished"));

    let pillText = "";
    let pillClass = "ok";
    if (data.dry_run) {
      pillText = wouldInstallCount ? `${wouldInstallCount} would install` : "Nothing to install";
      pillClass = wouldInstallCount ? "warn" : "ok";
    } else if (data.success === false) {
      pillText = "Attention";
      pillClass = "err";
    } else if (installedCount) {
      pillText = `${installedCount} installed`;
    } else {
      pillText = "Up to date";
    }
    head.append(title, h("span", `pill ${pillClass}`, pillText));
    card.append(head);

    card.append(
      kvList([
        ["Project root", data.project_root],
        ["Mode", data.dry_run ? "dry run (no changes)" : "install"],
        ["Report items", items.length],
      ]),
    );

    if (!items.length) {
      card.append(h("p", "hint spaced", "The installer returned no items."));
    } else {
      const wrap = h("div", "table-wrap spaced");
      const table = h("table", "data");
      const thead = h("thead");
      const headerRow = h("tr");
      for (const label of ["Status", "Tool", "Detail", "Version"]) {
        headerRow.append(h("th", null, label));
      }
      thead.append(headerRow);
      table.append(thead);
      const tbody = h("tbody");
      for (const item of items) {
        const status = String(item.status || "unknown");
        const pillClass =
          status === "present" || status === "installed"
            ? "ok"
            : status === "would_install"
              ? "warn"
              : "info";
        const statusCell = h("td");
        statusCell.append(h("span", `pill ${pillClass}`, status));
        const row = h("tr");
        row.append(
          statusCell,
          h("td", "mono", item.name || "—"),
          h("td", null, item.detail || "—"),
          h("td", "mono", item.version || "—"),
        );
        tbody.append(row);
      }
      table.append(tbody);
      wrap.append(table);
      card.append(wrap);
    }

    card.append(rawDetails(data));
    container.append(card);
  }

  function formatBytes(bytes) {
    if (!Number.isFinite(bytes)) return "—";
    if (bytes < 1024) return `${bytes} B`;
    const units = ["KB", "MB", "GB", "TB"];
    let value = bytes;
    let index = -1;
    do {
      value /= 1024;
      index += 1;
    } while (value >= 1024 && index < units.length - 1);
    return `${value.toFixed(value >= 10 ? 1 : 2)} ${units[index]}`;
  }

  function fileDownloadUrl(jobId, filePath) {
    const encodedPath = String(filePath)
      .split("/")
      .map((segment) => encodeURIComponent(segment))
      .join("/");
    return `/api/outputs/${encodeURIComponent(jobId)}/file/${encodedPath}`;
  }

  function pipelineLabel(pipeline) {
    return PIPELINE_LABELS[pipeline] || pipeline || "Conversion";
  }

  async function deleteJob(container, jobId, button) {
    const confirmed = window.confirm(
      `Delete output job ${jobId}? This removes its files from .Android2Smali/web-output.`,
    );
    if (!confirmed) return;

    const idleLabel = button.textContent;
    button.disabled = true;
    button.textContent = "Deleting…";
    try {
      await apiFetchJson(`/api/outputs/${encodeURIComponent(jobId)}/delete`, { method: "POST" });
      container.replaceChildren();
      const card = h("div", "result-card");
      const head = h("div", "result-head");
      const title = h("div", "result-title");
      title.append(h("span", "pill ok", "Deleted"), h("span", null, "Output removed"));
      head.append(title);
      card.append(head);
      card.append(kvList([["Job", jobId], ["Status", "Removed from web output storage"]]));
      container.append(card);
    } catch (error) {
      renderError(container, error, "Delete failed");
    } finally {
      button.disabled = false;
      button.textContent = idleLabel;
    }
  }

  function renderConversion(container, payload) {
    const report = payload.report || {};
    const metadata = report.metadata || {};
    const files = Array.isArray(payload.files) ? payload.files : [];
    const success = payload.success !== false && report.success !== false;

    container.replaceChildren();
    const card = h("div", "result-card");
    const head = h("div", "result-head");
    const title = h("div", "result-title");
    title.append(
      h("span", `pill ${success ? "ok" : "warn"}`, success ? "Completed" : "Needs attention"),
      h("span", null, pipelineLabel(report.pipeline)),
    );
    head.append(title);
    if (payload.job_id) head.append(h("span", "pill info", `job ${payload.job_id}`));
    card.append(head);

    const detailRows = [
      ["Pipeline", report.pipeline || "—"],
      ["Output", report.output || "—"],
      ["Platform", metadata.platform || "auto"],
      ["Min API", metadata.min_api ?? "default"],
      [
        "DEX files",
        Array.isArray(metadata.dex_files) && metadata.dex_files.length
          ? metadata.dex_files.join(", ")
          : "—",
      ],
    ];
    if (metadata.smali_root) {
      detailRows.push([
        "Smali",
        `${metadata.smali_root} (${metadata.smali_file_count ?? 0} files)`,
      ]);
    }
    if (report.workspace) detailRows.push(["Workspace", report.workspace]);
    card.append(kvList(detailRows));

    if (payload.job_id) {
      const actions = h("div", "actions spaced");
      const archiveLink = h("a", "btn btn-secondary", "Download ZIP");
      archiveLink.href = `/api/outputs/${encodeURIComponent(payload.job_id)}/archive`;
      archiveLink.setAttribute("download", "");
      const deleteButton = h("button", "btn btn-danger", "Delete output");
      deleteButton.type = "button";
      deleteButton.addEventListener("click", () => {
        deleteJob(container, payload.job_id, deleteButton);
      });
      actions.append(archiveLink, deleteButton);
      card.append(actions);
    }

    card.append(h("h3", "section-title", files.length ? `Output files (${files.length})` : "Output files"));
    if (!files.length) {
      card.append(h("p", "hint", "No output files were reported."));
    } else {
      const visibleFiles = files.length > 150 ? files.slice(0, 150) : files;
      if (visibleFiles.length < files.length) {
        card.append(
          h(
            "p",
            "hint",
            `Showing the first ${visibleFiles.length} of ${files.length} files. Download the ZIP archive for the complete output.`,
          ),
        );
      }
      const wrap = h("div", "table-wrap");
      const table = h("table", "data");
      const thead = h("thead");
      const headerRow = h("tr");
      for (const label of ["File", "Size", "Download"]) {
        headerRow.append(h("th", null, label));
      }
      thead.append(headerRow);
      table.append(thead);
      const tbody = h("tbody");
      for (const file of visibleFiles) {
        const row = h("tr");
        const downloadCell = h("td");
        const link = h("a", "btn btn-ghost btn-small", "Download");
        link.href = fileDownloadUrl(payload.job_id, file.path);
        link.setAttribute("download", "");
        downloadCell.append(link);
        row.append(
          h("td", "mono", file.path || "—"),
          h("td", "mono", formatBytes(Number(file.size))),
          downloadCell,
        );
        tbody.append(row);
      }
      table.append(tbody);
      wrap.append(table);
      card.append(wrap);
    }

    card.append(rawDetails(payload, "Pipeline report and files (JSON)"));
    container.append(card);
  }

  async function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return;
    }
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.setAttribute("readonly", "");
    textarea.style.position = "fixed";
    textarea.style.left = "-9999px";
    document.body.append(textarea);
    textarea.select();
    const ok = document.execCommand("copy");
    textarea.remove();
    if (!ok) throw new Error("Clipboard is unavailable");
  }

  function downloadText(text, filename) {
    const blob = new Blob([text], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = filename;
    document.body.append(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function combineSmaliFiles(files) {
    return files
      .map((file) => `// ${file.path}\n${String(file.contents || "").trimEnd()}\n`)
      .join("\n");
  }

  function appendSmaliViewer(card, files) {
    const viewer = h("div", "viewer");
    const bar = h("div", "viewer-bar");
    const tabs = h("div", "tabs");
    tabs.setAttribute("role", "tablist");
    tabs.setAttribute("aria-label", "Translated Smali files");
    const actions = h("div", "actions");
    const pre = h("pre", "code");
    pre.tabIndex = 0;

    const options = [
      { label: "All files (combined)", value: -1, filename: "translated-smali.txt" },
      ...files.map((file, index) => {
        const path = file.path || `file-${index + 1}.smali`;
        return {
          label: path,
          value: index,
          filename: path.split("/").pop() || "class.smali",
        };
      }),
    ];

    const useSelect = options.length > 40;
    const buttons = [];
    let selectElement = null;
    let active = 0;

    function currentText() {
      if (active === -1) return combineSmaliFiles(files);
      return String(files[active]?.contents || "");
    }

    function currentFilename() {
      return options[active + 1].filename;
    }

    function select(index) {
      active = index;
      buttons.forEach((button, buttonIndex) => {
        const isActive = options[buttonIndex].value === index;
        button.classList.toggle("is-active", isActive);
        button.setAttribute("aria-selected", isActive ? "true" : "false");
      });
      if (selectElement) selectElement.value = String(index);
      pre.textContent = currentText();
      pre.scrollTop = 0;
    }

    if (useSelect) {
      selectElement = h("select", "file-select");
      selectElement.setAttribute("aria-label", "Smali file to display");
      for (const option of options) {
        const element = document.createElement("option");
        element.value = String(option.value);
        element.textContent = option.label;
        selectElement.append(element);
      }
      selectElement.addEventListener("change", () => select(Number(selectElement.value)));
      tabs.append(selectElement);
    } else {
      for (const option of options) {
        const button = h("button", "tab", option.label);
        button.type = "button";
        button.title = option.label;
        button.setAttribute("role", "tab");
        button.addEventListener("click", () => select(option.value));
        buttons.push(button);
        tabs.append(button);
      }
    }

    const copyButton = h("button", "btn btn-ghost btn-small", "Copy");
    copyButton.type = "button";
    copyButton.addEventListener("click", async () => {
      try {
        await copyText(currentText());
        copyButton.textContent = "Copied";
        window.setTimeout(() => {
          copyButton.textContent = "Copy";
        }, 1400);
      } catch {
        copyButton.textContent = "Copy failed";
        window.setTimeout(() => {
          copyButton.textContent = "Copy";
        }, 1800);
      }
    });

    const downloadButton = h("button", "btn btn-ghost btn-small", "Download");
    downloadButton.type = "button";
    downloadButton.addEventListener("click", () => {
      downloadText(currentText(), currentFilename());
    });

    actions.append(copyButton, downloadButton);
    bar.append(tabs, actions);
    viewer.append(bar, pre);
    card.append(viewer);
    select(files.length ? 0 : -1);
  }

  function renderTranslation(container, payload) {
    const files = Array.isArray(payload.files) ? payload.files : [];
    const success = payload.success !== false;

    container.replaceChildren();
    const card = h("div", "result-card");
    const head = h("div", "result-head");
    const title = h("div", "result-title");
    title.append(
      h("span", `pill ${success ? "ok" : "warn"}`, success ? "Translated" : "Needs attention"),
      h("span", null, "Live Kotlin → Smali"),
    );
    if (payload.cache_hit) title.append(h("span", "pill info", "Cache hit"));
    head.append(title);
    card.append(head);

    const rows = [
      ["Pipeline", payload.pipeline || "kotlin-smali-live"],
      ["Platform", payload.platform || "auto / vendor fallback"],
      ["Min API", payload.min_api ?? "—"],
      ["Smali files", files.length],
      ["Cache", payload.cache_hit ? "hit (exact-input reuse)" : "miss (fresh compile)"],
    ];
    if (payload.workspace) rows.push(["Workspace", payload.workspace]);
    card.append(kvList(rows));

    if (!files.length) {
      card.append(h("p", "hint spaced", "The translation returned no Smali files."));
    } else {
      card.append(h("h3", "section-title", "Translated Smali"));
      appendSmaliViewer(card, files);
    }

    card.append(rawDetails(payload, "Translation report and Smali contents (JSON)"));
    container.append(card);
  }

  function buildFormData(form) {
    const data = new FormData();
    for (const element of Array.from(form.elements)) {
      if (!element.name || element.disabled) continue;

      if (element.type === "file") {
        for (const file of Array.from(element.files || [])) {
          data.append(element.name, file, file.webkitRelativePath || file.name);
        }
        continue;
      }

      if (element.type === "checkbox") {
        if (element.checked) data.append(element.name, element.value || "true");
        continue;
      }

      if (["submit", "reset", "button"].includes(element.type)) continue;

      if (element.name === "source") {
        if (element.value.trim() !== "") data.append(element.name, element.value);
        continue;
      }

      const value = element.value.trim();
      if (value !== "") data.append(element.name, value);
    }
    return data;
  }

  function validateInput(form) {
    const requirement = form.dataset.input;
    if (!requirement) return null;

    let fileCount = 0;
    for (const input of form.querySelectorAll('input[type="file"][name="files"]')) {
      fileCount += input.files ? input.files.length : 0;
    }

    if (requirement === "files" && fileCount === 0) {
      return "Choose at least one input file for this workflow.";
    }
    if (requirement === "files-or-source") {
      const source = form.querySelector('textarea[name="source"]');
      if (fileCount === 0 && !(source && source.value.trim() !== "")) {
        return "Upload source files or paste source code before running this workflow.";
      }
    }
    return null;
  }

  async function handleFormSubmit(event) {
    event.preventDefault();
    const form = event.currentTarget;
    const result = form.querySelector("[data-result]");
    const button = form.querySelector('button[type="submit"]');
    clearBanner();

    const validation = validateInput(form);
    if (validation) {
      renderError(result, new ApiRequestError(0, "invalid_request", validation, null), "Input needed");
      return;
    }

    const body = buildFormData(form);
    setBusy(button, true, "Running…");
    renderRunning(result, "Running the real toolchain. Large jobs may take a moment…");
    try {
      const payload = await apiFetchJson(form.dataset.endpoint, { method: "POST", body });
      if (form.dataset.mode === "translate") renderTranslation(result, payload);
      else renderConversion(result, payload);
    } catch (error) {
      renderError(result, error, "Workflow failed");
    } finally {
      setBusy(button, false);
    }
  }

  async function loadHealth() {
    const body = byId("health-body");
    const raw = byId("health-raw");
    const pill = byId("health-pill");
    const dot = byId("server-dot");
    const status = byId("server-status");

    body.replaceChildren(h("p", "hint", "Checking the local Axum server…"));
    try {
      const data = await apiFetchJson("/api/health");
      dot.className = "status-dot is-online";
      status.textContent = "Server online";
      pill.className = "pill ok";
      pill.textContent = "Online";
      body.replaceChildren(
        kvList([
          ["Status", data.status],
          ["Version", data.version],
          ["Project root", data.project_root],
          ["Web output", data.output_root],
          ["Config", data.config_path || "defaults + environment"],
          [
            "Keep intermediates",
            data.keep_intermediates ? "enabled by --keep-intermediates" : "per request",
          ],
        ]),
      );
      raw.textContent = JSON.stringify(data, null, 2);
    } catch (error) {
      dot.className = "status-dot is-offline";
      status.textContent = "Server offline";
      pill.className = "pill err";
      pill.textContent = "Offline";
      body.replaceChildren();
      renderError(body, error, "Health check failed");
      raw.textContent = "";
    }
  }

  function bindOverviewActions() {
    byId("health-refresh").addEventListener("click", loadHealth);

    const doctorButton = byId("doctor-button");
    const doctorResult = byId("doctor-result");
    doctorButton.addEventListener("click", () => {
      runButtonAction(doctorButton, doctorResult, "Running doctor checks…", async () => {
        const payload = await apiFetchJson("/api/doctor");
        renderChecks(doctorResult, payload.checks, {
          title: payload.success ? "Toolchain ready" : "Prerequisites missing",
          success: Boolean(payload.success),
          payload,
          footer: payload.config_path
            ? `Config: ${payload.config_path}`
            : "Config: defaults and environment only",
        });
      });
    });

    const toolsButton = byId("tools-button");
    const toolsResult = byId("tools-result");
    toolsButton.addEventListener("click", () => {
      runButtonAction(toolsButton, toolsResult, "Resolving tools…", async () => {
        const payload = await apiFetchJson("/api/tools");
        renderChecks(toolsResult, payload.tools, {
          title: "Resolved tools",
          payload,
          footer: payload.config_path
            ? `Config: ${payload.config_path}`
            : "Config: defaults and environment only",
        });
      });
    });

    const platformsButton = byId("platforms-button");
    const platformsResult = byId("platforms-result");
    platformsButton.addEventListener("click", () => {
      runButtonAction(platformsButton, platformsResult, "Reading Android SDK information…", async () => {
        const available = byId("platforms-available").checked;
        const url = available ? "/api/platforms?available=true" : "/api/platforms";
        const payload = await apiFetchJson(url);
        renderPlatforms(platformsResult, payload);
      });
    });

    const installButton = byId("install-button");
    const installResult = byId("install-result");
    installButton.addEventListener("click", () => {
      const dryRun = byId("install-dry-run").checked;
      if (
        !dryRun &&
        !window.confirm(
          "Run the real installer? Missing tools will be downloaded from pinned upstream URLs into the project tools/ directory after SHA-256 verification.",
        )
      ) {
        return;
      }
      runButtonAction(
        installButton,
        installResult,
        dryRun ? "Checking what would be installed…" : "Installing verified tools…",
        async () => {
          const payload = await apiFetchJson("/api/install", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ dry_run: dryRun }),
          });
          renderInstall(installResult, payload);
        },
      );
    });
  }

  function init() {
    initTheme();
    initNavigation();
    document.querySelectorAll("form[data-endpoint]").forEach((form) => {
      form.addEventListener("submit", handleFormSubmit);
      form.addEventListener("reset", () => {
        window.setTimeout(() => {
          const result = form.querySelector("[data-result]");
          if (result) result.replaceChildren();
        }, 0);
      });
    });
    bindOverviewActions();
    loadHealth();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
