use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    pub api_key: String,
    pub model: Option<String>,
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let config_path = Self::config_path()?;

        if !config_path.exists() {
            return Err(format!(
                "Config file not found at {}\n\
                Create it with: {{\"api_key\": \"your_key\", \"model\": \"openai/gpt-4o-mini\"}}",
                config_path.display()
            ));
        }

        let content = fs::read_to_string(&config_path).map_err(|e| format!("Failed to read config: {}", e))?;

        serde_json::from_str(&content).map_err(|e| format!("Failed to parse config: {}", e))
    }

    fn config_path() -> Result<PathBuf, String> {
        let config_dir = dirs::config_dir()
            .ok_or("Could not find config directory")?
            .join("howto");

        Ok(config_dir.join("config.json"))
    }

    pub fn model(&self) -> String {
        self.model.clone().unwrap_or_else(|| "openai/gpt-4o-mini".to_string())
    }
}
