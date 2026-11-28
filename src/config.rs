use std::collections::HashMap;
use std::path::PathBuf;

pub const DEFAULT_GRAPH_VERSION: &str = "v26.0";

#[derive(Clone)]
pub struct Config {
    pub page_id: String,
    pub page_access_token: String,
    pub verify_token: String,
    pub app_secret: String,
    pub ad_account_ids: Vec<String>,
    pub graph_version: String,
    pub bind_addr: String,
    pub keywords_path: PathBuf,
    pub log_path: PathBuf,
    pub state_path: PathBuf,
    pub scan_interval_secs: u64,
    pub assignee: String,
    pub dry_run: bool,
    pub inline_webhook: bool,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("page_id", &self.page_id)
            .field("page_access_token", &redacted(&self.page_access_token))
            .field("verify_token", &redacted(&self.verify_token))
            .field("app_secret", &redacted(&self.app_secret))
            .field("ad_account_ids", &self.ad_account_ids)
            .field("graph_version", &self.graph_version)
            .field("bind_addr", &self.bind_addr)
            .field("dry_run", &self.dry_run)
            .finish()
    }
}

fn redacted(value: &str) -> &'static str {
    if value.is_empty() {
        ""
    } else {
        "[redacted]"
    }
}

impl Config {
    pub fn from_env() -> Self {
        let mut vars = HashMap::new();
        for key in [
            "PAGE_ID",
            "PAGE_ACCESS_TOKEN",
            "VERIFY_TOKEN",
            "APP_SECRET",
            "AD_ACCOUNT_IDS",
            "GRAPH_API_VERSION",
            "BIND_ADDR",
            "KEYWORDS_PATH",
            "LOG_PATH",
            "STATE_PATH",
            "SCAN_INTERVAL_SECS",
            "ASSIGNEE",
            "DRY_RUN",
        ] {
            if let Ok(value) = std::env::var(key) {
                vars.insert(key.to_string(), value);
            }
        }
        Self::from_map(&vars)
    }

    pub fn from_map(vars: &HashMap<String, String>) -> Self {
        let token = var(vars, "PAGE_ACCESS_TOKEN");
        let dry_flag = var(vars, "DRY_RUN");
        let dry_run = token.trim().is_empty() || is_truthy(&dry_flag);
        let graph_version = normalize_version(&var(vars, "GRAPH_API_VERSION"));
        Self {
            page_id: var(vars, "PAGE_ID"),
            page_access_token: token,
            verify_token: var(vars, "VERIFY_TOKEN"),
            app_secret: var(vars, "APP_SECRET"),
            ad_account_ids: parse_ad_accounts(&var(vars, "AD_ACCOUNT_IDS")),
            graph_version,
            bind_addr: {
                let addr = var(vars, "BIND_ADDR");
                if addr.is_empty() {
                    "0.0.0.0:8080".to_string()
                } else {
                    addr
                }
            },
            keywords_path: path_or(vars, "KEYWORDS_PATH", "keywords.json"),
            log_path: path_or(vars, "LOG_PATH", "logs/comments.jsonl"),
            state_path: path_or(vars, "STATE_PATH", "logs/state.json"),
            scan_interval_secs: parse_interval(vars.get("SCAN_INTERVAL_SECS").map(String::as_str)),
            assignee: var(vars, "ASSIGNEE"),
            dry_run,
            inline_webhook: false,
        }
    }

    pub fn uses_http(&self) -> bool {
        !self.dry_run
    }
}

fn var(vars: &HashMap<String, String>, key: &str) -> String {
    vars.get(key).cloned().unwrap_or_default()
}

fn path_or(vars: &HashMap<String, String>, key: &str, default: &str) -> PathBuf {
    let value = var(vars, key);
    if value.is_empty() {
        PathBuf::from(default)
    } else {
        PathBuf::from(value)
    }
}

fn is_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn parse_interval(value: Option<&str>) -> u64 {
    let Some(value) = value else {
        return 21_600;
    };
    if value.trim().is_empty() {
        return 21_600;
    }
    value.trim().parse::<u64>().unwrap_or(21_600).max(60)
}

pub fn parse_ad_accounts(raw: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part.starts_with("act_") {
            ids.push(part.to_string());
        }
    }
    ids
}

fn normalize_version(raw: &str) -> String {
    let raw = raw.trim();
    if is_graph_version(raw) {
        raw.to_string()
    } else {
        DEFAULT_GRAPH_VERSION.to_string()
    }
}

fn is_graph_version(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix('v') else {
        return false;
    };
    let mut parts = rest.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    let Some(minor) = parts.next() else {
        return false;
    };
    parts.next().is_none()
        && !major.is_empty()
        && !minor.is_empty()
        && major.chars().all(|ch| ch.is_ascii_digit())
        && minor.chars().all(|ch| ch.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_token_starts_dry_run() {
        let config = Config::from_map(&HashMap::new());
        assert!(config.dry_run);
        assert!(!config.uses_http());
        assert!(config.page_access_token.is_empty());
        assert_eq!(config.graph_version, DEFAULT_GRAPH_VERSION);
        assert!(config.ad_account_ids.is_empty());
        assert_eq!(config.scan_interval_secs, 21_600);
    }

    #[test]
    fn token_with_dry_run_flag_does_not_call_meta() {
        let mut vars = HashMap::new();
        vars.insert("PAGE_ACCESS_TOKEN".into(), "EAAB-test".into());
        vars.insert("DRY_RUN".into(), "1".into());
        vars.insert("PAGE_ID".into(), "111".into());
        let config = Config::from_map(&vars);
        assert!(config.dry_run);
        assert!(!config.uses_http());
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("EAAB-test"));
        assert!(rendered.contains("[redacted]"));
    }

    #[test]
    fn token_without_dry_run_uses_http() {
        let mut vars = HashMap::new();
        vars.insert("PAGE_ACCESS_TOKEN".into(), "EAAB-test".into());
        vars.insert("PAGE_ID".into(), "111".into());
        let config = Config::from_map(&vars);
        assert!(!config.dry_run);
        assert!(config.uses_http());
    }

    #[test]
    fn ad_accounts_keep_only_act_ids() {
        assert_eq!(
            parse_ad_accounts(" act_1, 222, act_3 ,"),
            vec!["act_1".to_string(), "act_3".to_string()]
        );
        assert!(parse_ad_accounts("").is_empty());
    }

    #[test]
    fn bad_version_falls_back_and_interval_is_clamped() {
        let mut vars = HashMap::new();
        vars.insert("GRAPH_API_VERSION".into(), "latest".into());
        vars.insert("SCAN_INTERVAL_SECS".into(), "5".into());
        let config = Config::from_map(&vars);
        assert_eq!(config.graph_version, "v26.0");
        assert_eq!(config.scan_interval_secs, 60);
    }
}
