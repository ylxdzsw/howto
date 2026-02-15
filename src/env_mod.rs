use std::collections::HashSet;
use std::path::PathBuf;
use std::{env, fs};

use crate::cache::CacheManager;

const MAX_FILES_PER_DIR: usize = 500;
const MAX_PROGRAMS: usize = 200;
const MAX_HISTORY_LINES: usize = 50;
const MAX_FILENAME_LEN: usize = 100;
const MAX_HISTORY_TOTAL_LEN: usize = 2000;
const MAX_PWD_FILES: usize = 100;

pub fn get_available_programs() -> HashSet<String> {
    let cache = CacheManager::new();
    let mut programs = HashSet::new();

    if let Ok(path) = env::var("PATH") {
        for dir in path.split(':') {
            let dir = dir.trim();
            if dir.is_empty() {
                continue;
            }

            if let Some(executables) = cache.get_directory_executables(dir) {
                for exe in executables {
                    if programs.len() >= MAX_PROGRAMS {
                        break;
                    }
                    programs.insert(exe);
                }
            } else {
                let mut executables = Vec::new();
                let path = PathBuf::from(dir);
                if let Ok(entries) = fs::read_dir(path) {
                    for entry in entries.flatten().take(MAX_FILES_PER_DIR) {
                        let path = entry.path();
                        if path.is_file()
                            && is_executable(&path)
                            && let Some(name) = path.file_name().and_then(|n| n.to_str())
                        {
                            let truncated = truncate_string(name, MAX_FILENAME_LEN);
                            executables.push(truncated);
                        }
                    }
                }
                cache.set_directory_files(dir, executables.clone(), Vec::new());
                for exe in executables {
                    if programs.len() >= MAX_PROGRAMS {
                        break;
                    }
                    programs.insert(exe);
                }
            }
        }
    }

    programs
}

fn truncate_string(s: &str, max_len: usize) -> String {
    if s.len() <= max_len {
        s.to_string()
    } else {
        format!("{}...", &s[..max_len - 3])
    }
}

fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[allow(dead_code)]
pub fn get_directory_files(dir: &str) -> Vec<(String, bool)> {
    let mut files = Vec::new();

    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten().take(MAX_FILES_PER_DIR) {
            let path = entry.path();
            let name = truncate_string(&entry.file_name().to_string_lossy(), MAX_FILENAME_LEN);
            let is_dir = path.is_dir();
            files.push((name, is_dir));
        }
    }

    files
}

// We choose to include raw lines for robustness and simplicity. LLM should automatically understand it.
pub fn get_history() -> (String, bool) {
    let home = env::var("HOME").ok();
    let shell = get_shell();

    let history_path = if shell.contains("zsh") {
        home.as_ref().map(|h| format!("{}/.zsh_history", h))
    } else if shell.contains("fish") {
        home.as_ref().map(|h| format!("{}/.local/share/fish/fish_history", h))
    } else {
        home.as_ref().map(|h| format!("{}/.bash_history", h))
    };

    let mut history_lines = Vec::new();

    if let Some(path) = history_path {
        if let Ok(bytes) = fs::read(&path) {
            let content = String::from_utf8_lossy(&bytes);
            for line in content.lines().rev().take(MAX_HISTORY_LINES) {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    history_lines.push(trimmed.to_string());
                }
            }
        }
    }

    history_lines.reverse();

    let history_str = history_lines.join("\n");
    let truncated = history_str.len() > MAX_HISTORY_TOTAL_LEN;
    let final_str = if truncated {
        history_str[..MAX_HISTORY_TOTAL_LEN].to_string()
    } else {
        history_str
    };
    (final_str, truncated)
}

pub fn get_shell() -> String {
    env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
}

pub fn get_ostype() -> String {
    env::var("OSTYPE").unwrap_or_else(|_| {
        // Fallback: try to detect from uname
        std::process::Command::new("uname")
            .arg("-s")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase())
            .unwrap_or_else(|_| "unknown".to_string())
    })
}

pub fn get_pwd_files() -> (String, Vec<String>) {
    let cache = CacheManager::new();
    let pwd = env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| ".".to_string());

    if let Some(files) = cache.get_directory_files(&pwd) {
        return (pwd, files);
    }

    let mut files = Vec::new();
    let path = PathBuf::from(&pwd);
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten().take(MAX_PWD_FILES) {
            let name = truncate_string(&entry.file_name().to_string_lossy(), MAX_FILENAME_LEN);
            let is_dir = entry.path().is_dir();
            let prefix = if is_dir { "d:" } else { "f:" };
            files.push(format!("{}{}", prefix, name));
        }
    }

    // Get executables for the current directory as well
    let mut executables = Vec::new();
    let path = PathBuf::from(&pwd);
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten().take(MAX_FILES_PER_DIR) {
            let path = entry.path();
            if path.is_file()
                && is_executable(&path)
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
            {
                let truncated = truncate_string(name, MAX_FILENAME_LEN);
                executables.push(truncated);
            }
        }
    }

    cache.set_directory_files(&pwd, executables, files.clone());
    (pwd, files)
}

pub fn build_context() -> String {
    let programs = get_available_programs();
    let (history_str, truncated) = get_history();
    let shell = get_shell();
    let ostype = get_ostype();
    let (pwd, pwd_files) = get_pwd_files();

    let programs_str = programs
        .iter()
        .take(MAX_PROGRAMS)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let pwd_files_str = pwd_files.join(", ");
    let history_header = if truncated {
        "Last 2000 characters in history"
    } else {
        "Last 50 lines in history"
    };

    format!(
        "=== Environment Context ===\nPWD: {}\nFiles in PWD: {}\nAvailable programs: {}\nOSTYPE: {}\nShell: {}\n=== {} ===\n{}",
        pwd, pwd_files_str, programs_str, ostype, shell, history_header, history_str
    )
}
