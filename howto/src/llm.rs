use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Serialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Deserialize)]
struct ResponseMessage {
    content: String,
}

pub struct LlmClient {
    client: Client,
    api_key: String,
    model: String,
}

impl LlmClient {
    pub fn new() -> Result<Self, String> {
        let config = Config::load()?;

        let client = Client::builder()
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

        let model = config.model();

        Ok(Self {
            client,
            api_key: config.api_key,
            model,
        })
    }

    pub fn query(&self, context: &str, query: &str) -> Result<String, String> {
        let system_prompt = format!(
            "You are a shell command expert. Given the user's query and environment context, \
            provide up to 4 possible shell commands that accomplish the task. \
            Format each command on its own line starting with a number (1-4), \
            followed by a brief explanation after a dash.\n\n\
            Environment:\n{}\n\n\
            Provide commands that use only available programs.",
            context
        );

        let request = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: system_prompt,
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: query.to_string(),
                },
            ],
        };

        let response = self
            .client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .map_err(|e| format!("HTTP request failed: {}", e))?;

        if !response.status().is_success() {
            return Err(format!("API error: {}", response.status()));
        }

        let body: ChatResponse = response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))?;

        body.choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| "No response from LLM".to_string())
    }

    pub fn guardrail(&self, context: &str, command: &str) -> Result<(bool, String), String> {
        let system_prompt = format!(
            "You are a security checker. Given a shell command and its context, \
            determine if it is safe to execute. Consider:\n\
            - Destructive operations (rm -rf /, format, etc.)\n\
            - Commands that could leak sensitive data\n\
            - Potentially harmful operations\n\
            Reply with ONLY 'SAFE' or 'UNSAFE' followed by a brief reason.\n\n\
            Context: {}",
            context
        );

        let request = ChatRequest {
            model: self.model.clone(),
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: system_prompt,
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: format!("Is this command safe to run?\nCommand: {}", command),
                },
            ],
        };

        let response = self
            .client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .map_err(|e| format!("HTTP request failed: {}", e))?;

        if !response.status().is_success() {
            return Err(format!("API error: {}", response.status()));
        }

        let body: ChatResponse = response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))?;

        let result = body
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| "No response from LLM".to_string())?;

        let is_safe = !result.to_uppercase().contains("UNSAFE");
        let reason = if is_safe {
            String::new()
        } else {
            result.trim().to_string()
        };

        Ok((is_safe, reason))
    }
}
