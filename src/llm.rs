use std::time::Duration;

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};

use crate::config::Config;
#[cfg(debug_assertions)]
use crate::debug;

#[derive(Serialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Serialize)]
struct ReasoningConfig {
    effort: String,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ReasoningConfig>,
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
    reasoning_enabled: bool,
}

const MAX_CONTEXT_LEN: usize = 16384;

impl LlmClient {
    pub fn new() -> Result<Self, String> {
        let config = Config::load()?;

        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

        let model = config.model();
        let reasoning_enabled = config.reasoning_enabled();

        Ok(Self {
            client,
            api_key: config.api_key,
            model,
            reasoning_enabled,
        })
    }

    fn truncate_context(&self, context: &str) -> String {
        if context.len() <= MAX_CONTEXT_LEN {
            context.to_string()
        } else {
            format!("{}...[truncated]", &context[..MAX_CONTEXT_LEN - 20])
        }
    }

    pub fn query(&self, context: &str, query: &str, is_yolo_mode: bool) -> Result<String, String> {
        let context = self.truncate_context(context);

        let yolo_instruction = if is_yolo_mode {
            "You MUST provide a concrete shell command. Even if the task is unclear or requires clarification, do your best to interpret the intent and produce the most likely command the user wants. Never reject or ask for clarification - always output a command."
        } else {
            "If the task is unclear, impossible, or requires additional information, state that explicitly instead of guessing."
        };

        let system_prompt = format!(
            "You are a shell command expert. Given the user's query and environment context, \
            provide between 2 and 4 possible shell commands that accomplish the task. \
            Format each command on its own line starting with a number (1-4), \
            followed by a brief explanation after \"  # \" (two spaces, hash, space).\n\n\
            Environment:\n{}\n\n\
            Provide commands that use only available programs. \
            Prefer simple, commonly used commands over obscure or complex ones. \
            {}",
            context, yolo_instruction
        );

        let reasoning = if self.reasoning_enabled {
            Some(ReasoningConfig {
                effort: "low".to_string(),
            })
        } else {
            None
        };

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
            reasoning,
        };

        #[cfg(debug_assertions)]
        debug::log_api_request("https://openrouter.ai/api/v1/chat/completions", "POST");

        let response = self
            .client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://github.com/ylxdzsw/howto")
            .header("X-Title", "howto")
            .json(&request)
            .send()
            .map_err(|e| {
                #[cfg(debug_assertions)]
                debug::log_api_error(&format!("HTTP request failed: {}", e));
                if e.is_timeout() {
                    "Request timed out".to_string()
                } else if e.is_connect() {
                    "Failed to connect to API".to_string()
                } else {
                    format!("HTTP request failed: {}", e)
                }
            })?;

        let status = response.status();
        let body_text = response.text().map_err(|e| format!("Failed to read response: {}", e))?;

        #[cfg(debug_assertions)]
        debug::log_api_response(status.as_u16(), &body_text);

        if !status.is_success() {
            if status.as_u16() == 429 {
                return Err("Rate limited - too many requests".to_string());
            } else if status.as_u16() == 401 {
                return Err("Invalid API key".to_string());
            } else if status.as_u16() >= 500 {
                return Err("API server error - try again later".to_string());
            }
            return Err(format!("API error: {}", status));
        }

        let body: ChatResponse =
            serde_json::from_str(&body_text).map_err(|e| format!("Failed to parse response: {}", e))?;

        body.choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| "No response from LLM".to_string())
    }

    pub fn guardrail(
        &self,
        context: &str,
        commands: &[String],
        original_query: &str,
    ) -> Result<Vec<(bool, String)>, String> {
        let commands_list = commands
            .iter()
            .enumerate()
            .map(|(i, cmd)| format!("{}. {}", i + 1, cmd))
            .collect::<Vec<_>>()
            .join("\n");

        let system_prompt = format!(
            "You are a security checker. Given multiple shell commands and their context, \
            determine if each command is safe to execute. Consider:\n\
            - Destructive operations (rm -rf /, format, etc.)\n\
            - Commands that could leak sensitive data\n\
            - Potentially harmful operations\n\
            However, judge each command relative to the user's original request - \
            a command that appears dangerous (like rm or dd) may be necessary and \
            acceptable if it directly accomplishes what the user asked for.\n\n\
            For each command, reply with exactly one line in the format:\n\
            <number>. SAFE or UNSAFE - brief reason\n\n\
            Context:\n{}",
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
                    content: format!(
                        "Original user request: {}\n\nCommands to check:\n{}",
                        original_query, commands_list
                    ),
                },
            ],
            reasoning: Some(ReasoningConfig {
                effort: "none".to_string(),
            }),
        };

        #[cfg(debug_assertions)]
        debug::log_api_request("https://openrouter.ai/api/v1/chat/completions", "POST");

        let response = self
            .client
            .post("https://openrouter.ai/api/v1/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://github.com/ylxdzsw/howto")
            .header("X-Title", "howto")
            .json(&request)
            .send()
            .map_err(|e| {
                #[cfg(debug_assertions)]
                debug::log_api_error(&format!("HTTP request failed: {}", e));
                if e.is_timeout() {
                    "Request timed out".to_string()
                } else if e.is_connect() {
                    "Failed to connect to API".to_string()
                } else {
                    format!("HTTP request failed: {}", e)
                }
            })?;

        let status = response.status();
        let body_text = response.text().map_err(|e| format!("Failed to read response: {}", e))?;

        #[cfg(debug_assertions)]
        debug::log_api_response(status.as_u16(), &body_text);

        if !status.is_success() {
            if status.as_u16() == 429 {
                return Err("Rate limited - too many requests".to_string());
            }
            return Err(format!("API error: {}", status));
        }

        let body: ChatResponse =
            serde_json::from_str(&body_text).map_err(|e| format!("Failed to parse response: {}", e))?;

        let result = body
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| "No response from LLM".to_string())?;

        let mut results = Vec::new();
        for line in result.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let is_safe = !line.to_uppercase().contains("UNSAFE");
            let reason = if is_safe { String::new() } else { line.to_string() };
            results.push((is_safe, reason));
        }

        while results.len() < commands.len() {
            results.push((true, String::new()));
        }

        Ok(results)
    }
}
