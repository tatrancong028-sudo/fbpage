use std::time::Duration;

use serde_json::Value;

use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphMethod {
    Get,
    Post,
}

impl GraphMethod {
    #[cfg(test)]
    pub fn as_str(self) -> &'static str {
        match self {
            GraphMethod::Get => "GET",
            GraphMethod::Post => "POST",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCall {
    pub method: GraphMethod,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub form: Vec<(String, String)>,
}

impl PlannedCall {
    #[cfg(test)]
    pub fn method_name(&self) -> &'static str {
        self.method.as_str()
    }
}

#[derive(Debug, Clone)]
pub struct PostRef {
    pub id: String,
    pub from_id: Option<String>,
    #[allow(dead_code)]
    pub created_time: i64,
}

#[derive(Debug, Clone)]
pub struct RawComment {
    pub id: String,
    pub message: String,
    pub created_time: i64,
    #[allow(dead_code)]
    pub from_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AdStory {
    pub ad_id: String,
    pub story_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum GraphError {
    RateLimited { code: i64, message: String },
    TokenDead { message: String },
    Permission { code: i64, message: String },
    Other { code: Option<i64>, message: String },
    Transport(String),
}

impl GraphError {
    pub fn is_rate_limited(&self) -> bool {
        matches!(self, GraphError::RateLimited { .. })
    }

    pub fn is_token_dead(&self) -> bool {
        matches!(self, GraphError::TokenDead { .. })
    }

    pub fn is_permission(&self) -> bool {
        matches!(self, GraphError::Permission { .. })
    }

    pub fn redact(self, token: &str) -> Self {
        if token.is_empty() {
            return self;
        }
        match self {
            GraphError::RateLimited { code, message } => GraphError::RateLimited {
                code,
                message: redact_token(&message, token),
            },
            GraphError::TokenDead { message } => GraphError::TokenDead {
                message: redact_token(&message, token),
            },
            GraphError::Permission { code, message } => GraphError::Permission {
                code,
                message: redact_token(&message, token),
            },
            GraphError::Other { code, message } => GraphError::Other {
                code,
                message: redact_token(&message, token),
            },
            GraphError::Transport(message) => GraphError::Transport(redact_token(&message, token)),
        }
    }
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphError::RateLimited { code, message } => {
                write!(f, "rate limit {code}: {message}")
            }
            GraphError::TokenDead { message } => write!(f, "token 190: {message}"),
            GraphError::Permission { code, message } => write!(f, "permission {code}: {message}"),
            GraphError::Other { code, message } => write!(f, "graph {code:?}: {message}"),
            GraphError::Transport(message) => write!(f, "transport: {message}"),
        }
    }
}

pub fn redact_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, "REDACTED")
    }
}

pub fn classify_http_error(status: u16, body: &str) -> GraphError {
    if status == 429 {
        return GraphError::RateLimited {
            code: 429,
            message: trim_msg(body),
        };
    }
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(err) = value.get("error") {
            let code = err.get("code").and_then(|item| item.as_i64()).unwrap_or(0);
            let message = err
                .get("message")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_string();
            if code == 190 {
                return GraphError::TokenDead { message };
            }
            if matches!(code, 4 | 17 | 32 | 613 | 80000 | 80003 | 80004) {
                return GraphError::RateLimited { code, message };
            }
            if matches!(code, 10 | 200 | 294 | 803) {
                return GraphError::Permission { code, message };
            }
            return GraphError::Other {
                code: Some(code),
                message,
            };
        }
    }
    GraphError::Other {
        code: Some(i64::from(status)),
        message: trim_msg(body),
    }
}

fn trim_msg(body: &str) -> String {
    let mut out = String::new();
    for (index, ch) in body.chars().enumerate() {
        if index >= 300 {
            break;
        }
        out.push(ch);
    }
    out
}

pub fn feed_call(version: &str, page_id: &str, since: i64) -> PlannedCall {
    PlannedCall {
        method: GraphMethod::Get,
        path: format!("/{version}/{page_id}/feed"),
        query: vec![
            ("fields".into(), "id,from,updated_time".into()),
            ("since".into(), since.to_string()),
            ("limit".into(), "25".into()),
            ("date_format".into(), "U".into()),
        ],
        form: Vec::new(),
    }
}

pub fn comments_call(version: &str, post_id: &str, since: i64) -> PlannedCall {
    PlannedCall {
        method: GraphMethod::Get,
        path: format!("/{version}/{post_id}/comments"),
        query: vec![
            ("filter".into(), "stream".into()),
            (
                "fields".into(),
                "id,message,created_time,from,parent".into(),
            ),
            ("since".into(), since.to_string()),
            ("limit".into(), "100".into()),
            ("date_format".into(), "U".into()),
        ],
        form: Vec::new(),
    }
}

pub fn ads_call(version: &str, act_id: &str) -> PlannedCall {
    PlannedCall {
        method: GraphMethod::Get,
        path: format!("/{version}/{act_id}/ads"),
        query: vec![
            (
                "fields".into(),
                "id,creative{effective_object_story_id}".into(),
            ),
            ("effective_status".into(), "[\"ACTIVE\"]".into()),
            ("limit".into(), "50".into()),
        ],
        form: Vec::new(),
    }
}

pub fn hide_call(version: &str, comment_id: &str) -> PlannedCall {
    PlannedCall {
        method: GraphMethod::Post,
        path: format!("/{version}/{comment_id}"),
        query: Vec::new(),
        form: vec![("is_hidden".into(), "true".into())],
    }
}

#[cfg(test)]
fn query_value<'a>(call: &'a PlannedCall, key: &str) -> Option<&'a str> {
    call.query
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

pub enum GraphBackend {
    DryRun,
    Http(HttpGraph),
    #[cfg(test)]
    Fake(std::sync::Arc<FakeGraph>),
}

impl GraphBackend {
    pub fn from_config(config: &Config) -> Result<Self, String> {
        if config.dry_run {
            Ok(GraphBackend::DryRun)
        } else {
            Ok(GraphBackend::Http(HttpGraph::new(config)?))
        }
    }

    #[cfg(test)]
    pub fn kind(&self) -> &'static str {
        match self {
            GraphBackend::DryRun => "dry_run",
            GraphBackend::Http(_) => "http",
            #[cfg(test)]
            GraphBackend::Fake(_) => "fake",
        }
    }

    pub async fn page_posts(
        &self,
        page_id: &str,
        since: i64,
        version: &str,
    ) -> Result<Vec<PostRef>, GraphError> {
        let _ = (page_id, since, version);
        match self {
            GraphBackend::DryRun => Ok(Vec::new()),
            GraphBackend::Http(http) => http.page_posts(page_id, since).await,
            #[cfg(test)]
            GraphBackend::Fake(fake) => fake.page_posts(),
        }
    }

    pub async fn comments(
        &self,
        post_id: &str,
        since: i64,
        version: &str,
    ) -> Result<Vec<RawComment>, GraphError> {
        let _ = (since, version);
        match self {
            GraphBackend::DryRun => Ok(Vec::new()),
            GraphBackend::Http(http) => http.comments(post_id, since).await,
            #[cfg(test)]
            GraphBackend::Fake(fake) => fake.comments(post_id),
        }
    }

    pub async fn active_ads(
        &self,
        act_id: &str,
        version: &str,
    ) -> Result<Vec<AdStory>, GraphError> {
        let _ = version;
        match self {
            GraphBackend::DryRun => Ok(Vec::new()),
            GraphBackend::Http(http) => http.active_ads(act_id).await,
            #[cfg(test)]
            GraphBackend::Fake(fake) => fake.active_ads(act_id),
        }
    }

    pub async fn hide_comment(&self, comment_id: &str, version: &str) -> Result<(), GraphError> {
        let _ = version;
        match self {
            GraphBackend::DryRun => Ok(()),
            GraphBackend::Http(http) => http.hide_comment(comment_id).await,
            #[cfg(test)]
            GraphBackend::Fake(fake) => fake.hide_comment(comment_id),
        }
    }
}

pub struct HttpGraph {
    client: reqwest::Client,
    token: String,
    version: String,
}

impl HttpGraph {
    pub fn new(config: &Config) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("fbpage-comment-robot/0.1")
            .build()
            .map_err(|err| err.to_string())?;
        Ok(Self {
            client,
            token: config.page_access_token.clone(),
            version: config.graph_version.clone(),
        })
    }

    async fn page_posts(&self, page_id: &str, since: i64) -> Result<Vec<PostRef>, GraphError> {
        let call = feed_call(&self.version, page_id, since);
        let rows = self.list(call).await?;
        Ok(rows.iter().filter_map(parse_post).collect())
    }

    async fn comments(&self, post_id: &str, since: i64) -> Result<Vec<RawComment>, GraphError> {
        let call = comments_call(&self.version, post_id, since);
        let rows = self.list(call).await?;
        Ok(rows.iter().filter_map(parse_comment).collect())
    }

    async fn active_ads(&self, act_id: &str) -> Result<Vec<AdStory>, GraphError> {
        let call = ads_call(&self.version, act_id);
        let rows = self.list(call).await?;
        Ok(rows.iter().filter_map(parse_ad).collect())
    }

    async fn hide_comment(&self, comment_id: &str) -> Result<(), GraphError> {
        let call = hide_call(&self.version, comment_id);
        let _body = self.execute(call).await?;
        Ok(())
    }

    async fn list(&self, call: PlannedCall) -> Result<Vec<Value>, GraphError> {
        let mut call = call;
        let mut rows = Vec::new();
        for _ in 0..3 {
            let body = self.execute(call.clone()).await?;
            let parsed: Value = serde_json::from_str(&body).map_err(|err| GraphError::Other {
                code: None,
                message: err.to_string(),
            })?;
            if let Some(data) = parsed.get("data").and_then(|item| item.as_array()) {
                rows.extend(data.clone());
            }
            let after = parsed
                .get("paging")
                .and_then(|paging| paging.get("next"))
                .and_then(|next| next.as_str())
                .filter(|next| !next.is_empty())
                .and_then(|_| {
                    parsed
                        .get("paging")
                        .and_then(|paging| paging.get("cursors"))
                        .and_then(|cursors| cursors.get("after"))
                        .and_then(|after| after.as_str())
                        .map(str::to_string)
                });
            let Some(after) = after.filter(|value| !value.is_empty()) else {
                break;
            };
            call.query.retain(|(key, _)| key != "after");
            call.query.push(("after".into(), after));
        }
        Ok(rows)
    }

    async fn execute(&self, call: PlannedCall) -> Result<String, GraphError> {
        let url = format!("https://graph.facebook.com{}", call.path);
        let mut query = call.query.clone();
        query.push(("access_token".into(), self.token.clone()));
        let query_pairs = as_pairs(&query);
        let form_pairs = as_pairs(&call.form);
        let builder = match call.method {
            GraphMethod::Get => self.client.get(url).query(&query_pairs),
            GraphMethod::Post => self.client.post(url).query(&query_pairs).form(&form_pairs),
        };
        let response = builder
            .send()
            .await
            .map_err(|err| GraphError::Transport(redact_token(&err.to_string(), &self.token)))?;
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .map_err(|err| GraphError::Transport(redact_token(&err.to_string(), &self.token)))?;
        if !(200..300).contains(&status)
            || serde_json::from_str::<Value>(&body)
                .ok()
                .is_some_and(|value| value.get("error").is_some())
        {
            return Err(classify_http_error(status, &body).redact(&self.token));
        }
        Ok(body)
    }
}

fn parse_post(value: &Value) -> Option<PostRef> {
    Some(PostRef {
        id: value.get("id")?.as_str()?.to_string(),
        from_id: value
            .pointer("/from/id")
            .and_then(|item| item.as_str())
            .map(str::to_string),
        created_time: json_i64(value, "updated_time").max(json_i64(value, "created_time")),
    })
}

fn parse_comment(value: &Value) -> Option<RawComment> {
    Some(RawComment {
        id: value.get("id")?.as_str()?.to_string(),
        message: value
            .get("message")
            .and_then(|item| item.as_str())
            .unwrap_or("")
            .to_string(),
        created_time: json_i64(value, "created_time"),
        from_name: value
            .pointer("/from/name")
            .and_then(|item| item.as_str())
            .map(str::to_string),
    })
}

fn parse_ad(value: &Value) -> Option<AdStory> {
    let ad_id = value.get("id")?.as_str()?.to_string();
    let story_id = value
        .pointer("/creative/effective_object_story_id")
        .and_then(|item| item.as_str())
        .map(str::to_string);
    Some(AdStory { ad_id, story_id })
}

fn as_pairs(items: &[(String, String)]) -> Vec<(&str, &str)> {
    items
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect()
}

fn json_i64(value: &Value, key: &str) -> i64 {
    match value.get(key) {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
pub struct FakeGraph {
    pub posts: std::sync::Mutex<Result<Vec<PostRef>, GraphError>>,
    pub comments:
        std::sync::Mutex<std::collections::HashMap<String, Result<Vec<RawComment>, GraphError>>>,
    pub ads: std::sync::Mutex<std::collections::HashMap<String, Result<Vec<AdStory>, GraphError>>>,
    pub hides: std::sync::Mutex<Vec<String>>,
    pub hide_error: std::sync::Mutex<Option<GraphError>>,
    pub comment_fetches: std::sync::Mutex<Vec<String>>,
    pub ad_fetches: std::sync::Mutex<Vec<String>>,
    pub post_fetches: std::sync::Mutex<u32>,
}

#[cfg(test)]
impl FakeGraph {
    pub fn new() -> Self {
        Self {
            posts: std::sync::Mutex::new(Ok(Vec::new())),
            comments: std::sync::Mutex::new(std::collections::HashMap::new()),
            ads: std::sync::Mutex::new(std::collections::HashMap::new()),
            hides: std::sync::Mutex::new(Vec::new()),
            hide_error: std::sync::Mutex::new(None),
            comment_fetches: std::sync::Mutex::new(Vec::new()),
            ad_fetches: std::sync::Mutex::new(Vec::new()),
            post_fetches: std::sync::Mutex::new(0),
        }
    }

    fn page_posts(&self) -> Result<Vec<PostRef>, GraphError> {
        *self.post_fetches.lock().expect("posts") += 1;
        clone_result(&self.posts.lock().expect("posts"))
    }

    fn comments(&self, post_id: &str) -> Result<Vec<RawComment>, GraphError> {
        self.comment_fetches
            .lock()
            .expect("fetches")
            .push(post_id.to_string());
        let map = self.comments.lock().expect("comments");
        match map.get(post_id) {
            Some(result) => clone_result_comments(result),
            None => Ok(Vec::new()),
        }
    }

    fn active_ads(&self, act_id: &str) -> Result<Vec<AdStory>, GraphError> {
        self.ad_fetches
            .lock()
            .expect("ads")
            .push(act_id.to_string());
        let map = self.ads.lock().expect("ads");
        match map.get(act_id) {
            Some(result) => clone_result_ads(result),
            None => Ok(Vec::new()),
        }
    }

    fn hide_comment(&self, comment_id: &str) -> Result<(), GraphError> {
        if let Some(error) = self.hide_error.lock().expect("hide").clone() {
            return Err(error);
        }
        self.hides
            .lock()
            .expect("hides")
            .push(comment_id.to_string());
        Ok(())
    }
}

#[cfg(test)]
fn clone_result(result: &Result<Vec<PostRef>, GraphError>) -> Result<Vec<PostRef>, GraphError> {
    match result {
        Ok(rows) => Ok(rows.clone()),
        Err(err) => Err(err.clone()),
    }
}

#[cfg(test)]
fn clone_result_comments(
    result: &Result<Vec<RawComment>, GraphError>,
) -> Result<Vec<RawComment>, GraphError> {
    match result {
        Ok(rows) => Ok(rows.clone()),
        Err(err) => Err(err.clone()),
    }
}

#[cfg(test)]
fn clone_result_ads(result: &Result<Vec<AdStory>, GraphError>) -> Result<Vec<AdStory>, GraphError> {
    match result {
        Ok(rows) => Ok(rows.clone()),
        Err(err) => Err(err.clone()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn hide_is_a_post_that_sets_is_hidden() {
        let call = hide_call("v26.0", "111_222");
        assert_eq!(call.method_name(), "POST");
        assert_eq!(call.path, "/v26.0/111_222");
        assert!(call
            .form
            .iter()
            .any(|(key, value)| key == "is_hidden" && value == "true"));
        assert!(call.query.iter().all(|(key, _)| key != "access_token"));
        assert!(!call.path.ends_with("/comments"));
        assert_ne!(call.method_name(), "DELETE");
    }

    #[test]
    fn reads_use_the_new_window_and_stream_filter() {
        let comments = comments_call("v26.0", "111_9", 50);
        assert_eq!(comments.method_name(), "GET");
        assert_eq!(query_value(&comments, "filter"), Some("stream"));
        assert_eq!(query_value(&comments, "since"), Some("50"));
        let feed = feed_call("v26.0", "111", 50);
        assert!(feed.path.ends_with("/feed"));
        assert_eq!(query_value(&feed, "since"), Some("50"));
        let ads = ads_call("v26.0", "act_1");
        assert!(query_value(&ads, "fields")
            .unwrap()
            .contains("effective_object_story_id"));
    }

    #[test]
    fn classifies_meta_errors_and_redacts_tokens() {
        let token = classify_http_error(400, r#"{"error":{"message":"bad","code":190}}"#);
        assert!(token.is_token_dead());
        let limited = classify_http_error(400, r#"{"error":{"message":"limit","code":4}}"#);
        assert!(limited.is_rate_limited());
        let permission = classify_http_error(403, r#"{"error":{"message":"no","code":10}}"#);
        assert!(permission.is_permission());
        assert!(classify_http_error(429, "slow").is_rate_limited());
        let leaked = GraphError::Transport("token EAAB-secret failed".into()).redact("EAAB-secret");
        assert!(!leaked.to_string().contains("EAAB-secret"));
        assert!(leaked.to_string().contains("REDACTED"));
    }

    #[test]
    fn dry_run_backend_is_selected_without_building_a_client_call() {
        let config = Config::from_map(&HashMap::new());
        let backend = GraphBackend::from_config(&config).unwrap();
        assert_eq!(backend.kind(), "dry_run");
    }
}
