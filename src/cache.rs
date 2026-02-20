use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::llm::CommandsResponse;

const TTL_SECS: u64 = 300;
const QUERY_CACHE_SIZE: usize = 50;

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

#[derive(Serialize, Deserialize, Clone)]
struct QueryCacheEntry {
    query: String,
    is_yolo_mode: bool,
    response: CommandsResponse,
}

#[derive(Serialize, Deserialize, Default)]
struct QueryCache {
    entries: Vec<QueryCacheEntry>,
}

pub struct QueryCacheManager {
    cache_dir: PathBuf,
}

impl QueryCacheManager {
    pub fn new() -> Self {
        let cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from(".cache"))
            .join("howto");

        Self { cache_dir }
    }

    fn cache_path(&self) -> PathBuf {
        self.cache_dir.join("query_cache.json")
    }

    fn load(&self) -> QueryCache {
        let path = self.cache_path();
        if !path.exists() {
            return QueryCache::default();
        }

        fs::read_to_string(path)
            .ok()
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or_default()
    }

    fn save(&self, cache: &QueryCache) {
        let path = self.cache_path();
        let _ = fs::create_dir_all(&self.cache_dir);
        let _ = fs::write(&path, serde_json::to_string(cache).unwrap_or_default());
    }

    fn make_key(query: &str, is_yolo_mode: bool) -> (String, bool) {
        (query.to_string(), is_yolo_mode)
    }

    pub fn get(&self, query: &str, is_yolo_mode: bool) -> Option<CommandsResponse> {
        let mut cache = self.load();
        let key = Self::make_key(query, is_yolo_mode);

        let pos = cache
            .entries
            .iter()
            .position(|e| e.query == key.0 && e.is_yolo_mode == key.1)?;

        let entry = cache.entries.remove(pos);
        cache.entries.insert(0, entry.clone());
        self.save(&cache);

        Some(entry.response)
    }

    pub fn set(&self, query: &str, is_yolo_mode: bool, response: CommandsResponse) {
        let mut cache = self.load();
        let key = Self::make_key(query, is_yolo_mode);

        if let Some(pos) = cache
            .entries
            .iter()
            .position(|e| e.query == key.0 && e.is_yolo_mode == key.1)
        {
            cache.entries.remove(pos);
        }

        cache.entries.insert(
            0,
            QueryCacheEntry {
                query: key.0,
                is_yolo_mode: key.1,
                response,
            },
        );

        if cache.entries.len() > QUERY_CACHE_SIZE {
            cache.entries.truncate(QUERY_CACHE_SIZE);
        }

        self.save(&cache);
    }
}
