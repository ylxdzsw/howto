use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    pub api_key: String,
    pub model: Option<String>,
    pub reasoning_enabled: Option<bool>,
    pub guardrail_enabled: Option<bool>,
    pub guardrail_reasoning_enabled: Option<bool>,
    pub api_url: Option<String>,
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let config_path = Self::config_path()?;

        if !config_path.exists() {
            return Err(format!(
                "Config file not found.\n\n\
                 Please create: {}\n\n\
                 With content:\n{}\n\n\
                 Get your API key from https://openrouter.ai/settings",
                config_path.display(),
                Self::template()
            ));
        }

        let content = fs::read_to_string(&config_path).map_err(|e| format!("Failed to read config: {}", e))?;

        serde_json::from_str(&content).map_err(|e| {
            format!(
                "Invalid config format.\n\n\
                 Please create: {}\n\n\
                 With content:\n{}\n\n\
                 Error: {}",
                config_path.display(),
                Self::template(),
                e
            )
        })
    }

    fn config_path() -> Result<PathBuf, String> {
        let config_dir = dirs::config_dir()
            .ok_or("Could not find config directory")?
            .join("howto");

        Ok(config_dir.join("config.json"))
    }

    pub fn model(&self) -> String {
        self.model.clone().unwrap_or_else(|| "openrouter/free".to_string())
    }

    pub fn reasoning_enabled(&self) -> bool {
        self.reasoning_enabled.unwrap_or(true)
    }

    pub fn guardrail_enabled(&self) -> bool {
        self.guardrail_enabled.unwrap_or(true)
    }

    pub fn guardrail_reasoning_enabled(&self) -> bool {
        self.guardrail_reasoning_enabled.unwrap_or(false)
    }

    pub fn api_url(&self) -> String {
        self.api_url
            .clone()
            .unwrap_or_else(|| "https://openrouter.ai/api/v1/chat/completions".to_string())
    }

    pub fn template() -> String {
        r#"{
  "api_key": "sk-or-v1-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
  "model": "openrouter/free",
  "reasoning_enabled": true,
  "guardrail_enabled": true,
  "guardrail_reasoning_enabled": false,
  "api_url": "https://openrouter.ai/api/v1/chat/completions"
}"#
        .to_string()
    }
}
