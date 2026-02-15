use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::time::SystemTime;

fn log_file_path() -> PathBuf {
    PathBuf::from("howto-debug.log")
}

fn format_timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    let hours = (secs / 3600) % 24;
    let mins = (secs / 60) % 60;
    let secs = secs % 60;
    format!("[{:02}:{:02}:{:02}]", hours, mins, secs)
}

fn log_separator() {
    let log_path = log_file_path();
    let _ = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .and_then(|mut file| writeln!(file, "{}", "─".repeat(80)));
}

fn log_message(message: &str) {
    let log_path = log_file_path();
    let timestamp = format_timestamp();

    let _ = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .and_then(|mut file| writeln!(file, "{} {}", timestamp, message));
}

fn log_multi_line(content: &str) {
    let mut lines: Vec<&str> = content.lines().map(|line| line.trim_end()).collect();

    while let Some(first) = lines.first() {
        if first.is_empty() {
            lines.remove(0);
        } else {
            break;
        }
    }

    while let Some(last) = lines.last() {
        if last.is_empty() {
            lines.pop();
        } else {
            break;
        }
    }

    for line in lines {
        log_message(line);
    }
}

pub fn log_session_start() {
    log_separator();
    log_message("SESSION STARTED");
    log_separator();
}

pub fn log_query(query: &str) {
    log_message(&format!("📝 USER QUERY: {}", query));
}

pub fn log_prompt(prompt: &str) {
    log_message("🧠 PROMPT SENT TO LLM:");
    log_multi_line(prompt);
}

pub fn log_command(cmd: &str) {
    log_message(&format!("💻 SELECTED COMMAND: {}", cmd));
}

pub fn log_api_request(url: &str, method: &str) {
    log_message(&format!("🌐 API REQUEST: {} {}", method, url));
}

pub fn log_api_response(status: u16, body: &str) {
    log_message(&format!("📡 API RESPONSE: Status {}", status));
    log_message("📄 RESPONSE BODY:");
    log_multi_line(body);
}

pub fn log_api_error(error: &str) {
    log_message(&format!("❌ API ERROR: {}", error));
}

pub fn log_custom(message: &str) {
    log_multi_line(message);
}
