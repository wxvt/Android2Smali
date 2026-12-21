use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::core::error::{AppError, AppResult};

pub const ENV_CONFIG: &str = "ANDROID2SMALI_CONFIG";
pub const ENV_WORK_DIR: &str = "ANDROID2SMALI_WORK_DIR";
pub const ENV_CACHE_DIR: &str = "ANDROID2SMALI_CACHE_DIR";
pub const ENV_DISABLE_CACHE: &str = "ANDROID2SMALI_DISABLE_CACHE";
pub const ENV_PLATFORM: &str = "ANDROID2SMALI_PLATFORM";
pub const ENV_BUILD_TOOLS: &str = "ANDROID2SMALI_BUILD_TOOLS";
pub const ENV_MIN_API: &str = "ANDROID2SMALI_MIN_API";
pub const ENV_KEEP_INTERMEDIATES: &str = "ANDROID2SMALI_KEEP_INTERMEDIATES";
pub const ENV_TIMEOUT_SECS: &str = "ANDROID2SMALI_TIMEOUT_SECS";
pub const ENV_JAVA: &str = "A2S_JAVA";
pub const ENV_JAVAC: &str = "A2S_JAVAC";
pub const ENV_KOTLINC: &str = "A2S_KOTLINC";
pub const ENV_KOTLIN_STDLIB: &str = "A2S_KOTLIN_STDLIB";
pub const ENV_BAKSMALI: &str = "A2S_BAKSMALI";
pub const ENV_SMALI: &str = "A2S_SMALI";
pub const ENV_APKTOOL: &str = "A2S_APKTOOL";
pub const ENV_D8: &str = "A2S_D8";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub android: AndroidConfig,
    pub tools: ToolsConfig,
    pub build: BuildConfig,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AndroidConfig {
    pub sdk: Option<PathBuf>,
    pub platform: Option<String>,
    pub build_tools: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolsConfig {
    pub java: Option<String>,
    pub javac: Option<String>,
    pub kotlinc: Option<String>,
    pub kotlin_stdlib: Option<String>,
    pub baksmali: Option<String>,
    pub smali: Option<String>,
    pub apktool: Option<String>,
    pub d8: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BuildConfig {
    pub min_api: u32,
    pub keep_intermediates: bool,
    pub timeout_secs: u64,
    /// JVM bytecode target for javac/kotlinc. Defaults to Java 8 for broad D8 compatibility.
    pub java_release: u32,
    /// Include the Kotlin standard library as a D8 program input so the DEX is self-contained.
    pub include_kotlin_stdlib: bool,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            min_api: 21,
            keep_intermediates: false,
            timeout_secs: 600,
            java_release: 8,
            include_kotlin_stdlib: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedConfig {
    pub config: Config,
    pub path: Option<PathBuf>,
}

impl Config {
    /// Applies environment variable overrides on top of a file/default configuration.
    pub fn apply_env(&mut self) -> AppResult<()> {
        if let Some(value) =
            env_non_empty("ANDROID_HOME").or_else(|| env_non_empty("ANDROID_SDK_ROOT"))
        {
            self.android.sdk = Some(PathBuf::from(value));
        }
        if let Some(value) = env_non_empty(ENV_PLATFORM) {
            self.android.platform = Some(value);
        }
        if let Some(value) = env_non_empty(ENV_BUILD_TOOLS) {
            self.android.build_tools = Some(value);
        }

        override_str(&mut self.tools.java, ENV_JAVA);
        override_str(&mut self.tools.javac, ENV_JAVAC);
        override_str(&mut self.tools.kotlinc, ENV_KOTLINC);
        override_str(&mut self.tools.kotlin_stdlib, ENV_KOTLIN_STDLIB);
        override_str(&mut self.tools.baksmali, ENV_BAKSMALI);
        override_str(&mut self.tools.smali, ENV_SMALI);
        override_str(&mut self.tools.apktool, ENV_APKTOOL);
        override_str(&mut self.tools.d8, ENV_D8);

        if let Some(value) = env_non_empty(ENV_MIN_API) {
            let parsed: u32 = value.parse().map_err(|_| {
                AppError::config(
                    None,
                    format!("{ENV_MIN_API} must be a positive integer, got `{value}`"),
                )
            })?;
            if parsed == 0 {
                return Err(AppError::config(
                    None,
                    format!("{ENV_MIN_API} must be greater than 0"),
                ));
            }
            self.build.min_api = parsed;
        }
        if let Some(value) = env_non_empty(ENV_KEEP_INTERMEDIATES) {
            self.build.keep_intermediates = parse_bool(&value, ENV_KEEP_INTERMEDIATES)?;
        }
        if let Some(value) = env_non_empty(ENV_TIMEOUT_SECS) {
            let parsed: u64 = value.parse().map_err(|_| {
                AppError::config(
                    None,
                    format!("{ENV_TIMEOUT_SECS} must be a positive integer, got `{value}`"),
                )
            })?;
            if parsed == 0 {
                return Err(AppError::config(
                    None,
                    format!("{ENV_TIMEOUT_SECS} must be greater than 0"),
                ));
            }
            self.build.timeout_secs = parsed;
        }
        Ok(())
    }

    /// Applies explicit CLI overrides, which have the highest precedence.
    pub fn apply_cli_overrides(
        &mut self,
        platform: Option<&str>,
        min_api: Option<u32>,
        keep_intermediates: bool,
    ) -> AppResult<()> {
        if let Some(platform) = platform {
            self.android.platform = Some(platform.to_string());
        }
        if let Some(min_api) = min_api {
            if min_api == 0 {
                return Err(AppError::invalid_arguments(
                    "--min-api must be greater than 0",
                ));
            }
            self.build.min_api = min_api;
        }
        if keep_intermediates {
            self.build.keep_intermediates = true;
        }
        Ok(())
    }

    pub fn timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.build.timeout_secs.max(1))
    }
}

/// Loads configuration: defaults, optional file, then environment overrides.
pub fn load_config(explicit_path: Option<&Path>) -> AppResult<LoadedConfig> {
    let path = resolve_config_path(explicit_path)?;
    let mut config = match &path {
        Some(path) => read_config_file(path)?,
        None => Config::default(),
    };
    config.apply_env()?;
    Ok(LoadedConfig { config, path })
}

fn resolve_config_path(explicit_path: Option<&Path>) -> AppResult<Option<PathBuf>> {
    if let Some(path) = explicit_path {
        if !path.is_file() {
            return Err(AppError::config(
                Some(path),
                "configuration file does not exist",
            ));
        }
        return Ok(Some(path.to_path_buf()));
    }
    if let Some(value) = env_non_empty(ENV_CONFIG) {
        let path = PathBuf::from(value);
        if !path.is_file() {
            return Err(AppError::config(
                Some(&path),
                format!("{ENV_CONFIG} points to a file that does not exist"),
            ));
        }
        return Ok(Some(path));
    }
    let default = default_config_path();
    if let Some(path) = default
        && path.is_file()
    {
        return Ok(Some(path));
    }
    Ok(None)
}

fn read_config_file(path: &Path) -> AppResult<Config> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| AppError::config(Some(path), format!("unable to read file: {err}")))?;
    let mut config: Config = toml::from_str(&text)
        .map_err(|err| AppError::config(Some(path), format!("invalid TOML: {err}")))?;

    // Relative paths in a configuration file are resolved against that file's directory.
    if let Some(sdk) = config.android.sdk.clone()
        && sdk.is_relative()
        && let Some(parent) = path.parent()
    {
        config.android.sdk = Some(parent.join(sdk));
    }
    let base = path.parent().map(Path::to_path_buf);
    for slot in [
        &mut config.tools.java,
        &mut config.tools.javac,
        &mut config.tools.kotlinc,
        &mut config.tools.kotlin_stdlib,
        &mut config.tools.baksmali,
        &mut config.tools.smali,
        &mut config.tools.apktool,
        &mut config.tools.d8,
    ] {
        if let Some(value) = slot.as_deref()
            && looks_like_relative_path(value)
            && let Some(base) = &base
        {
            let joined = base.join(value).to_string_lossy().into_owned();
            *slot = Some(joined);
        }
    }

    if config.build.min_api == 0 {
        return Err(AppError::config(
            Some(path),
            "[build].min_api must be greater than 0",
        ));
    }
    if config.build.timeout_secs == 0 {
        return Err(AppError::config(
            Some(path),
            "[build].timeout_secs must be greater than 0",
        ));
    }
    if config.build.java_release == 0 {
        return Err(AppError::config(
            Some(path),
            "[build].java_release must be greater than 0",
        ));
    }
    Ok(config)
}

fn override_str(slot: &mut Option<String>, env_name: &str) {
    if let Some(value) = env_non_empty(env_name) {
        *slot = Some(value);
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn parse_bool(value: &str, name: &str) -> AppResult<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(AppError::config(
            None,
            format!("{name} must be a boolean (true/false), got `{value}`"),
        )),
    }
}

fn looks_like_relative_path(value: &str) -> bool {
    let path = Path::new(value);
    if !path.is_relative() {
        return false;
    }
    value.contains('/') || value.contains('\\') || value.starts_with('.')
}

fn default_config_path() -> Option<PathBuf> {
    if let Some(appdata) = env_non_empty("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("android2smali")
                .join("config.toml"),
        );
    }
    if let Some(xdg) = env_non_empty("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(xdg).join("android2smali").join("config.toml"));
    }
    env_non_empty("HOME").map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("android2smali")
            .join("config.toml")
    })
}
