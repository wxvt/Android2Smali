mod multipart;
mod outputs;

use std::fs;
use std::path::{Path, PathBuf};

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use crate::cli::{
    DoctorReport, PlatformsReport, ToolsReport, collect_doctor_checks, collect_platforms_report,
    collect_tool_checks,
};
use crate::core::config::{Config, load_config};
use crate::core::error::{AppError, AppResult};
use crate::core::paths::project_root;
use crate::core::pipeline::{Pipeline, PipelineOptions, PipelineReport};
use crate::install::{InstallOptions, InstallReport, install};
use crate::toolchain::process::{CancelHandle, ProcessRunner};
use crate::translate::{KotlinToSmaliOptions, translate_kotlin_to_smali};

use self::multipart::{
    FormData, MAX_UPLOAD_BYTES, read_form, sanitize_upload_relative, write_uploaded_files,
};

const INDEX_HTML: &str = include_str!("../../web/index.html");
const STYLES_CSS: &str = include_str!("../../web/styles.css");
const APP_JS: &str = include_str!("../../web/app.js");

#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub host: String,
    pub port: u16,
    pub config_path: Option<PathBuf>,
    pub keep_intermediates: bool,
}

#[derive(Clone)]
struct AppState {
    config_path: Option<PathBuf>,
    keep_intermediates: bool,
    output_root: PathBuf,
}

impl AppState {
    fn resolved_config(&self) -> ApiResult<Config> {
        load_config(self.config_path.as_deref())
            .map(|loaded| loaded.config)
            .map_err(ApiError::from)
    }

    fn config_file(&self) -> Option<&Path> {
        self.config_path.as_deref()
    }
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    kind: &'static str,
    message: String,
    exit_code: u8,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            kind: "invalid_request",
            message: message.into(),
            exit_code: 2,
        }
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            kind: "not_found",
            message: message.into(),
            exit_code: 5,
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            kind: "server_error",
            message: message.into(),
            exit_code: 5,
        }
    }

    fn from_app(err: AppError) -> Self {
        let exit_code = err.exit_code();
        let status = match exit_code {
            2 => StatusCode::BAD_REQUEST,
            3 => StatusCode::PRECONDITION_FAILED,
            4 => StatusCode::BAD_GATEWAY,
            130 => StatusCode::REQUEST_TIMEOUT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self {
            status,
            kind: err.kind(),
            message: err.to_string(),
            exit_code,
        }
    }
}

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        Self::from_app(err)
    }
}

#[derive(Serialize)]
struct ApiErrorEnvelope<'a> {
    success: bool,
    error: ApiErrorBody<'a>,
}

#[derive(Serialize)]
struct ApiErrorBody<'a> {
    kind: &'a str,
    message: &'a str,
    exit_code: u8,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ApiErrorEnvelope {
            success: false,
            error: ApiErrorBody {
                kind: self.kind,
                message: &self.message,
                exit_code: self.exit_code,
            },
        };
        (self.status, Json(body)).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

#[derive(Serialize)]
struct ConversionResponse {
    success: bool,
    job_id: String,
    archive_url: String,
    files: Vec<outputs::OutputFile>,
    report: PipelineReport,
}

#[derive(Deserialize, Default)]
struct InstallRequest {
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
struct PlatformsQuery {
    #[serde(default)]
    available: bool,
}

pub async fn serve(options: ServerOptions) -> AppResult<()> {
    let loaded = load_config(options.config_path.as_deref())?;
    let resolved_config_path = loaded.path.or(options.config_path);
    let output_root = project_root().join(".Android2Smali").join("web-output");
    fs::create_dir_all(&output_root).map_err(|err| AppError::io(&output_root, err))?;

    let state = AppState {
        config_path: resolved_config_path,
        keep_intermediates: options.keep_intermediates,
        output_root,
    };
    let app = router(state);

    let bind_address = format!("{}:{}", options.host, options.port);
    let listener = tokio::net::TcpListener::bind(&bind_address)
        .await
        .map_err(|err| {
            AppError::Other(format!(
                "failed to bind web server to {bind_address}: {err}"
            ))
        })?;
    let local_address = listener
        .local_addr()
        .map_err(|err| AppError::Other(format!("failed to read web server address: {err}")))?;
    tracing::info!("Android2Smali web UI listening on http://{local_address}");
    println!("Android2Smali web UI: http://{local_address}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|err| AppError::Other(format!("web server failed: {err}")))
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index_page))
        .route("/styles.css", get(styles_css))
        .route("/app.js", get(app_js))
        .route("/api/health", get(api_health))
        .route("/api/doctor", get(api_doctor))
        .route("/api/tools", get(api_tools))
        .route("/api/platforms", get(api_platforms))
        .route("/api/install", post(api_install))
        .route("/api/translate", post(api_translate))
        .route("/api/kotlin", post(api_kotlin))
        .route("/api/java", post(api_java))
        .route("/api/bytecode", post(api_bytecode))
        .route("/api/dex", post(api_dex))
        .route("/api/smali", post(api_smali))
        .route("/api/apk/decode", post(api_apk_decode))
        .route("/api/apk/build", post(api_apk_build))
        .route("/api/outputs/{job}", get(api_list_output))
        .route("/api/outputs/{job}/archive", get(api_download_archive))
        .route("/api/outputs/{job}/file/{*path}", get(api_download_file))
        .route("/api/outputs/{job}/delete", post(api_delete_output))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))
        .with_state(state)
}

async fn index_page() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn styles_css() -> Response {
    static_asset("text/css; charset=utf-8", STYLES_CSS)
}

async fn app_js() -> Response {
    static_asset("application/javascript; charset=utf-8", APP_JS)
}

fn static_asset(content_type: &'static str, body: &'static str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn api_health(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "project_root": project_root(),
        "output_root": &state.output_root,
        "config_path": &state.config_path,
        "keep_intermediates": state.keep_intermediates,
    }))
}

async fn api_doctor(State(state): State<AppState>) -> ApiResult<Json<DoctorReport>> {
    let config = state.resolved_config()?;
    let checks = collect_doctor_checks(&config);
    let success = checks
        .iter()
        .all(|check| check.status == "ok" || check.status == "skipped");
    Ok(Json(DoctorReport {
        success,
        config_path: state.config_file().map(Path::to_path_buf),
        checks,
    }))
}

async fn api_tools(State(state): State<AppState>) -> ApiResult<Json<ToolsReport>> {
    let config = state.resolved_config()?;
    let tools = collect_tool_checks(&config);
    Ok(Json(ToolsReport {
        config_path: state.config_file().map(Path::to_path_buf),
        tools,
    }))
}

async fn api_platforms(
    State(state): State<AppState>,
    Query(query): Query<PlatformsQuery>,
) -> ApiResult<Json<PlatformsReport>> {
    let config = state.resolved_config()?;
    if query.available {
        let report = tokio::task::spawn_blocking(move || collect_platforms_report(&config, true))
            .await
            .map_err(|err| ApiError::internal(format!("platform task failed: {err}")))??;
        Ok(Json(report))
    } else {
        Ok(Json(collect_platforms_report(&config, false)?))
    }
}

async fn api_install(
    State(state): State<AppState>,
    Json(request): Json<InstallRequest>,
) -> ApiResult<Json<InstallReport>> {
    let config = state.resolved_config()?;
    let dry_run = request.dry_run;
    let report = tokio::task::spawn_blocking(move || install(&config, InstallOptions { dry_run }))
        .await
        .map_err(|err| ApiError::internal(format!("install task failed: {err}")))??;
    Ok(Json(report))
}

fn temp_dir() -> ApiResult<TempDir> {
    tempfile::tempdir()
        .map_err(|err| ApiError::internal(format!("failed to create temporary directory: {err}")))
}

fn parse_min_api(form: &FormData) -> ApiResult<Option<u32>> {
    let min_api = form.u32_field("min_api")?;
    if min_api == Some(0) {
        return Err(ApiError::bad_request("min_api must be greater than 0"));
    }
    Ok(min_api)
}

fn platform_field(form: &FormData) -> Option<String> {
    form.text("platform").map(str::to_string)
}

fn keep_intermediates(state: &AppState, form: &FormData) -> bool {
    state.keep_intermediates || form.bool_field("keep_intermediates")
}

fn collect_classpath(form: &FormData, temp_root: &Path) -> ApiResult<Vec<PathBuf>> {
    let mut classpath = Vec::new();
    if let Some(text) = form.text("classpath") {
        for line in text.lines() {
            let entry = line.trim();
            if !entry.is_empty() {
                classpath.push(PathBuf::from(entry));
            }
        }
    }

    let mut uploaded = form.files_for("classpath_files");
    uploaded.extend(form.files_for("classpath"));
    if !uploaded.is_empty() {
        classpath.extend(write_uploaded_files(
            &uploaded,
            &temp_root.join("classpath"),
        )?);
    }
    Ok(classpath)
}

fn collect_source_files(
    form: &FormData,
    temp_root: &Path,
    default_filename: &str,
) -> ApiResult<Vec<PathBuf>> {
    let uploaded = form.files_for("files");
    if !uploaded.is_empty() {
        return write_uploaded_files(&uploaded, &temp_root.join("sources"));
    }

    let Some(source) = form
        .raw_text("source")
        .filter(|value| !value.trim().is_empty())
    else {
        return Err(ApiError::bad_request(
            "upload source files in `files` or provide pasted `source` text",
        ));
    };
    let raw_name = form.text("filename").unwrap_or(default_filename);
    let relative = sanitize_upload_relative(raw_name)?;
    if relative.components().count() != 1 {
        return Err(ApiError::bad_request(
            "pasted `source` filename must be a plain file name such as Main.kt",
        ));
    }
    let source_dir = temp_root.join("sources");
    fs::create_dir_all(&source_dir)
        .map_err(|err| ApiError::from(AppError::io(&source_dir, err)))?;
    let target = source_dir.join(&relative);
    fs::write(&target, source).map_err(|err| ApiError::from(AppError::io(&target, err)))?;
    Ok(vec![target])
}

fn finish_job(
    job_id: String,
    job_dir: &Path,
    report: PipelineReport,
) -> ApiResult<Json<ConversionResponse>> {
    let files = outputs::list_files(job_dir)?;
    let archive_url = format!("/api/outputs/{job_id}/archive");
    let success = report.success;
    Ok(Json(ConversionResponse {
        success,
        job_id,
        archive_url,
        files,
        report,
    }))
}

fn fail_job(job_dir: &Path, err: AppError) -> ApiError {
    let _ = fs::remove_dir_all(job_dir);
    ApiError::from(err)
}

async fn api_translate(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<crate::translate::KotlinTranslation>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let sources = collect_source_files(&form, temp.path(), "Main.kt")?;
    let classpath = collect_classpath(&form, temp.path())?;
    let min_api = parse_min_api(&form)?;
    let options = KotlinToSmaliOptions {
        platform: platform_field(&form),
        min_api,
        classpath,
        keep_intermediates: keep_intermediates(&state, &form),
    };

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let report = translate_kotlin_to_smali(&config, &runner, &sources, &options).await?;
    Ok(Json(report))
}

async fn api_kotlin(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let sources = collect_source_files(&form, temp.path(), "Main.kt")?;
    let classpath = collect_classpath(&form, temp.path())?;
    let min_api = parse_min_api(&form)?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let options = PipelineOptions {
        output: job_dir.join("output"),
        platform: platform_field(&form),
        min_api,
        classpath,
        keep_intermediates: keep_intermediates(&state, &form),
    };

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline.kotlin(&sources, &options).await {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_java(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let sources = collect_source_files(&form, temp.path(), "Main.java")?;
    let classpath = collect_classpath(&form, temp.path())?;
    let min_api = parse_min_api(&form)?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let options = PipelineOptions {
        output: job_dir.join("output"),
        platform: platform_field(&form),
        min_api,
        classpath,
        keep_intermediates: keep_intermediates(&state, &form),
    };

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline.java(&sources, &options).await {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_bytecode(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let uploaded = form.files_for("files");
    if uploaded.is_empty() {
        return Err(ApiError::bad_request(
            "upload one or more bytecode inputs (.jar, .class, .zip, or class files) in `files`",
        ));
    }
    let inputs = write_uploaded_files(&uploaded, &temp.path().join("inputs"))?;
    let classpath = collect_classpath(&form, temp.path())?;
    let min_api = parse_min_api(&form)?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let options = PipelineOptions {
        output: job_dir.join("output"),
        platform: platform_field(&form),
        min_api,
        classpath,
        keep_intermediates: keep_intermediates(&state, &form),
    };

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline.bytecode(&inputs, &options).await {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_dex(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let uploaded = form.files_for("files");
    if uploaded.is_empty() {
        return Err(ApiError::bad_request(
            "upload one or more .dex files in `files`",
        ));
    }
    let inputs = write_uploaded_files(&uploaded, &temp.path().join("inputs"))?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let options = PipelineOptions {
        output: job_dir.join("output"),
        keep_intermediates: keep_intermediates(&state, &form),
        ..Default::default()
    };

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline.dex(&inputs, &options).await {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_smali(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let uploaded = form.files_for("files");
    if uploaded.is_empty() {
        return Err(ApiError::bad_request(
            "upload a Smali folder or .smali files in `files`",
        ));
    }
    let input_dir = temp.path().join("smali-input");
    write_uploaded_files(&uploaded, &input_dir)?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let output = match form.text("layout").unwrap_or("dex_file") {
        "directory" => job_dir.join("output"),
        "dex_file" | "dex" => job_dir.join("classes.dex"),
        other => {
            let _ = fs::remove_dir_all(&job_dir);
            return Err(ApiError::bad_request(format!(
                "unknown Smali output layout `{other}`; expected `dex_file` or `directory`"
            )));
        }
    };
    let options = PipelineOptions {
        output,
        keep_intermediates: keep_intermediates(&state, &form),
        ..Default::default()
    };

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline.smali(&input_dir, &options).await {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_apk_decode(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let uploaded = form.files_for("files");
    if uploaded.len() != 1 {
        return Err(ApiError::bad_request(
            "upload exactly one .apk file in `files`",
        ));
    }
    let written = write_uploaded_files(&uploaded, &temp.path().join("apk"))?;
    let input_path = written
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::bad_request("uploaded APK file was not present"))?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let output = job_dir.join("decoded");

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline.apk_decode(&input_path, &output).await {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_apk_build(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<ConversionResponse>> {
    let form = read_form(multipart).await?;
    let config = state.resolved_config()?;
    let temp = temp_dir()?;
    let uploaded = form.files_for("files");
    if uploaded.is_empty() {
        return Err(ApiError::bad_request(
            "upload decoded Apktool project files in `files`",
        ));
    }
    let project_dir = temp.path().join("decoded");
    write_uploaded_files(&uploaded, &project_dir)?;
    let (job_id, job_dir) = outputs::create_job_dir(&state.output_root)?;
    let output_path = job_dir.join("rebuilt.apk");

    let (_cancel, cancel_rx) = CancelHandle::channel();
    let runner = ProcessRunner::new(cancel_rx, config.timeout());
    let pipeline = Pipeline::new(&config, &runner);
    match pipeline
        .apk_build(&project_dir, Some(output_path.as_path()))
        .await
    {
        Ok(report) => finish_job(job_id, &job_dir, report),
        Err(err) => Err(fail_job(&job_dir, err)),
    }
}

async fn api_list_output(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
) -> ApiResult<Json<outputs::OutputListing>> {
    Ok(Json(outputs::list_job(&state.output_root, &job_id)?))
}

async fn api_download_archive(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
) -> ApiResult<Response> {
    outputs::archive_response(&state.output_root, &job_id)
}

async fn api_download_file(
    State(state): State<AppState>,
    AxumPath((job_id, path)): AxumPath<(String, String)>,
) -> ApiResult<Response> {
    outputs::file_response(&state.output_root, &job_id, &path)
}

async fn api_delete_output(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
) -> ApiResult<Json<serde_json::Value>> {
    outputs::delete_job(&state.output_root, &job_id)?;
    Ok(Json(serde_json::json!({
        "success": true,
        "deleted": job_id,
    })))
}
