use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const TTL_SECS: u64 = 300;

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    directories: HashMap<String, DirCacheEntry>,
    history: HashMap<String, HistoryCacheEntry>,
}

#[derive(Serialize, Deserialize)]
struct DirCacheEntry {
    executables: Vec<String>,
    all_files: Vec<String>,
    timestamp: u64,
}

#[derive(Serialize, Deserialize)]
struct HistoryCacheEntry {
    commands: Vec<String>,
    timestamp: u64,
}

pub struct CacheManager {
    cache_dir: PathBuf,
}

impl CacheManager {
    pub fn new() -> Self {
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from(".cache"))
            .join("howto");

        Self { cache_dir }
    }

    fn cache_path(&self) -> PathBuf {
        self.cache_dir.join("env_cache.json")
    }

    fn now() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    fn is_expired(&self, timestamp: u64) -> bool {
        Self::now().saturating_sub(timestamp) > TTL_SECS
    }

    fn load(&self) -> Cache {
        let path = self.cache_path();
        if !path.exists() {
            return Cache::default();
        }

        fs::read_to_string(path)
            .ok()
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or_default()
    }

    fn save(&self, cache: &Cache) {
        let path = self.cache_path();
        let _ = fs::create_dir_all(&self.cache_dir);
        let _ = fs::write(&path, serde_json::to_string_pretty(cache).unwrap_or_default());
    }

    pub fn get_directory_executables(&self, dir_path: &str) -> Option<Vec<String>> {
        let cache = self.load();
        let entry = cache.directories.get(dir_path)?;

        if self.is_expired(entry.timestamp) {
            return None;
        }

        let dir_mtime = fs::metadata(dir_path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())?;

        if entry.timestamp < dir_mtime {
            return None;
        }

        Some(entry.executables.clone())
    }

    pub fn get_directory_files(&self, dir_path: &str) -> Option<Vec<String>> {
        let cache = self.load();
        let entry = cache.directories.get(dir_path)?;

        if self.is_expired(entry.timestamp) {
            return None;
        }

        let dir_mtime = fs::metadata(dir_path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())?;

        if entry.timestamp < dir_mtime {
            return None;
        }

        Some(entry.all_files.clone())
    }

    pub fn set_directory_files(&self, dir_path: &str, executables: Vec<String>, all_files: Vec<String>) {
        let mut cache = self.load();
        cache.directories.insert(
            dir_path.to_string(),
            DirCacheEntry {
                executables,
                all_files,
                timestamp: Self::now(),
            },
        );
        self.save(&cache);
    }

    pub fn set_directory_executables(&self, dir_path: &str, executables: Vec<String>) {
        let mut cache = self.load();
        let existing = cache.directories.remove(dir_path);
        cache.directories.insert(
            dir_path.to_string(),
            DirCacheEntry {
                executables,
                all_files: existing.map(|e| e.all_files).unwrap_or_default(),
                timestamp: Self::now(),
            },
        );
        self.save(&cache);
    }

    pub fn get_history(&self, history_key: &str) -> Option<Vec<String>> {
        let cache = self.load();
        let entry = cache.history.get(history_key)?;

        if self.is_expired(entry.timestamp) {
            return None;
        }

        let history_path = Self::history_path_for_key(history_key)?;
        let file_mtime = fs::metadata(&history_path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())?;

        if entry.timestamp < file_mtime {
            return None;
        }

        Some(entry.commands.clone())
    }

    pub fn set_history(&self, history_key: &str, commands: Vec<String>) {
        let mut cache = self.load();
        cache.history.insert(
            history_key.to_string(),
            HistoryCacheEntry {
                commands,
                timestamp: Self::now(),
            },
        );
        self.save(&cache);
    }

    pub fn compute_history_key() -> Option<String> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let shell = std::env::var("SHELL").ok()?;
        let home = std::env::var("HOME").ok()?;

        let history_file = if shell.contains("zsh") {
            format!("{}/.zsh_history", home)
        } else if shell.contains("fish") {
            format!("{}/.local/share/fish/fish_history", home)
        } else {
            format!("{}/.bash_history", home)
        };

        let mut hasher = DefaultHasher::new();
        history_file.hash(&mut hasher);
        Some(format!("{:x}", hasher.finish()))
    }

    fn history_path_for_key(_key: &str) -> Option<PathBuf> {
        let shell = std::env::var("SHELL").ok()?;
        let home = std::env::var("HOME").ok()?;

        let history_file = if shell.contains("zsh") {
            format!("{}/.zsh_history", home)
        } else if shell.contains("fish") {
            format!("{}/.local/share/fish/fish_history", home)
        } else {
            format!("{}/.bash_history", home)
        };

        Some(PathBuf::from(history_file))
    }
}
