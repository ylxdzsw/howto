use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const TTL_SECS: u64 = 300;

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    directories: HashMap<String, DirCacheEntry>,
}

#[derive(Serialize, Deserialize)]
struct DirCacheEntry {
    executables: Vec<String>,
    all_files: Vec<String>,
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
}
