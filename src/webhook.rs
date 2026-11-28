use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use serde_json::Value;

use crate::app::App;
use crate::model::{Event, Source};
use crate::signature::signatures_match;

#[derive(Debug, Deserialize)]
pub struct WebhookBody {
    #[serde(default)]
    pub object: String,
    #[serde(default)]
    pub entry: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub changes: Vec<Change>,
}

#[derive(Debug, Deserialize)]
pub struct Change {
    #[serde(default)]
    pub field: String,
    #[serde(default)]
    pub value: Value,
}

pub fn router(app: App) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/webhook", get(verify).post(receive))
        .with_state(app)
}

async fn health() -> &'static str {
    "ok"
}

async fn verify(State(app): State<App>, request: Request) -> Response {
    let params = parse_query(request.uri().query().unwrap_or(""));
    let mode = params.get("hub.mode").map(String::as_str);
    let token = params.get("hub.verify_token").map(String::as_str);
    let challenge = params.get("hub.challenge").cloned();
    if mode == Some("subscribe")
        && !app.config().verify_token.is_empty()
        && token == Some(app.config().verify_token.as_str())
        && challenge.is_some()
    {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            challenge.unwrap_or_default(),
        )
            .into_response();
    }
    StatusCode::FORBIDDEN.into_response()
}

async fn receive(State(app): State<App>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let header = headers
        .get("x-hub-signature-256")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !signatures_match(&app.config().app_secret, &body, header) {
        return StatusCode::FORBIDDEN;
    }
    let Ok(payload) = serde_json::from_slice::<WebhookBody>(&body) else {
        return StatusCode::OK;
    };
    if app.config().inline_webhook {
        app.handle_webhook(payload).await;
    } else {
        let app = app.clone();
        tokio::spawn(async move {
            app.handle_webhook(payload).await;
        });
    }
    StatusCode::OK
}

impl App {
    pub async fn handle_webhook(&self, body: WebhookBody) {
        if !body.object.is_empty() && body.object != "page" {
            return;
        }
        for entry in body.entry {
            let page_id = if self.config().page_id.is_empty() {
                entry.id
            } else {
                self.config().page_id.clone()
            };
            for change in entry.changes {
                let event = event_from_change(&page_id, &change);
                let _ = self.process_event(event).await;
            }
        }
    }
}

fn event_from_change(page_id: &str, change: &Change) -> Event {
    let value = &change.value;
    let mut message = json_str(value, "message");
    if message.is_empty() {
        message = json_str(value, "review_text");
    }
    let mut comment_id = json_str(value, "comment_id");
    if comment_id.is_empty() {
        comment_id = json_str(value, "review_id");
    }
    let mut verb = json_str(value, "verb");
    if verb.is_empty() {
        verb = "add".into();
    }
    let editor = if verb == "edited" {
        value
            .pointer("/from/name")
            .and_then(|item| item.as_str())
            .map(str::to_string)
    } else {
        None
    };
    Event {
        source: Source::Webhook,
        field: change.field.clone(),
        item: json_str(value, "item"),
        verb,
        page_id: page_id.to_string(),
        post_id: json_str(value, "post_id"),
        comment_id,
        ad_id: None,
        message,
        editor,
        created_time: json_i64(value, "created_time"),
    }
}

fn json_str(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn json_i64(value: &Value, key: &str) -> i64 {
    match value.get(key) {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

pub fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let key = decode(parts.next().unwrap_or(""));
        let value = decode(parts.next().unwrap_or(""));
        if !key.is_empty() {
            map.insert(key, value);
        }
    }
    map
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        if bytes[index] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[index]);
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;
    use crate::graph::GraphBackend;
    use crate::signature::sign;
    use crate::testutil::{app_with, read_logs, temp_dir, test_config};

    #[test]
    fn query_keeps_dotted_hub_fields() {
        let params = parse_query("hub.mode=subscribe&hub.verify_token=a%2Fb&hub.challenge=42");
        assert_eq!(
            params.get("hub.mode").map(String::as_str),
            Some("subscribe")
        );
        assert_eq!(
            params.get("hub.verify_token").map(String::as_str),
            Some("a/b")
        );
        assert_eq!(params.get("hub.challenge").map(String::as_str), Some("42"));
    }

    #[tokio::test]
    async fn challenge_and_signature() {
        let dir = temp_dir();
        let config = test_config(&dir);
        let (app, log_path) = app_with(config, GraphBackend::DryRun);
        let ok = router(app.clone())
            .oneshot(
                Request::builder()
                    .uri("/webhook?hub.mode=subscribe&hub.verify_token=verify-me&hub.challenge=999")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let bytes = ok.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(bytes.as_ref(), b"999");

        let forbidden = router(app.clone())
            .oneshot(
                Request::builder()
                    .uri("/webhook?hub.mode=subscribe&hub.verify_token=nope&hub.challenge=999")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

        let payload = r#"{"object":"page","entry":[{"id":"111","changes":[{"field":"feed","value":{"item":"comment","verb":"add","comment_id":"c9","post_id":"111_1","message":"hàng lỗi"}}]}]}"#.as_bytes();
        let signed = router(app.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/webhook")
                    .header("content-type", "application/json")
                    .header("x-hub-signature-256", sign("secret", payload))
                    .body(Body::from(payload.to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(signed.status(), StatusCode::OK);
        let logs = read_logs(&log_path);
        assert_eq!(logs[0]["category"], "complaint");
        assert_eq!(logs[0]["status"], "hidden");
        assert_eq!(logs[0]["api_result"], "dry_run");

        let rejected = router(app)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/webhook")
                    .header("x-hub-signature-256", "sha256=deadbeef")
                    .body(Body::from(payload.to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::FORBIDDEN);
        assert_eq!(read_logs(&log_path).len(), 1);
    }

    #[tokio::test]
    async fn instagram_object_is_ignored() {
        let dir = temp_dir();
        let config = test_config(&dir);
        let (app, log_path) = app_with(config, GraphBackend::DryRun);
        app.handle_webhook(
            serde_json::from_str(r#"{"object":"instagram","entry":[{"id":"1","changes":[{"field":"feed","value":{"item":"comment","verb":"add","comment_id":"c","post_id":"1_2","message":"stupid"}}]}]}"#).unwrap(),
        )
        .await;
        assert!(read_logs(&log_path).is_empty());
    }
}
