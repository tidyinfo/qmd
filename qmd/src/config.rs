//! Platform-aware path resolution (XDG-style).
//!
//! All qmd data lives under standard platform directories:
//! - **Database**: `~/.cache/qmd/{index}.sqlite`
//! - **Config**:   `~/.config/qmd/{index}.yml` (override: `$QMD_CONFIG_DIR`)
//! - **Models**:   `~/.cache/qmd/models/`
//! - **LLM config**: `~/.config/qmd/llm.toml`

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Default glob pattern for markdown file discovery.
pub const DEFAULT_GLOB: &str = "**/*.md";

/// Directories always excluded from indexing.
pub const EXCLUDE_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".cache",
    "vendor",
    "dist",
    "build",
    "target",
];

/// Resolve the database path for a named index.
///
/// Returns `~/.cache/qmd/{index_name}.sqlite`, creating parent dirs.
///
/// # Errors
///
/// Returns an error if the cache directory cannot be determined or created.
pub fn db_path(index_name: &str) -> Result<PathBuf> {
    let dir = dirs::cache_dir()
        .ok_or_else(|| Error::Config("cannot determine cache directory".into()))?
        .join("qmd");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!("{index_name}.sqlite")))
}

/// Resolve the config directory.
///
/// Uses `$QMD_CONFIG_DIR` if set, otherwise `~/.config/qmd`.
///
/// # Errors
///
/// Returns an error if the config directory cannot be determined.
pub fn config_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("QMD_CONFIG_DIR") {
        return Ok(PathBuf::from(dir));
    }
    dirs::config_dir()
        .map(|d| d.join("qmd"))
        .ok_or_else(|| Error::Config("cannot determine config directory".into()))
}

/// Resolve the config file path for a named index.
///
/// Returns `~/.config/qmd/{index_name}.yml`.
///
/// # Errors
///
/// Returns an error if the config directory cannot be determined.
pub fn config_path(index_name: &str) -> Result<PathBuf> {
    Ok(config_dir()?.join(format!("{index_name}.yml")))
}

/// Resolve the model cache directory.
///
/// Returns `~/.cache/qmd/models/`, creating it if needed.
///
/// # Errors
///
/// Returns an error if the cache directory cannot be determined or created.
pub fn model_cache_dir() -> Result<PathBuf> {
    let dir = dirs::cache_dir()
        .ok_or_else(|| Error::Config("cannot determine cache directory".into()))?
        .join("qmd")
        .join("models");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

// ─── LLM / Embedding configuration ──────────────────────────────────────────

/// LLM operating mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LlmMode {
    /// Use a local llama.cpp GGUF model (default).
    #[default]
    Local,
    /// Call an OpenAI-compatible HTTP API (LM Studio, Ollama, etc.).
    Remote,
}

/// LLM configuration loaded from `~/.config/qmd/llm.toml` or environment variables.
///
/// Environment variables take precedence over the config file.
///
/// | Field         | Env var            | Default           |
/// |---------------|--------------------|-------------------|
/// | `mode`        | `QMD_LLM_MODE`     | `"local"`         |
/// | `base_url`    | `QMD_LLM_URL`      | —                 |
/// | `api_key`     | `QMD_LLM_KEY`      | —                 |
/// | `model`       | `QMD_LLM_MODEL`    | `"local-model"`   |
/// | `embed_mode`  | `QMD_EMBED_MODE`   | `"local"`         |
/// | `embed_url`   | `QMD_EMBED_URL`    | same as `base_url`|
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LlmConfig {
    /// LLM inference mode.
    #[serde(default)]
    pub mode: LlmMode,
    /// Base URL for the remote API (e.g. `http://192.168.1.111:1234/v1`).
    pub base_url: Option<String>,
    /// API key (`None` = no auth header sent).
    pub api_key: Option<String>,
    /// Model name sent in requests.
    #[serde(default = "default_model")]
    pub model: String,
    /// Embedding inference mode (defaults to same as `mode`).
    pub embed_mode: Option<LlmMode>,
    /// Base URL for the embedding API (defaults to `base_url`).
    pub embed_url: Option<String>,
}

fn default_model() -> String {
    "local-model".to_string()
}

impl LlmConfig {
    /// Load config from file, then overlay environment variables.
    ///
    /// File path: `~/.config/qmd/llm.toml`.
    /// If the file does not exist, starts from defaults.
    pub fn load() -> Self {
        let mut cfg = Self::from_file().unwrap_or_default();
        cfg.apply_env();
        cfg
    }

    /// Parse `~/.config/qmd/llm.toml` if it exists.
    fn from_file() -> Option<Self> {
        let path = config_dir().ok()?.join("llm.toml");
        let text = std::fs::read_to_string(path).ok()?;
        toml::from_str(&text).ok()
    }

    /// Override fields from environment variables.
    fn apply_env(&mut self) {
        if let Ok(v) = std::env::var("QMD_LLM_MODE") {
            self.mode = match v.to_ascii_lowercase().as_str() {
                "remote" => LlmMode::Remote,
                _ => LlmMode::Local,
            };
        }
        if let Ok(v) = std::env::var("QMD_LLM_URL") {
            self.base_url = Some(v);
        }
        if let Ok(v) = std::env::var("QMD_LLM_KEY") {
            self.api_key = Some(v);
        }
        if let Ok(v) = std::env::var("QMD_LLM_MODEL") {
            self.model = v;
        }
        if let Ok(v) = std::env::var("QMD_EMBED_MODE") {
            self.embed_mode = Some(match v.to_ascii_lowercase().as_str() {
                "remote" => LlmMode::Remote,
                _ => LlmMode::Local,
            });
        }
        if let Ok(v) = std::env::var("QMD_EMBED_URL") {
            self.embed_url = Some(v);
        }
    }

    /// Returns true if LLM is configured for remote mode.
    #[must_use]
    pub fn is_remote(&self) -> bool {
        self.mode == LlmMode::Remote
    }

    /// Returns true if embedding is configured for remote mode.
    #[must_use]
    pub fn embed_is_remote(&self) -> bool {
        self.embed_mode.as_ref().unwrap_or(&self.mode) == &LlmMode::Remote
    }

    /// Effective embedding base URL (falls back to `base_url`).
    #[must_use]
    pub fn effective_embed_url(&self) -> Option<&str> {
        self.embed_url.as_deref().or(self.base_url.as_deref())
    }
}
