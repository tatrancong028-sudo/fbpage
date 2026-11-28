#![forbid(unsafe_code)]

mod app;
mod classify;
mod config;
mod graph;
mod keywords;
mod logline;
mod model;
mod normalize;
mod scan;
mod signature;
mod state;
mod webhook;

use std::io::Write;

pub use config::Config;

pub fn run() -> Result<(), String> {
    let config = Config::from_env();
    if config.dry_run {
        say("fbpage: dry-run. Khong goi Meta.");
    } else {
        say(&format!(
            "fbpage: goi Graph API {} de an comment (is_hidden=true). Khong xoa, khong tra loi.",
            config.graph_version
        ));
    }
    let graph = graph::GraphBackend::from_config(&config)?;
    let app = app::App::bootstrap(config, graph)?;
    app.serve_blocking()
}

pub(crate) fn say(message: &str) {
    let mut err = std::io::stderr();
    let _ = writeln!(err, "{message}");
    let _ = err.flush();
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::app::App;
    use crate::config::Config;
    use crate::graph::GraphBackend;
    use crate::keywords::KeywordRules;

    static N: AtomicU64 = AtomicU64::new(0);

    pub fn temp_dir() -> PathBuf {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("fbpage-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    pub fn test_config(dir: &Path) -> Config {
        let mut config = Config::from_map(&std::collections::HashMap::new());
        config.page_id = "111".into();
        config.verify_token = "verify-me".into();
        config.app_secret = "secret".into();
        config.assignee = "truc-page".into();
        config.log_path = dir.join("comments.jsonl");
        config.state_path = dir.join("state.json");
        config.keywords_path = dir.join("keywords.json");
        config.inline_webhook = true;
        config.dry_run = true;
        config
    }

    pub fn ensure_keywords(path: &Path) {
        if path.exists() {
            return;
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).unwrap();
            }
        }
        let rules = KeywordRules::from_json_str(include_str!("../keywords.json")).unwrap();
        let text = serde_json::to_string(&serde_json::json!({
            "spam": rules.spam,
            "insult": rules.insult,
            "complaint": rules.complaint,
            "competitor_names": rules.competitor_names,
            "competitor_attack": rules.competitor_attack,
            "price_comparison": rules.price_comparison,
            "off_topic": rules.off_topic,
        }))
        .unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn app_with(config: Config, graph: GraphBackend) -> (App, PathBuf) {
        ensure_keywords(&config.keywords_path);
        let log_path = config.log_path.clone();
        let app = App::bootstrap(config, graph).unwrap();
        (app, log_path)
    }

    pub fn read_logs(path: &Path) -> Vec<serde_json::Value> {
        match std::fs::read_to_string(path) {
            Ok(text) => text
                .lines()
                .filter(|line| !line.is_empty())
                .map(|line| serde_json::from_str(line).expect("jsonl"))
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}
