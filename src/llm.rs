use std::time::Duration;

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};

use crate::config::Config;
#[cfg(debug_assertions)]
use crate::debug;

#[derive(Serialize, Deserialize, Debug)]
pub struct Command {
    pub command: String,
    pub explanation: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct CommandsResponse {
    pub commands: Vec<Command>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct GuardrailResult {
    pub is_safe: bool,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct GuardrailResponse {
    pub results: Vec<GuardrailResult>,
}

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
struct ResponseFormatJsonSchema {
    name: String,
    schema: serde_json::Value,
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    type_: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    json_schema: Option<ResponseFormatJsonSchema>,
}

#[derive(Serialize)]
struct Plugin {
    id: String,
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ReasoningConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<ResponseFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plugins: Option<Vec<Plugin>>,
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
    guardrail_reasoning_enabled: bool,
    base_url: String,
}

const MAX_CONTEXT_LEN: usize = 16384;

impl LlmClient {
    pub fn new() -> Result<Self, String> {
        let config = Config::load()?;
        Self::from_config(&config)
    }

    pub fn from_config(config: &Config) -> Result<Self, String> {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

        let model = config.model();
        let reasoning_enabled = config.reasoning_enabled();
        let guardrail_reasoning_enabled = config.guardrail_reasoning_enabled();
        let base_url = config.api_url();

        Ok(Self {
            client,
            api_key: config.api_key.clone(),
            model,
            reasoning_enabled,
            guardrail_reasoning_enabled,
            base_url,
        })
    }

    fn truncate_context(&self, context: &str) -> String {
        if context.len() <= MAX_CONTEXT_LEN {
            context.to_string()
        } else {
            format!("{}...[truncated]", &context[..MAX_CONTEXT_LEN - 20])
        }
    }

    pub fn query(&self, context: &str, query: &str, is_yolo_mode: bool) -> Result<CommandsResponse, String> {
        let context = self.truncate_context(context);

        let yolo_instruction = if is_yolo_mode {
            "You MUST provide exactly 1 concrete shell command. Even if the task is unclear or requires clarification, do your best to interpret the intent and produce the most likely command the user wants. Never reject or ask for clarification - always output a command."
        } else {
            "Provide between 2 and 4 possible shell commands. If the task is unclear, impossible, or requires additional information, still provide commands that attempt to address the user's intent as best as possible."
        };

        let system_prompt = format!(
            "You are a shell command expert. Given the user's query and environment context, \
             provide shell commands that accomplish the task.\n\n\
             Environment:\n{}\n\n\
             Provide commands that use only available programs. \
             Prefer simple, commonly used commands over obscure or complex ones. \
             {}\n\n\
             YOU MUST RESPOND WITH ONLY A JSON OBJECT, NO OTHER TEXT. \
             The JSON must match this schema: {{ \"commands\": [ {{ \"command\": \"shell command here\", \"explanation\": \"brief explanation\" }} ] }}",
            context, yolo_instruction
        );

        let reasoning = if self.reasoning_enabled {
            Some(ReasoningConfig {
                effort: "low".to_string(),
            })
        } else {
            None
        };

        let response_format = Some(ResponseFormat {
            type_: "json_object".to_string(),
            json_schema: None,
        });

        let plugins = Some(vec![Plugin {
            id: "response-healing".to_string(),
        }]);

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
            response_format,
            plugins,
        };

        #[cfg(debug_assertions)]
        {
            debug::log_api_request(&self.base_url, "POST");
            if let Ok(request_json) = serde_json::to_string_pretty(&request) {
                debug::log_custom(&format!("📤 REQUEST BODY:\n{}", request_json));
            }
        }

        let response = self
            .client
            .post(&self.base_url)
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

        let content = body
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| "No response from LLM".to_string())?;

        match serde_json::from_str::<CommandsResponse>(&content) {
            Ok(response) => Ok(response),
            Err(_) => parse_plain_text_commands(&content, is_yolo_mode),
        }
    }
}

fn parse_plain_text_commands(content: &str, is_yolo_mode: bool) -> Result<CommandsResponse, String> {
    let lines: Vec<String> = content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.to_string())
        .collect();

    let mut commands = Vec::new();

    for line in lines {
        if let Some((cmd, explanation)) = parse_command_line(&line) {
            commands.push(Command {
                command: cmd,
                explanation,
            });
        }
    }

    if commands.is_empty() {
        return Err("No commands found in response".to_string());
    }

    if is_yolo_mode {
        Ok(CommandsResponse {
            commands: vec![commands.into_iter().next().unwrap()],
        })
    } else {
        Ok(CommandsResponse { commands })
    }
}

fn parse_command_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();

    let parts: Vec<&str> = line.splitn(2, "  # ").collect();
    if parts.len() == 2 {
        let cmd = parts[0]
            .split_once('.')
            .map(|x| x.1)
            .unwrap_or(parts[0])
            .trim()
            .to_string();
        return Some((cmd, parts[1].trim().to_string()));
    }

    let parts: Vec<&str> = line.splitn(2, " - ").collect();
    if parts.len() == 2 {
        let cmd = parts[0]
            .split_once('.')
            .map(|x| x.1)
            .unwrap_or(parts[0])
            .trim()
            .trim_matches('`')
            .to_string();
        return Some((cmd, parts[1].trim().to_string()));
    }

    let cmd = if line.starts_with(|c: char| c.is_ascii_digit()) {
        if let Some(dot_pos) = line.find('.') {
            line[dot_pos + 1..].trim().trim_matches('`').to_string()
        } else {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                parts[1..].join(" ").trim_matches('`').to_string()
            } else {
                line.trim().trim_matches('`').to_string()
            }
        }
    } else {
        line.trim().trim_matches('`').to_string()
    };

    if !cmd.is_empty() {
        Some((cmd, "".to_string()))
    } else {
        None
    }
}

impl LlmClient {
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
             YOU MUST RESPOND WITH ONLY A JSON OBJECT, NO OTHER TEXT. \
             The JSON must match this schema: {{ \"results\": [ {{ \"is_safe\": true/false, \"reason\": \"\" if safe else brief explanation why unsafe }} ] }}\n\n\
             Context:\n{}",
            context
        );

        let response_format = Some(ResponseFormat {
            type_: "json_object".to_string(),
            json_schema: None,
        });

        let plugins = Some(vec![Plugin {
            id: "response-healing".to_string(),
        }]);

        let reasoning = if self.guardrail_reasoning_enabled {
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
                    content: format!(
                        "Original user request: {}\n\nCommands to check:\n{}",
                        original_query, commands_list
                    ),
                },
            ],
            reasoning,
            response_format,
            plugins,
        };

        #[cfg(debug_assertions)]
        {
            debug::log_api_request(&self.base_url, "POST");
            if let Ok(request_json) = serde_json::to_string_pretty(&request) {
                debug::log_custom(&format!("📤 GUARDRAIL REQUEST BODY:\n{}", request_json));
            }
        }

        let response = self
            .client
            .post(&self.base_url)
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

        let content = body
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| "No response from LLM".to_string())?;

        let parsed_results = match serde_json::from_str::<GuardrailResponse>(&content) {
            Ok(response) => response.results,
            Err(_) => parse_plain_text_guardrail(&content, commands.len()),
        };

        let mut results = Vec::new();
        for res in parsed_results {
            results.push((res.is_safe, res.reason));
        }

        while results.len() < commands.len() {
            results.push((true, String::new()));
        }

        Ok(results)
    }
}

fn parse_plain_text_guardrail(content: &str, _num_commands: usize) -> Vec<GuardrailResult> {
    let mut results = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let is_safe = !line.to_uppercase().contains("UNSAFE");
        let reason = if is_safe { String::new() } else { line.to_string() };
        results.push(GuardrailResult { is_safe, reason });
    }
    results
}
