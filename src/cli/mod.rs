use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use serde::Serialize;
use tracing_subscriber::EnvFilter;

use crate::android::platform::{BuildTools, Platform};
use crate::android::sable::{SablePlatformRelease, highest_remote_platform};
use crate::android::sdk::{AndroidSdk, SDK_GUIDANCE};
use crate::core::config::{Config, load_config};
use crate::core::error::{AppError, AppResult};
use crate::core::pipeline::{Pipeline, PipelineOptions, PipelineReport};
use crate::install::{InstallOptions, InstallReport, install};
use crate::toolchain::d8::resolve_d8;
use crate::toolchain::process::{CancelHandle, ProcessRunner};
use crate::toolchain::{
    resolve_apktool, resolve_baksmali, resolve_java, resolve_javac, resolve_kotlin_stdlib,
    resolve_kotlinc, resolve_smali,
};
use crate::translate::{KotlinToSmaliOptions, KotlinTranslation, translate_kotlin_to_smali};

const HELP_FOOTER: &str = "Examples:\n  Android2Smali install\n  Android2Smali install --dry-run\n  Android2Smali doctor\n  Android2Smali tools --json\n  Android2Smali serve --host 127.0.0.1 --port 3000\n  Android2Smali kotlin Main.kt -o out/hello\n  Android2Smali translate Main.kt\n  Android2Smali java Main.java -o out/hello --min-api 24\n  Android2Smali dex classes.dex -o out/smali\n  Android2Smali smali smali-src -o out/classes.dex\n  Android2Smali apk decode app.apk -o out/decoded\n  Android2Smali apk build out/decoded -o out/rebuilt.apk\n\nWeb UI:\n  `Android2Smali serve` starts the local Axum server with a monochrome GUI for every\n  CLI workflow, including live Kotlin -> Smali translation, uploads, and output\n  ZIP downloads. It binds to 127.0.0.1:3000 by default.\n\nProgress and verbose diagnostics:\n  Stage progress is written to stderr unless --quiet is set.\n  --verbose adds resolved tool commands, timings, and live tool output on stderr.\n  --json keeps stdout machine-readable; progress and diagnostics remain on stderr.\n\nManaged tools:\n  `Android2Smali install` checks PATH/environment/configuration first and skips tools\n  already available. Missing tools are downloaded with pinned SHA-256 verification into\n  the project's `tools/` directory (JDK, Kotlin, Android SDK platform, Sable Android 37\n  android.jar, Build Tools, Smali/Baksmali, Apktool).\n  Set ANDROID2SMALI_HOME to choose the project root used for managed tools.\n\nLive translation:\n  `Android2Smali translate Main.kt` prints Smali for a Kotlin source without writing\n  an output directory. It uses the configured SDK, managed tools, and vendored\n  `vendor/AndroidSDKPlatforms` and `vendor/kotlin` APIs as support when needed.\n  Successful translations are cached by exact inputs (sources, platform, classpath,\n  config, tools, and relevant environment) for fast reuse.\n\nConfiguration:\n  --config <FILE>, ANDROID2SMALI_CONFIG, or %APPDATA%\\android2smali\\config.toml (%USERPROFILE%/.config/android2smali/config.toml elsewhere).\n\nExit codes:\n  0   success\n  2   invalid command-line arguments\n  3   missing prerequisite, platform, or configuration error\n  4   external tool execution failure or timeout\n  5   validation, workspace, I/O, or installation failure\n  130 cancelled";

#[derive(Parser, Debug)]
#[command(
    name = "Android2Smali",
    bin_name = "Android2Smali",
    version,
    about = "Convert Kotlin/Java/bytecode/DEX/Smali and decode or rebuild APKs using established upstream tools.",
    after_help = HELP_FOOTER
)]
pub struct Cli {
    /// Show verbose diagnostics: resolved commands, timings, and live tool output.
    #[arg(long, global = true)]
    pub verbose: bool,

    /// Suppress progress and non-essential informational output.
    #[arg(long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,

    /// Emit machine-readable JSON on stdout. Diagnostics remain on stderr.
    #[arg(long, global = true)]
    pub json: bool,

    /// Path to a TOML configuration file.
    #[arg(long, global = true, value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Keep intermediate workspace files after the command finishes.
    #[arg(long, global = true)]
    pub keep_intermediates: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Args, Debug, Clone, Default)]
pub struct BuildArgs {
    /// Android platform to compile and resolve against (for example `android-35`).
    #[arg(long, value_name = "PLATFORM")]
    pub platform: Option<String>,

    /// Minimum Android API level for D8 (default: config `[build].min_api` or 21).
    #[arg(long, value_name = "API")]
    pub min_api: Option<u32>,

    /// Additional classpath entry (JAR, ZIP, or class directory). Repeatable.
    #[arg(long = "classpath", value_name = "PATH")]
    pub classpath: Vec<PathBuf>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Compile Kotlin source files to JVM bytecode, DEX, and Smali.
    Kotlin {
        /// One or more `.kt` source files.
        #[arg(value_name = "SOURCE", required = true, num_args = 1..)]
        sources: Vec<PathBuf>,
        /// Output directory for `smali/`, `dex/`, and `metadata.json`.
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
        #[command(flatten)]
        build: BuildArgs,
    },
    /// Lightweight Kotlin -> Smali translation printed live without an output directory.
    Translate {
        /// One or more `.kt` source files.
        #[arg(value_name = "SOURCE", required = true, num_args = 1..)]
        sources: Vec<PathBuf>,
        #[command(flatten)]
        build: BuildArgs,
    },
    /// Compile Java source files to JVM bytecode, DEX, and Smali.
    Java {
        /// One or more `.java` source files.
        #[arg(value_name = "SOURCE", required = true, num_args = 1..)]
        sources: Vec<PathBuf>,
        /// Output directory for `smali/`, `dex/`, and `metadata.json`.
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
        #[command(flatten)]
        build: BuildArgs,
    },
    /// Disassemble DEX file(s) into Smali using Baksmali.
    Dex {
        /// DEX file(s) or directories containing `.dex` files.
        #[arg(value_name = "INPUT", required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// Output directory for `smali/`, `dex/`, and `metadata.json`.
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
    },
    /// Assemble a Smali directory into a DEX file.
    Smali {
        /// Directory containing `.smali` files.
        #[arg(value_name = "INPUT")]
        input: PathBuf,
        /// Output `.dex` file, or an output directory for `dex/classes.dex` and metadata.
        #[arg(short, long, value_name = "DEX_OR_DIR")]
        output: PathBuf,
    },
    /// Convert a JAR, `.class` file, ZIP, or class directory to DEX and Smali.
    Bytecode {
        /// Program inputs: `.jar`, `.class`, `.zip`, or class directories.
        #[arg(value_name = "INPUT", required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// Output directory for `smali/`, `dex/`, and `metadata.json`.
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
        #[command(flatten)]
        build: BuildArgs,
    },
    /// Decode or rebuild APKs using Apktool.
    Apk {
        #[command(subcommand)]
        command: ApkCommands,
    },
    /// Check for required tools and install missing ones into the project `tools/` directory.
    Install {
        /// Show what would be installed without downloading or modifying files.
        #[arg(long)]
        dry_run: bool,
    },
    /// List installed Android platforms and Build Tools.
    Platforms {
        /// Query the Sable android-platforms repository for the highest published platform.
        #[arg(long)]
        available: bool,
    },
    /// Start the local Axum web GUI and JSON API server.
    Serve {
        /// Address to bind (use 127.0.0.1 for local-only access).
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// TCP port to listen on.
        #[arg(long, default_value_t = 3000)]
        port: u16,
    },
    /// Check toolchain prerequisites and print installation guidance.
    Doctor,
    /// Show how each external tool was resolved.
    Tools,
}

#[derive(Subcommand, Debug)]
pub enum ApkCommands {
    /// Decode an APK into resources, manifest, and Smali.
    Decode {
        /// Input `.apk` file.
        #[arg(value_name = "APK")]
        input: PathBuf,
        /// Output directory for the decoded Apktool project.
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
    },
    /// Rebuild a decoded Apktool project into an APK.
    Build {
        /// Decoded Apktool project directory containing `apktool.yml`.
        #[arg(value_name = "PROJECT")]
        input: PathBuf,
        /// Output APK path (default: `<project>_rebuilt.apk` next to the project).
        #[arg(short, long, value_name = "APK")]
        output: Option<PathBuf>,
    },
}

pub fn init_logging(verbose: bool, quiet: bool) {
    let default_level = if quiet {
        "warn"
    } else if verbose {
        "debug"
    } else {
        "info"
    };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level));
    let ansi = std::io::stderr().is_terminal();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_ansi(ansi)
        .without_time()
        .compact()
        .try_init();
}

pub async fn run(cli: Cli) -> AppResult<()> {
    let Cli {
        verbose,
        quiet,
        json,
        config: config_path,
        keep_intermediates,
        command,
    } = cli;

    let loaded = load_config(config_path.as_deref())?;
    let config = loaded.config;
    let resolved_config_path = loaded.path;
    tracing::debug!(
        config = ?resolved_config_path.as_ref().map(|path| path.display().to_string()),
        timeout_secs = config.build.timeout_secs,
        "configuration loaded"
    );

    if let Commands::Serve { host, port } = &command {
        return crate::server::serve(crate::server::ServerOptions {
            host: host.clone(),
            port: *port,
            config_path: resolved_config_path,
            keep_intermediates,
        })
        .await;
    }

    let (cancel, cancel_rx) = CancelHandle::channel();
    spawn_ctrl_c_handler(cancel);
    let runner = ProcessRunner::new(cancel_rx, config.timeout()).with_streaming(verbose);
    let pipeline = Pipeline::new(&config, &runner);

    match command {
        Commands::Kotlin {
            sources,
            output,
            build,
        } => {
            let options = PipelineOptions {
                output,
                platform: build.platform,
                min_api: build.min_api,
                classpath: build.classpath,
                keep_intermediates,
            };
            let report = pipeline.kotlin(&sources, &options).await?;
            print_report(&report, json, quiet)
        }
        Commands::Translate { sources, build } => {
            let options = KotlinToSmaliOptions {
                platform: build.platform,
                min_api: build.min_api,
                classpath: build.classpath,
                keep_intermediates,
            };
            let report = translate_kotlin_to_smali(&config, &runner, &sources, &options).await?;
            print_translation(&report, json, quiet)
        }
        Commands::Java {
            sources,
            output,
            build,
        } => {
            let options = PipelineOptions {
                output,
                platform: build.platform,
                min_api: build.min_api,
                classpath: build.classpath,
                keep_intermediates,
            };
            let report = pipeline.java(&sources, &options).await?;
            print_report(&report, json, quiet)
        }
        Commands::Dex { inputs, output } => {
            let options = PipelineOptions {
                output,
                keep_intermediates,
                ..Default::default()
            };
            let report = pipeline.dex(&inputs, &options).await?;
            print_report(&report, json, quiet)
        }
        Commands::Smali { input, output } => {
            let options = PipelineOptions {
                output,
                keep_intermediates,
                ..Default::default()
            };
            let report = pipeline.smali(&input, &options).await?;
            print_report(&report, json, quiet)
        }
        Commands::Bytecode {
            inputs,
            output,
            build,
        } => {
            let options = PipelineOptions {
                output,
                platform: build.platform,
                min_api: build.min_api,
                classpath: build.classpath,
                keep_intermediates,
            };
            let report = pipeline.bytecode(&inputs, &options).await?;
            print_report(&report, json, quiet)
        }
        Commands::Apk { command } => match command {
            ApkCommands::Decode { input, output } => {
                let report = pipeline.apk_decode(&input, &output).await?;
                print_report(&report, json, quiet)
            }
            ApkCommands::Build { input, output } => {
                let report = pipeline.apk_build(&input, output.as_deref()).await?;
                print_report(&report, json, quiet)
            }
        },
        Commands::Install { dry_run } => {
            let report = install(&config, InstallOptions { dry_run })?;
            print_install_report(&report, json, quiet)
        }
        Commands::Platforms { available } => run_platforms(&config, json, available),
        Commands::Doctor => run_doctor(&config, resolved_config_path.as_deref(), json),
        Commands::Tools => run_tools(&config, resolved_config_path.as_deref(), json),
        Commands::Serve { .. } => Ok(()),
    }
}

fn spawn_ctrl_c_handler(cancel: CancelHandle) {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel.cancel();
            // A second Ctrl+C forces immediate exit while tools are being cleaned up.
            if tokio::signal::ctrl_c().await.is_ok() {
                std::process::exit(130);
            }
        }
    });
}

fn print_report(report: &PipelineReport, json: bool, quiet: bool) -> AppResult<()> {
    if json {
        let text = serde_json::to_string_pretty(report)
            .map_err(|err| AppError::Other(format!("failed to serialize report: {err}")))?;
        println!("{text}");
        return Ok(());
    }
    if quiet {
        return Ok(());
    }
    let label = match report.pipeline.as_str() {
        "kotlin" => "Kotlin -> Smali",
        "java" => "Java -> Smali",
        "bytecode" => "Bytecode -> Smali",
        "dex" => "DEX -> Smali",
        "smali" => "Smali -> DEX",
        "apk-decode" => "APK decode",
        "apk-build" => "APK rebuild",
        other => other,
    };
    println!("{label} completed.");
    println!("Output: {}", report.output.display());
    if !report.metadata.dex_files.is_empty() {
        println!("DEX: {}", report.metadata.dex_files.join(", "));
    }
    if let Some(root) = &report.metadata.smali_root {
        println!(
            "Smali: {} ({} files)",
            root,
            report.metadata.smali_file_count.unwrap_or(0)
        );
    }
    if let Some(workspace) = &report.workspace {
        println!("Intermediates kept at: {}", workspace.display());
    }
    Ok(())
}

fn print_translation(report: &KotlinTranslation, json: bool, quiet: bool) -> AppResult<()> {
    if json {
        let text = serde_json::to_string_pretty(report)
            .map_err(|err| AppError::Other(format!("failed to serialize translation: {err}")))?;
        println!("{text}");
        return Ok(());
    }
    if quiet {
        return Ok(());
    }
    print!("{}", report.combined_smali());
    Ok(())
}

fn print_install_report(report: &InstallReport, json: bool, quiet: bool) -> AppResult<()> {
    if json {
        let text = serde_json::to_string_pretty(report)
            .map_err(|err| AppError::Other(format!("failed to serialize install report: {err}")))?;
        println!("{text}");
        return Ok(());
    }
    if quiet {
        return Ok(());
    }
    println!("Android2Smali install");
    println!("Project root: {}", report.project_root.display());
    if report.dry_run {
        println!("Dry run: no files will be downloaded or changed.");
    }
    for item in &report.items {
        let marker = match item.status.as_str() {
            "present" => "[present]     ",
            "installed" => "[installed]   ",
            "would_install" => "[would install]",
            _ => "[info]        ",
        };
        println!("{marker} {:<20} {}", item.name, item.detail);
    }
    if report.dry_run {
        println!("\nDry run complete. Run `Android2Smali install` to install missing tools.");
    } else if report.items.iter().any(|item| item.status == "installed") {
        println!("\nInstallation complete. Run `Android2Smali doctor` to verify the setup.");
    } else {
        println!("\nAll required tools are already available; nothing was installed.");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Check {
    pub(crate) name: String,
    pub(crate) status: &'static str,
    pub(crate) detail: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct DoctorReport {
    pub(crate) success: bool,
    pub(crate) config_path: Option<PathBuf>,
    pub(crate) checks: Vec<Check>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ToolsReport {
    pub(crate) config_path: Option<PathBuf>,
    pub(crate) tools: Vec<Check>,
}

#[derive(Debug, Serialize)]
pub(crate) struct PlatformsReport {
    pub(crate) sdk_root: PathBuf,
    pub(crate) platforms: Vec<Platform>,
    pub(crate) build_tools: Vec<BuildTools>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) highest_sable_platform: Option<SablePlatformRelease>,
}

pub(crate) fn collect_platforms_report(
    config: &Config,
    available: bool,
) -> AppResult<PlatformsReport> {
    let sdk = AndroidSdk::discover(config.android.sdk.as_deref())?;
    let platforms = sdk.list_platforms()?;
    let build_tools = sdk.list_build_tools()?;
    let highest_sable_platform = if available {
        Some(highest_remote_platform()?)
    } else {
        None
    };
    Ok(PlatformsReport {
        sdk_root: sdk.root().to_path_buf(),
        platforms,
        build_tools,
        highest_sable_platform,
    })
}

fn run_platforms(config: &Config, json: bool, available: bool) -> AppResult<()> {
    let sdk = AndroidSdk::discover(config.android.sdk.as_deref())?;
    let platforms = sdk.list_platforms()?;
    let build_tools = sdk.list_build_tools()?;
    let highest_sable_platform = if available {
        Some(highest_remote_platform()?)
    } else {
        None
    };
    if json {
        let report = PlatformsReport {
            sdk_root: sdk.root().to_path_buf(),
            platforms,
            build_tools,
            highest_sable_platform,
        };
        let text = serde_json::to_string_pretty(&report)
            .map_err(|err| AppError::Other(format!("failed to serialize platforms: {err}")))?;
        println!("{text}");
        return Ok(());
    }

    println!("Android SDK: {}", sdk.root().display());
    println!("Platforms:");
    if platforms.is_empty() {
        println!("  (none installed)");
    } else {
        for platform in &platforms {
            let jar_state = if platform.android_jar.is_file() {
                "android.jar present"
            } else {
                "android.jar MISSING"
            };
            println!(
                "  {} (API {}) - {} [{}]",
                platform.name,
                platform.api_level,
                jar_state,
                platform.directory.display()
            );
        }
    }
    println!("Build Tools:");
    if build_tools.is_empty() {
        println!("  (none installed)");
    } else {
        for tool in &build_tools {
            println!("  {} [{}]", tool.version, tool.directory.display());
        }
    }
    if let Some(highest) = &highest_sable_platform {
        println!(
            "Highest Sable android-platforms release: {} (API {}) {}",
            highest.name, highest.api_level, highest.jar_url
        );
    }
    Ok(())
}

fn run_doctor(config: &Config, config_path: Option<&Path>, json: bool) -> AppResult<()> {
    let checks = collect_doctor_checks(config);
    let success = checks
        .iter()
        .all(|check| check.status == "ok" || check.status == "skipped");

    if json {
        let report = DoctorReport {
            success,
            config_path: config_path.map(Path::to_path_buf),
            checks: checks.clone(),
        };
        let text = serde_json::to_string_pretty(&report)
            .map_err(|err| AppError::Other(format!("failed to serialize doctor report: {err}")))?;
        println!("{text}");
    } else {
        println!("Android2Smali doctor");
        if let Some(path) = config_path {
            println!("Config: {}", path.display());
        } else {
            println!("Config: (defaults and environment only)");
        }
        for check in &checks {
            let marker = match check.status {
                "ok" => "[ok]     ",
                "skipped" => "[skip]   ",
                _ => "[missing]",
            };
            println!("{marker} {:<18} {}", check.name, check.detail);
        }
        if !success {
            println!(
                "\nSome prerequisites are missing. Run `Android2Smali install` to download verified tools into this project, or follow the guidance above."
            );
        }
    }

    if success {
        Ok(())
    } else {
        Err(AppError::PrerequisitesMissing(
            "one or more required tools or SDK components are missing; run `Android2Smali doctor` for details"
                .to_string(),
        ))
    }
}

fn run_tools(config: &Config, config_path: Option<&Path>, json: bool) -> AppResult<()> {
    let tools = collect_tool_checks(config);
    if json {
        let report = ToolsReport {
            config_path: config_path.map(Path::to_path_buf),
            tools,
        };
        let text = serde_json::to_string_pretty(&report)
            .map_err(|err| AppError::Other(format!("failed to serialize tools report: {err}")))?;
        println!("{text}");
    } else {
        println!("Android2Smali tools");
        if let Some(path) = config_path {
            println!("Config: {}", path.display());
        } else {
            println!("Config: (defaults and environment only)");
        }
        for check in &tools {
            let marker = match check.status {
                "ok" => "[ok]     ",
                "skipped" => "[skip]   ",
                _ => "[missing]",
            };
            println!("{marker} {:<18} {}", check.name, check.detail);
        }
    }
    Ok(())
}

pub(crate) fn collect_doctor_checks(config: &Config) -> Vec<Check> {
    let mut checks = Vec::new();
    checks.push(check_tool("java", resolve_java(config), |path| {
        path.display().to_string()
    }));
    checks.push(check_tool("javac", resolve_javac(config), |path| {
        path.display().to_string()
    }));

    match resolve_kotlinc(config) {
        Ok(path) => {
            checks.push(Check {
                name: "kotlinc".to_string(),
                status: "ok",
                detail: path.display().to_string(),
            });
            if config.build.include_kotlin_stdlib {
                checks.push(check_tool(
                    "kotlin-stdlib",
                    resolve_kotlin_stdlib(config, &path),
                    |p| p.display().to_string(),
                ));
            } else {
                checks.push(Check {
                    name: "kotlin-stdlib".to_string(),
                    status: "skipped",
                    detail: "disabled by [build].include_kotlin_stdlib".to_string(),
                });
            }
        }
        Err(err) => {
            checks.push(Check {
                name: "kotlinc".to_string(),
                status: "missing",
                detail: err.to_string(),
            });
            if config.build.include_kotlin_stdlib {
                let stdlib_result = resolve_kotlin_stdlib(config, Path::new("kotlinc"));
                checks.push(check_tool("kotlin-stdlib", stdlib_result, |p| {
                    p.display().to_string()
                }));
            }
        }
    }

    match AndroidSdk::discover(config.android.sdk.as_deref()) {
        Ok(sdk) => {
            checks.push(Check {
                name: "android-sdk".to_string(),
                status: "ok",
                detail: sdk.root().display().to_string(),
            });
            match sdk.list_platforms() {
                Ok(platforms) if platforms.is_empty() => {
                    checks.push(Check {
                        name: "android-platforms".to_string(),
                        status: "missing",
                        detail: format!(
                            "no platforms installed in `{}`. Install one with: sdkmanager \"platforms;android-35\"",
                            sdk.platforms_dir().display()
                        ),
                    });
                }
                Ok(platforms) => match sdk.latest_platform() {
                    Ok(_) => {
                        let names = platforms
                            .iter()
                            .map(|p| p.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        checks.push(Check {
                            name: "android-platforms".to_string(),
                            status: "ok",
                            detail: names,
                        });
                    }
                    Err(err) => {
                        checks.push(Check {
                            name: "android-platforms".to_string(),
                            status: "missing",
                            detail: err.to_string(),
                        });
                    }
                },
                Err(err) => {
                    checks.push(Check {
                        name: "android-platforms".to_string(),
                        status: "missing",
                        detail: err.to_string(),
                    });
                }
            }
            match sdk.resolve_build_tools(config.android.build_tools.as_deref()) {
                Ok(tool) => {
                    checks.push(Check {
                        name: "android-build-tools".to_string(),
                        status: "ok",
                        detail: format!("{} [{}]", tool.version, tool.directory.display()),
                    });
                }
                Err(err) => {
                    checks.push(Check {
                        name: "android-build-tools".to_string(),
                        status: "missing",
                        detail: err.to_string(),
                    });
                }
            }
        }
        Err(err) => {
            checks.push(Check {
                name: "android-sdk".to_string(),
                status: "missing",
                detail: err.to_string(),
            });
            checks.push(Check {
                name: "android-platforms".to_string(),
                status: "missing",
                detail: format!("Android SDK not available. {SDK_GUIDANCE}"),
            });
            checks.push(Check {
                name: "android-build-tools".to_string(),
                status: "missing",
                detail: format!("Android SDK not available. {SDK_GUIDANCE}"),
            });
        }
    }

    checks.push(check_form_tool("d8", resolve_d8(config)));
    checks.push(check_form_tool("baksmali", resolve_baksmali(config)));
    checks.push(check_form_tool("smali", resolve_smali(config)));
    checks.push(check_form_tool("apktool", resolve_apktool(config)));
    checks
}

pub(crate) fn collect_tool_checks(config: &Config) -> Vec<Check> {
    let mut tools = Vec::new();
    tools.push(check_tool("java", resolve_java(config), |path| {
        path.display().to_string()
    }));
    tools.push(check_tool("javac", resolve_javac(config), |path| {
        path.display().to_string()
    }));
    match resolve_kotlinc(config) {
        Ok(path) => {
            tools.push(Check {
                name: "kotlinc".to_string(),
                status: "ok",
                detail: path.display().to_string(),
            });
            if config.build.include_kotlin_stdlib {
                tools.push(check_tool(
                    "kotlin-stdlib",
                    resolve_kotlin_stdlib(config, &path),
                    |p| p.display().to_string(),
                ));
            } else {
                tools.push(Check {
                    name: "kotlin-stdlib".to_string(),
                    status: "skipped",
                    detail: "disabled by [build].include_kotlin_stdlib".to_string(),
                });
            }
        }
        Err(err) => {
            tools.push(Check {
                name: "kotlinc".to_string(),
                status: "missing",
                detail: err.to_string(),
            });
        }
    }
    tools.push(check_form_tool("d8", resolve_d8(config)));
    tools.push(check_form_tool("baksmali", resolve_baksmali(config)));
    tools.push(check_form_tool("smali", resolve_smali(config)));
    tools.push(check_form_tool("apktool", resolve_apktool(config)));
    tools
}

fn check_tool<T>(name: &str, result: AppResult<T>, describe: impl FnOnce(&T) -> String) -> Check {
    match result {
        Ok(value) => Check {
            name: name.to_string(),
            status: "ok",
            detail: describe(&value),
        },
        Err(err) => Check {
            name: name.to_string(),
            status: "missing",
            detail: err.to_string(),
        },
    }
}

fn check_form_tool(name: &str, result: AppResult<crate::toolchain::ToolForm>) -> Check {
    check_tool(name, result, |form| {
        let kind = if form.is_jar() { " (JAR)" } else { "" };
        format!("{}{}", form.path().display(), kind)
    })
}
