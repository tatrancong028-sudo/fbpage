#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Webhook,
    Scan,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Webhook => "webhook",
            Source::Scan => "scan",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Event {
    pub source: Source,
    pub field: String,
    pub item: String,
    pub verb: String,
    pub page_id: String,
    pub post_id: String,
    pub comment_id: String,
    pub ad_id: Option<String>,
    pub message: String,
    pub editor: Option<String>,
    #[allow(dead_code)]
    pub created_time: i64,
}

pub const SPAM: &str = "spam";
pub const INSULT: &str = "insult";
pub const COMPLAINT: &str = "complaint";
pub const COMPETITOR_ATTACK: &str = "competitor_attack";
pub const PRICE_COMPARISON: &str = "price_comparison";
pub const OFF_TOPIC: &str = "off_topic";
pub const COMPETITOR_UNCLEAR: &str = "competitor_unclear";
pub const OTHER_LANGUAGE: &str = "other_language";
pub const UNMATCHED: &str = "unmatched";
pub const UNCERTAIN: &str = "uncertain";
pub const MENTION: &str = "mention";
pub const RATING: &str = "rating";
pub const LIFECYCLE: &str = "lifecycle";
pub const OUT_OF_SCOPE: &str = "out_of_scope";
pub const UNREADABLE: &str = "unreadable";
pub const TOKEN: &str = "token";

pub const SURE: &str = "sure";
pub const UNSURE: &str = "unsure";

pub const HIDDEN: &str = "hidden";
pub const WAITING: &str = "waiting";
pub const UNCHECKED: &str = "unchecked";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    pub category: &'static str,
    pub confidence: &'static str,
    pub hide: bool,
}

pub fn owned_by_page(post_id: &str, page_id: &str) -> bool {
    if page_id.is_empty() || post_id.is_empty() {
        return true;
    }
    post_id == page_id || post_id.starts_with(&format!("{page_id}_"))
}

pub fn comment_link(comment_id: &str) -> String {
    if comment_id.is_empty() {
        String::new()
    } else {
        format!("https://www.facebook.com/{comment_id}")
    }
}

pub fn is_lifecycle(verb: &str) -> bool {
    matches!(verb, "remove" | "hide" | "unhide")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ownership_uses_the_page_prefix() {
        assert!(owned_by_page("111_999", "111"));
        assert!(!owned_by_page("222_999", "111"));
        assert!(owned_by_page("", "111"));
    }
}
