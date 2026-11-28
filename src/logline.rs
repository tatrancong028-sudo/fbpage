use serde::Serialize;

use crate::model::{comment_link, Event};
use crate::normalize::clip;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LogLine {
    pub ts: String,
    pub page_id: String,
    pub post_id: String,
    pub ad_id: Option<String>,
    pub comment_id: String,
    pub category: String,
    pub confidence: String,
    pub action: String,
    pub status: String,
    pub api_result: String,
    pub comment_link: String,
    pub assignee: String,
    pub editor: Option<String>,
    pub message: String,
    pub source: String,
    pub verb: String,
}

impl LogLine {
    pub fn from_event(
        event: &Event,
        category: &str,
        confidence: &str,
        action: &str,
        status: &str,
        api_result: &str,
        assignee: &str,
    ) -> Self {
        Self {
            ts: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            page_id: event.page_id.clone(),
            post_id: event.post_id.clone(),
            ad_id: event.ad_id.clone(),
            comment_id: event.comment_id.clone(),
            category: category.to_string(),
            confidence: confidence.to_string(),
            action: action.to_string(),
            status: status.to_string(),
            api_result: api_result.to_string(),
            comment_link: comment_link(&event.comment_id),
            assignee: assignee.to_string(),
            editor: event.editor.clone(),
            message: clip(&event.message, 4_000),
            source: event.source.as_str().to_string(),
            verb: event.verb.clone(),
        }
    }

    pub fn to_json_line(&self) -> Result<String, String> {
        let mut line = serde_json::to_string(self).map_err(|err| err.to_string())?;
        line.push('\n');
        Ok(line)
    }
}
