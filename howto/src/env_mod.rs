use std::collections::HashSet;
use std::path::PathBuf;
use std::{env, fs};

use crate::cache::CacheManager;

const MAX_FILES_PER_DIR: usize = 5000;
const MAX_PROGRAMS: usize = 500;
const MAX_HISTORY_LINES: usize = 100;
const MAX_FILENAME_LEN: usize = 100;
const MAX_HISTORY_LEN: usize = 500;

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
                        if path.is_file() && is_executable(&path) {
                            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                                let truncated = truncate_string(name, MAX_FILENAME_LEN);
                                executables.push(truncated);
                            }
                        }
                    }
                }
                cache.set_directory_executables(dir, executables.clone());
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

pub fn get_history() -> Vec<String> {
    let cache = CacheManager::new();
    let history_key = match CacheManager::compute_history_key() {
        Some(key) => key,
        None => return Vec::new(),
    };

    if let Some(commands) = cache.get_history(&history_key) {
        return commands;
    }

    let mut history = Vec::new();

    let home = env::var("HOME").ok();

    let history_paths = vec![
        home.as_ref().map(|h| format!("{}/.bash_history", h)),
        home.as_ref().map(|h| format!("{}/.zsh_history", h)),
    ];

    for path_opt in history_paths {
        if let Some(path) = path_opt {
            if let Ok(content) = fs::read_to_string(&path) {
                for line in content.lines().rev().take(MAX_HISTORY_LINES) {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() && !trimmed.starts_with('#') {
                        history.push(truncate_string(trimmed, MAX_HISTORY_LEN));
                    }
                }
                break;
            }
        }
    }

    cache.set_history(&history_key, history.clone());
    history
}

pub fn get_shell() -> String {
    env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
}

pub fn build_context() -> String {
    let programs = get_available_programs();
    let history = get_history();
    let shell = get_shell();

    let programs_str = programs
        .iter()
        .take(MAX_PROGRAMS)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let history_str = history.join("\n");

    format!(
        "Available programs: {}\nShell: {}\nRecent history:\n{}",
        programs_str, shell, history_str
    )
}
