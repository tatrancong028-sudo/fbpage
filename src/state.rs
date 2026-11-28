use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentMemory {
    pub disposition: String,
    pub message: String,
    pub verb: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Persisted {
    pub scan_cursor: i64,
    #[serde(default)]
    pub comments: BTreeMap<String, CommentMemory>,
    #[serde(default)]
    pub unreadable_posts: BTreeSet<String>,
    #[serde(default)]
    pub unreadable_acts: BTreeSet<String>,
    #[serde(default)]
    pub story_ads: BTreeMap<String, String>,
    #[serde(default)]
    pub logged_once: BTreeSet<String>,
}

impl Persisted {
    pub fn fresh() -> Self {
        Self {
            scan_cursor: unix_now(),
            comments: BTreeMap::new(),
            unreadable_posts: BTreeSet::new(),
            unreadable_acts: BTreeSet::new(),
            story_ads: BTreeMap::new(),
            logged_once: BTreeSet::new(),
        }
    }
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn load(path: &Path) -> Result<Persisted, String> {
    if !path.exists() {
        let fresh = Persisted::fresh();
        save(path, &fresh)?;
        return Ok(fresh);
    }
    let text = std::fs::read_to_string(path).map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| format!("state hong: {err}"))
}

pub fn save(path: &Path, state: &Persisted) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    let text = serde_json::to_string_pretty(state).map_err(|err| err.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|err| err.to_string())?;
    std::fs::rename(&tmp, path).map_err(|err| err.to_string())?;
    Ok(())
}
