use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::classify::classify;
use crate::config::Config;
use crate::graph::{GraphBackend, GraphError};
use crate::keywords::KeywordRules;
use crate::logline::LogLine;
use crate::model::{
    is_lifecycle, owned_by_page, Class, Event, Source, HIDDEN, LIFECYCLE, MENTION, OUT_OF_SCOPE,
    RATING, SURE, TOKEN, UNCHECKED, UNREADABLE, UNSURE, WAITING,
};
use crate::normalize::clip;
use crate::state::{self, CommentMemory, Persisted};

pub struct App {
    inner: Arc<Inner>,
}

struct Inner {
    config: Config,
    keywords: KeywordRules,
    state: Mutex<Persisted>,
    log: Mutex<File>,
    graph: GraphBackend,
    paused: AtomicBool,
    feed_blocked: AtomicBool,
    next_wait_secs: AtomicU64,
}

impl Clone for App {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

pub enum Step {
    Continue,
    Stop(GraphError),
}

struct HideOutcome {
    status: &'static str,
    api_result: &'static str,
    stop: Option<GraphError>,
}

enum Claim {
    Skip,
    KeepHidden,
    Hide,
    Write {
        action: &'static str,
        status: &'static str,
        api_result: &'static str,
        category: &'static str,
        confidence: &'static str,
    },
}

impl App {
    pub fn bootstrap(config: Config, graph: GraphBackend) -> Result<Self, String> {
        if !config.dry_run && config.page_id.trim().is_empty() {
            return Err("thieu PAGE_ID".into());
        }
        let keywords = KeywordRules::load_path(&config.keywords_path)?;
        let log = open_log(&config.log_path)?;
        let persisted = state::load(&config.state_path)?;
        let wait = config.scan_interval_secs;
        Ok(Self {
            inner: Arc::new(Inner {
                config,
                keywords,
                state: Mutex::new(persisted),
                log: Mutex::new(log),
                graph,
                paused: AtomicBool::new(false),
                feed_blocked: AtomicBool::new(false),
                next_wait_secs: AtomicU64::new(wait),
            }),
        })
    }

    pub fn config(&self) -> &Config {
        &self.inner.config
    }

    pub fn serve_blocking(self) -> Result<(), String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|err| err.to_string())?;
        runtime.block_on(self.serve())
    }

    pub async fn serve(self) -> Result<(), String> {
        let addr = self.config().bind_addr.clone();
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|err| format!("cong {addr}: {err}"))?;
        let local = listener.local_addr().map_err(|err| err.to_string())?;
        crate::say(&format!("fbpage: nghe {local}"));
        let scanner = self.clone();
        tokio::spawn(async move {
            crate::scan::scan_loop(scanner).await;
        });
        axum::serve(listener, crate::webhook::router(self))
            .await
            .map_err(|err| err.to_string())
    }

    pub fn cursor(&self) -> i64 {
        self.read_state(|state| state.scan_cursor)
    }

    #[cfg(test)]
    pub fn disposition(&self, comment_id: &str) -> Option<String> {
        self.read_state(|state| {
            state
                .comments
                .get(comment_id)
                .map(|memory| memory.disposition.clone())
        })
    }

    pub fn wait_secs(&self) -> u64 {
        self.inner.next_wait_secs.load(Ordering::Relaxed)
    }

    pub fn is_paused(&self) -> bool {
        self.inner.paused.load(Ordering::Relaxed)
    }

    pub fn feed_blocked(&self) -> bool {
        self.inner.feed_blocked.load(Ordering::Relaxed)
    }

    pub(crate) fn graph(&self) -> &GraphBackend {
        &self.inner.graph
    }

    pub(crate) fn note_rate_limit(&self) {
        let base = self.inner.config.scan_interval_secs;
        let current = self.inner.next_wait_secs.load(Ordering::Relaxed);
        let next = crate::scan::next_wait_secs(current, base, true);
        self.inner.next_wait_secs.store(next, Ordering::Relaxed);
    }

    pub(crate) fn note_scan_ok(&self) {
        self.inner
            .next_wait_secs
            .store(self.inner.config.scan_interval_secs, Ordering::Relaxed);
    }

    pub(crate) fn pause_for_token(&self) {
        let already = self.inner.paused.swap(true, Ordering::Relaxed);
        if !already {
            self.log_system(
                TOKEN,
                UNCHECKED,
                "pause",
                "token_error",
                "Token loi ma 190. Dung thao tac, bao nguoi truc Page trong ngay.",
            );
        }
    }

    pub(crate) fn block_feed(&self) {
        let already = self.inner.feed_blocked.swap(true, Ordering::Relaxed);
        if !already {
            self.log_system(
                UNREADABLE,
                UNCHECKED,
                "log_only",
                "error",
                "Khong doc duoc feed Page. Khong quet lai cho den khi mo lai tien trinh.",
            );
        }
    }

    pub async fn process_event(&self, mut event: Event) -> Step {
        event.message = clip(&event.message, 4_000);
        if event.page_id.is_empty() {
            event.page_id = self.config().page_id.clone();
        }
        self.attach_ad(&mut event);

        if event.field == "mention" {
            let claim = self.claim_write(
                &event,
                WAITING,
                "log_only",
                WAITING,
                "not_called",
                MENTION,
                UNSURE,
            );
            return self.finish_claim(&event, claim);
        }
        if event.field == "ratings" || event.item == "rating" || event.item == "review" {
            let claim = self.claim_write(
                &event,
                WAITING,
                "log_only",
                WAITING,
                "not_called",
                RATING,
                UNSURE,
            );
            return self.finish_claim(&event, claim);
        }
        if event.source == Source::Webhook && event.field == "feed" && event.item != "comment" {
            return Step::Continue;
        }
        if event.comment_id.is_empty() && event.message.is_empty() {
            return Step::Continue;
        }
        if !owned_by_page(&event.post_id, &self.config().page_id) {
            let claim = self.claim_write(
                &event,
                "unchecked",
                "log_only",
                UNCHECKED,
                "not_called",
                OUT_OF_SCOPE,
                UNSURE,
            );
            return self.finish_claim(&event, claim);
        }
        if is_lifecycle(&event.verb) {
            let claim = self.claim_lifecycle(&event);
            return self.finish_claim(&event, claim);
        }

        let class = classify(&self.inner.keywords, &event.message);
        let claim = self.claim_class(&event, &class);
        if matches!(claim, Claim::Hide) {
            let outcome = self.perform_hide(&event.comment_id).await;
            let disposition = if outcome.status == HIDDEN {
                "hidden"
            } else {
                "unchecked"
            };
            self.remember(
                &memory_key(&event),
                disposition,
                &event.message,
                &event.verb,
            );
            self.write_line(
                &event,
                class.category,
                class.confidence,
                "hide",
                outcome.status,
                outcome.api_result,
            );
            if let Some(err) = outcome.stop {
                return Step::Stop(err);
            }
            return Step::Continue;
        }
        self.finish_claim(&event, claim)
    }

    pub(crate) fn log_system(
        &self,
        category: &str,
        status: &str,
        action: &str,
        api_result: &str,
        message: &str,
    ) {
        let event = Event {
            source: Source::Scan,
            field: "system".into(),
            item: "system".into(),
            verb: "system".into(),
            page_id: self.config().page_id.clone(),
            post_id: String::new(),
            comment_id: String::new(),
            ad_id: None,
            message: message.to_string(),
            editor: None,
            created_time: 0,
        };
        self.write_line(&event, category, UNSURE, action, status, api_result);
    }

    pub(crate) fn log_post_once(&self, post_id: &str, category: &str, status: &str, message: &str) {
        let key = format!("post:{category}:{post_id}");
        let fresh = self.with_state(|state| state.logged_once.insert(key));
        if !fresh {
            return;
        }
        let event = Event {
            source: Source::Scan,
            field: "feed".into(),
            item: "post".into(),
            verb: "scan".into(),
            page_id: self.config().page_id.clone(),
            post_id: post_id.to_string(),
            comment_id: String::new(),
            ad_id: None,
            message: message.to_string(),
            editor: None,
            created_time: 0,
        };
        self.write_line(&event, category, UNSURE, "log_only", status, "not_called");
    }

    fn attach_ad(&self, event: &mut Event) {
        if event.ad_id.is_some() || event.post_id.is_empty() {
            return;
        }
        if let Some(ad_id) = self.read_state(|state| state.story_ads.get(&event.post_id).cloned()) {
            event.ad_id = Some(ad_id);
        }
    }

    fn claim_write(
        &self,
        event: &Event,
        disposition: &'static str,
        action: &'static str,
        status: &'static str,
        api_result: &'static str,
        category: &'static str,
        confidence: &'static str,
    ) -> Claim {
        let path = self.config().state_path.clone();
        let key = memory_key(event);
        let mut state = self.lock_state();
        if same_delivery(state.comments.get(&key), event) {
            return Claim::Skip;
        }
        if state
            .comments
            .get(&key)
            .is_some_and(|memory| memory.disposition == "hidden")
        {
            return Claim::Skip;
        }
        state.comments.insert(
            key,
            CommentMemory {
                disposition: disposition.to_string(),
                message: event.message.clone(),
                verb: event.verb.clone(),
            },
        );
        let _ = state::save(&path, &state);
        Claim::Write {
            action,
            status,
            api_result,
            category,
            confidence,
        }
    }

    fn claim_lifecycle(&self, event: &Event) -> Claim {
        let path = self.config().state_path.clone();
        let key = memory_key(event);
        let mut state = self.lock_state();
        let prev = state.comments.get(&key).cloned();
        if let Some(prev) = prev {
            if prev.disposition == "hidden" || prev.disposition == "in_flight" {
                if prev.message == event.message && prev.verb == event.verb {
                    return Claim::Skip;
                }
                if prev.disposition == "hidden" {
                    state.comments.insert(
                        key,
                        CommentMemory {
                            disposition: "hidden".into(),
                            message: event.message.clone(),
                            verb: event.verb.clone(),
                        },
                    );
                    let _ = state::save(&path, &state);
                }
                return Claim::Write {
                    action: "log_only",
                    status: HIDDEN,
                    api_result: "not_called",
                    category: LIFECYCLE,
                    confidence: SURE,
                };
            }
            if prev.message == event.message && prev.verb == event.verb {
                return Claim::Skip;
            }
        }
        state.comments.insert(
            key,
            CommentMemory {
                disposition: "logged".into(),
                message: event.message.clone(),
                verb: event.verb.clone(),
            },
        );
        let _ = state::save(&path, &state);
        Claim::Write {
            action: "log_only",
            status: "logged",
            api_result: "not_called",
            category: LIFECYCLE,
            confidence: SURE,
        }
    }

    fn claim_class(&self, event: &Event, class: &Class) -> Claim {
        let path = self.config().state_path.clone();
        let key = memory_key(event);
        let mut state = self.lock_state();
        let prev = state.comments.get(&key).cloned();
        if let Some(prev) = prev {
            if prev.disposition == "in_flight" {
                return Claim::Skip;
            }
            if prev.disposition == "hidden" {
                if prev.message != event.message {
                    state.comments.insert(
                        key,
                        CommentMemory {
                            disposition: "hidden".into(),
                            message: event.message.clone(),
                            verb: event.verb.clone(),
                        },
                    );
                    let _ = state::save(&path, &state);
                    return Claim::KeepHidden;
                }
                return Claim::Skip;
            }
            if prev.message == event.message && prev.verb == event.verb {
                return Claim::Skip;
            }
        }
        if class.hide {
            state.comments.insert(
                key,
                CommentMemory {
                    disposition: "in_flight".into(),
                    message: event.message.clone(),
                    verb: event.verb.clone(),
                },
            );
            let _ = state::save(&path, &state);
            return Claim::Hide;
        }
        state.comments.insert(
            key,
            CommentMemory {
                disposition: "waiting".into(),
                message: event.message.clone(),
                verb: event.verb.clone(),
            },
        );
        let _ = state::save(&path, &state);
        Claim::Write {
            action: "log_only",
            status: WAITING,
            api_result: "not_called",
            category: class.category,
            confidence: class.confidence,
        }
    }

    fn finish_claim(&self, event: &Event, claim: Claim) -> Step {
        match claim {
            Claim::Skip | Claim::Hide => Step::Continue,
            Claim::KeepHidden => {
                let class = classify(&self.inner.keywords, &event.message);
                self.write_line(
                    event,
                    class.category,
                    class.confidence,
                    "keep_hidden",
                    HIDDEN,
                    "skipped",
                );
                Step::Continue
            }
            Claim::Write {
                action,
                status,
                api_result,
                category,
                confidence,
                ..
            } => {
                self.write_line(event, category, confidence, action, status, api_result);
                Step::Continue
            }
        }
    }

    fn remember(&self, key: &str, disposition: &str, message: &str, verb: &str) {
        self.with_state(|state| {
            state.comments.insert(
                key.to_string(),
                CommentMemory {
                    disposition: disposition.to_string(),
                    message: message.to_string(),
                    verb: verb.to_string(),
                },
            );
        });
    }

    async fn perform_hide(&self, comment_id: &str) -> HideOutcome {
        if comment_id.is_empty() {
            return HideOutcome {
                status: UNCHECKED,
                api_result: "error",
                stop: None,
            };
        }
        if self.config().dry_run {
            return HideOutcome {
                status: HIDDEN,
                api_result: "dry_run",
                stop: None,
            };
        }
        if self.is_paused() {
            return HideOutcome {
                status: UNCHECKED,
                api_result: "token_paused",
                stop: None,
            };
        }
        match self
            .graph()
            .hide_comment(comment_id, &self.config().graph_version)
            .await
        {
            Ok(()) => HideOutcome {
                status: HIDDEN,
                api_result: "ok",
                stop: None,
            },
            Err(err) if err.is_token_dead() => {
                self.pause_for_token();
                HideOutcome {
                    status: UNCHECKED,
                    api_result: "token_error",
                    stop: Some(err),
                }
            }
            Err(err) if err.is_rate_limited() => {
                self.note_rate_limit();
                HideOutcome {
                    status: UNCHECKED,
                    api_result: "rate_limited",
                    stop: Some(err),
                }
            }
            Err(_) => HideOutcome {
                status: UNCHECKED,
                api_result: "error",
                stop: None,
            },
        }
    }

    fn write_line(
        &self,
        event: &Event,
        category: &str,
        confidence: &str,
        action: &str,
        status: &str,
        api_result: &str,
    ) {
        let line = LogLine::from_event(
            event,
            category,
            confidence,
            action,
            status,
            api_result,
            &self.config().assignee,
        );
        let Ok(text) = line.to_json_line() else {
            return;
        };
        let mut file = lock(&self.inner.log);
        let _ = file.write_all(text.as_bytes());
        let _ = file.flush();
    }

    fn read_state<T>(&self, f: impl FnOnce(&Persisted) -> T) -> T {
        let state = self.lock_state();
        f(&state)
    }

    pub(crate) fn with_state<T>(&self, f: impl FnOnce(&mut Persisted) -> T) -> T {
        let path = self.config().state_path.clone();
        let mut state = self.lock_state();
        let out = f(&mut state);
        if let Err(err) = state::save(&path, &state) {
            crate::say(&format!("fbpage: khong ghi state: {err}"));
        }
        out
    }

    fn lock_state(&self) -> MutexGuard<'_, Persisted> {
        lock(&self.inner.state)
    }
}

fn memory_key(event: &Event) -> String {
    if !event.comment_id.is_empty() {
        return event.comment_id.clone();
    }
    format!(
        "{}:{}:{}",
        event.field,
        event.post_id,
        crate::normalize::fold(&event.message)
    )
}

fn same_delivery(prev: Option<&CommentMemory>, event: &Event) -> bool {
    prev.is_some_and(|memory| {
        memory.message == event.message
            && memory.verb == event.verb
            && memory.disposition != "in_flight"
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

fn open_log(path: &std::path::Path) -> Result<File, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| format!("khong mo log: {err}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::graph::{FakeGraph, GraphError};
    use crate::model::Source;
    use crate::testutil::{app_with, read_logs, temp_dir, test_config};

    fn sample(message: &str) -> Event {
        Event {
            source: Source::Webhook,
            field: "feed".into(),
            item: "comment".into(),
            verb: "add".into(),
            page_id: "111".into(),
            post_id: "111_10".into(),
            comment_id: "111_10_7".into(),
            ad_id: None,
            message: message.into(),
            editor: None,
            created_time: 0,
        }
    }

    #[tokio::test]
    async fn dry_run_hides_without_calling_the_graph() {
        let dir = temp_dir();
        let mut config = test_config(&dir);
        config.page_access_token = "EAAB-secret-token-value".into();
        config.app_secret = "app-secret-value".into();
        let fake = Arc::new(FakeGraph::new());
        let (app, log_path) = app_with(config, GraphBackend::Fake(fake.clone()));
        app.process_event(sample("Hàng lỗi, giao chậm")).await;
        app.process_event(sample("Hàng lỗi, giao chậm")).await;
        assert!(fake.hides.lock().unwrap().is_empty());
        let logs = read_logs(&log_path);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0]["category"], "complaint");
        assert_eq!(logs[0]["status"], "hidden");
        assert_eq!(logs[0]["api_result"], "dry_run");
        assert_eq!(logs[0]["action"], "hide");
        assert_eq!(logs[0]["assignee"], "truc-page");
        assert_eq!(logs[0]["confidence"], "sure");
        assert!(logs[0]["comment_link"]
            .as_str()
            .unwrap()
            .contains("111_10_7"));
        let raw = std::fs::read_to_string(&log_path).unwrap();
        assert!(!raw.contains("EAAB-secret-token-value"));
        assert!(!raw.contains("app-secret-value"));
        for key in [
            "ts",
            "page_id",
            "post_id",
            "ad_id",
            "comment_id",
            "category",
            "confidence",
            "action",
            "status",
            "api_result",
            "comment_link",
            "assignee",
            "editor",
            "message",
        ] {
            assert!(logs[0].get(key).is_some(), "{key}");
        }
    }

    #[tokio::test]
    async fn price_comparison_stays_visible() {
        let dir = temp_dir();
        let config = test_config(&dir);
        let (app, log_path) = app_with(config, GraphBackend::DryRun);
        app.process_event(sample("sao bên hangdoitau rẻ hơn")).await;
        let logs = read_logs(&log_path);
        assert_eq!(logs[0]["status"], "waiting");
        assert_eq!(logs[0]["category"], "price_comparison");
        assert_eq!(logs[0]["api_result"], "not_called");
        assert_eq!(app.disposition("111_10_7").as_deref(), Some("waiting"));
    }

    #[tokio::test]
    async fn live_hide_is_once_and_an_edit_does_not_call_again() {
        let dir = temp_dir();
        let mut config = test_config(&dir);
        config.dry_run = false;
        config.page_access_token = "test-token".into();
        let fake = Arc::new(FakeGraph::new());
        let (app, log_path) = app_with(config, GraphBackend::Fake(fake.clone()));
        app.process_event(sample("this is stupid")).await;
        app.process_event(sample("this is stupid")).await;
        let mut edited = sample("this is stupid now");
        edited.verb = "edited".into();
        edited.editor = Some("Khach".into());
        app.process_event(edited).await;
        assert_eq!(fake.hides.lock().unwrap().as_slice(), ["111_10_7"]);
        let logs = read_logs(&log_path);
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[1]["action"], "keep_hidden");
        assert_eq!(logs[1]["api_result"], "skipped");
        assert_eq!(logs[1]["editor"], "Khach");
        assert!(logs[1]["message"].as_str().unwrap().contains("now"));
    }

    #[tokio::test]
    async fn lifecycle_mention_and_rating_do_not_hide() {
        let dir = temp_dir();
        let mut config = test_config(&dir);
        config.dry_run = false;
        let fake = Arc::new(FakeGraph::new());
        let (app, log_path) = app_with(config, GraphBackend::Fake(fake.clone()));
        let mut removed = sample("do ngu");
        removed.verb = "remove".into();
        app.process_event(removed).await;
        let mut mention = sample("do ngu");
        mention.field = "mention".into();
        mention.comment_id = "m1".into();
        app.process_event(mention).await;
        let mut rating = sample("hang loi");
        rating.field = "ratings".into();
        rating.item = "rating".into();
        rating.comment_id = "r1".into();
        app.process_event(rating).await;
        let mut foreign = sample("hang loi");
        foreign.post_id = "222_9".into();
        foreign.comment_id = "foreign".into();
        app.process_event(foreign).await;
        assert!(fake.hides.lock().unwrap().is_empty());
        let logs = read_logs(&log_path);
        assert!(logs.iter().any(|line| line["category"] == "lifecycle"));
        assert!(logs
            .iter()
            .any(|line| line["category"] == "mention" && line["status"] == "waiting"));
        assert!(logs
            .iter()
            .any(|line| line["category"] == "rating" && line["status"] == "waiting"));
        assert!(logs
            .iter()
            .any(|line| line["category"] == "out_of_scope" && line["status"] == "unchecked"));
    }

    #[tokio::test]
    async fn token_error_pauses_and_rate_limit_backs_off() {
        let dir = temp_dir();
        let mut config = test_config(&dir);
        config.dry_run = false;
        config.scan_interval_secs = 21_600;
        let fake = Arc::new(FakeGraph::new());
        *fake.hide_error.lock().unwrap() = Some(GraphError::TokenDead {
            message: "expired".into(),
        });
        let (app, _) = app_with(config, GraphBackend::Fake(fake.clone()));
        app.process_event(sample("scam")).await;
        assert!(app.is_paused());
        assert!(fake.hides.lock().unwrap().is_empty());
        let mut second = sample("scam again");
        second.comment_id = "other".into();
        app.process_event(second).await;
        assert!(fake.hides.lock().unwrap().is_empty());

        let dir = temp_dir();
        let mut config = test_config(&dir);
        config.dry_run = false;
        config.scan_interval_secs = 100;
        let fake = Arc::new(FakeGraph::new());
        *fake.hide_error.lock().unwrap() = Some(GraphError::RateLimited {
            code: 4,
            message: "limit".into(),
        });
        let (app, log_path) = app_with(config, GraphBackend::Fake(fake));
        app.process_event(sample("scam")).await;
        assert_eq!(app.wait_secs(), 200);
        let logs = read_logs(&log_path);
        assert_eq!(logs[0]["api_result"], "rate_limited");
        assert_eq!(logs[0]["status"], "unchecked");
    }
}
