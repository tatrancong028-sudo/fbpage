use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use crate::app::{App, Step};
use crate::graph::{AdStory, GraphError, RawComment};
use crate::model::{Event, Source, OUT_OF_SCOPE, UNCHECKED, UNREADABLE};
use crate::state::unix_now;

pub const INITIAL_SCAN_DELAY_SECS: u64 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanDone {
    Advanced { comments: usize },
    DryRun,
    Paused,
    Blocked,
}

pub fn next_wait_secs(current: u64, base: u64, rate_limited: bool) -> u64 {
    const CAP: u64 = 24 * 60 * 60;
    if !rate_limited {
        return base.max(60);
    }
    current
        .saturating_mul(2)
        .max(base.saturating_mul(2))
        .min(CAP)
}

pub async fn scan_loop(app: App) {
    tokio::time::sleep(Duration::from_secs(INITIAL_SCAN_DELAY_SECS)).await;
    loop {
        let _ = app.scan_once_at(unix_now()).await;
        let wait = app.wait_secs().max(60);
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

impl App {
    pub async fn scan_once_at(&self, now: i64) -> Result<ScanDone, GraphError> {
        if self.config().dry_run {
            return Ok(ScanDone::DryRun);
        }
        if self.is_paused() {
            return Ok(ScanDone::Paused);
        }
        if self.feed_blocked() {
            return Ok(ScanDone::Blocked);
        }
        let since = self.cursor();
        let page_id = self.config().page_id.clone();
        let version = self.config().graph_version.clone();
        let posts = match self.graph().page_posts(&page_id, since, &version).await {
            Ok(posts) => posts,
            Err(err) if err.is_token_dead() => {
                self.pause_for_token();
                return Err(err);
            }
            Err(err) if err.is_rate_limited() => {
                self.note_rate_limit();
                self.log_system(
                    UNREADABLE,
                    UNCHECKED,
                    "log_only",
                    "rate_limited",
                    "Gap gioi han API. Gian lich quet, khong goi lai ngay.",
                );
                return Err(err);
            }
            Err(err) if err.is_permission() => {
                self.block_feed();
                return Ok(ScanDone::Blocked);
            }
            Err(err) => {
                self.log_system(UNREADABLE, UNCHECKED, "log_only", "error", &err.to_string());
                return Err(err);
            }
        };

        let mut batch = Vec::new();
        let mut seen_posts = HashSet::new();
        for post in posts {
            if !seen_posts.insert(post.id.clone()) {
                continue;
            }
            if let Some(from_id) = &post.from_id {
                if !from_id.is_empty() && from_id != &page_id {
                    self.log_post_once(
                        &post.id,
                        OUT_OF_SCOPE,
                        UNCHECKED,
                        "Bai khong thuoc Page nay. Chi ghi log, khong an.",
                    );
                    continue;
                }
            }
            if self.post_is_unreadable(&post.id) {
                continue;
            }
            match self.graph().comments(&post.id, since, &version).await {
                Ok(comments) => {
                    push_comments(&mut batch, &page_id, &post.id, None, since, comments)
                }
                Err(err) if err.is_permission() => {
                    self.mark_unreadable_post(&post.id);
                }
                Err(err) if err.is_token_dead() => {
                    self.pause_for_token();
                    return Err(err);
                }
                Err(err) if err.is_rate_limited() => {
                    self.note_rate_limit();
                    return Err(err);
                }
                Err(err) => return Err(err),
            }
        }

        for act_id in &self.config().ad_account_ids.clone() {
            if self.act_is_unreadable(act_id) {
                continue;
            }
            let ads = match self.graph().active_ads(act_id, &version).await {
                Ok(ads) => ads,
                Err(err) if err.is_permission() => {
                    self.mark_unreadable_act(act_id);
                    continue;
                }
                Err(err) if err.is_token_dead() => {
                    self.pause_for_token();
                    return Err(err);
                }
                Err(err) if err.is_rate_limited() => {
                    self.note_rate_limit();
                    return Err(err);
                }
                Err(err) => return Err(err),
            };
            for ad in ads {
                self.absorb_ad(&mut batch, &mut seen_posts, &page_id, since, &version, ad)
                    .await?;
            }
        }

        let events = dedupe(batch);
        let count = events.len();
        for event in events {
            if let Step::Stop(err) = self.process_event(event).await {
                return Err(err);
            }
        }
        if now > since {
            self.with_state(|state| {
                state.scan_cursor = now;
            });
        }
        self.note_scan_ok();
        Ok(ScanDone::Advanced { comments: count })
    }

    async fn absorb_ad(
        &self,
        batch: &mut Vec<Event>,
        seen_posts: &mut HashSet<String>,
        page_id: &str,
        since: i64,
        version: &str,
        ad: AdStory,
    ) -> Result<(), GraphError> {
        let Some(story_id) = ad.story_id.filter(|story| !story.is_empty()) else {
            self.log_post_once(
                &ad.ad_id,
                UNREADABLE,
                UNCHECKED,
                "Ad khong co effective_object_story_id. Khong kiem duoc comment.",
            );
            return Ok(());
        };
        self.with_state(|state| {
            state
                .story_ads
                .entry(story_id.clone())
                .or_insert_with(|| ad.ad_id.clone());
        });
        if !seen_posts.insert(story_id.clone()) {
            for event in batch.iter_mut() {
                if event.post_id == story_id && event.ad_id.is_none() {
                    event.ad_id = Some(ad.ad_id.clone());
                }
            }
            return Ok(());
        }
        if self.post_is_unreadable(&story_id) {
            return Ok(());
        }
        match self.graph().comments(&story_id, since, version).await {
            Ok(comments) => {
                push_comments(batch, page_id, &story_id, Some(ad.ad_id), since, comments);
                Ok(())
            }
            Err(err) if err.is_permission() => {
                self.mark_unreadable_post(&story_id);
                Ok(())
            }
            Err(err) if err.is_token_dead() => {
                self.pause_for_token();
                Err(err)
            }
            Err(err) if err.is_rate_limited() => {
                self.note_rate_limit();
                Err(err)
            }
            Err(err) => Err(err),
        }
    }

    fn post_is_unreadable(&self, post_id: &str) -> bool {
        self.with_state(|state| state.unreadable_posts.contains(post_id))
    }

    fn act_is_unreadable(&self, act_id: &str) -> bool {
        self.with_state(|state| state.unreadable_acts.contains(act_id))
    }

    fn mark_unreadable_post(&self, post_id: &str) {
        let fresh = self.with_state(|state| state.unreadable_posts.insert(post_id.to_string()));
        if fresh {
            self.log_post_once(
                post_id,
                UNREADABLE,
                UNCHECKED,
                "Khong doc duoc comment cua bai. Khong thu lai mai.",
            );
        }
    }

    fn mark_unreadable_act(&self, act_id: &str) {
        let fresh = self.with_state(|state| state.unreadable_acts.insert(act_id.to_string()));
        if fresh {
            self.log_post_once(
                act_id,
                UNREADABLE,
                UNCHECKED,
                "Khong doc duoc ad account. Bo qua, khong quet moi tai khoan.",
            );
        }
    }
}

fn push_comments(
    batch: &mut Vec<Event>,
    page_id: &str,
    post_id: &str,
    ad_id: Option<String>,
    since: i64,
    comments: Vec<RawComment>,
) {
    for comment in comments {
        if comment.created_time > 0 && comment.created_time <= since {
            continue;
        }
        batch.push(Event {
            source: Source::Scan,
            field: "feed".into(),
            item: "comment".into(),
            verb: "add".into(),
            page_id: page_id.to_string(),
            post_id: post_id.to_string(),
            comment_id: comment.id,
            ad_id: ad_id.clone(),
            message: comment.message,
            editor: None,
            created_time: comment.created_time,
        });
    }
}

fn dedupe(events: Vec<Event>) -> Vec<Event> {
    let mut order = Vec::new();
    let mut map: BTreeMap<String, Event> = BTreeMap::new();
    for event in events {
        let key = if event.comment_id.is_empty() {
            format!("anon:{}:{}", event.post_id, event.message)
        } else {
            event.comment_id.clone()
        };
        if let Some(existing) = map.get_mut(&key) {
            if existing.ad_id.is_none() {
                existing.ad_id = event.ad_id.clone();
            }
            continue;
        }
        order.push(key.clone());
        map.insert(key, event);
    }
    order
        .into_iter()
        .filter_map(|key| map.remove(&key))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::graph::{FakeGraph, GraphBackend, GraphError, PostRef, RawComment};
    use crate::state::Persisted;
    use crate::testutil::{app_with, read_logs, temp_dir, test_config};

    fn prepared(cursor: i64, ads: Vec<String>, fake: Arc<FakeGraph>) -> (App, std::path::PathBuf) {
        let dir = temp_dir();
        let mut config = test_config(&dir);
        config.dry_run = false;
        config.page_access_token = "test-token".into();
        config.ad_account_ids = ads;
        config.scan_interval_secs = 1_000;
        let mut persisted = Persisted::fresh();
        persisted.scan_cursor = cursor;
        crate::state::save(&config.state_path, &persisted).unwrap();
        app_with(config, GraphBackend::Fake(fake))
    }

    fn comment(id: &str, message: &str, created: i64) -> RawComment {
        RawComment {
            id: id.into(),
            message: message.into(),
            created_time: created,
            from_name: None,
        }
    }

    #[test]
    fn backoff_doubles_and_resets() {
        assert_eq!(next_wait_secs(21_600, 21_600, true), 43_200);
        assert_eq!(next_wait_secs(43_200, 21_600, true), 86_400);
        assert_eq!(next_wait_secs(86_400, 21_600, true), 86_400);
        assert_eq!(next_wait_secs(86_400, 21_600, false), 21_600);
    }

    #[tokio::test]
    async fn dry_run_scan_does_not_read_or_move_the_cursor() {
        let dir = temp_dir();
        let config = test_config(&dir);
        let fake = Arc::new(FakeGraph::new());
        let (app, _) = app_with(config, GraphBackend::Fake(fake.clone()));
        let before = app.cursor();
        let done = app.scan_once_at(before + 50).await.unwrap();
        assert_eq!(done, ScanDone::DryRun);
        assert_eq!(app.cursor(), before);
        assert_eq!(*fake.post_fetches.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn scan_keeps_only_the_new_window_and_advances_after_success() {
        let fake = Arc::new(FakeGraph::new());
        *fake.posts.lock().unwrap() = Ok(vec![PostRef {
            id: "111_10".into(),
            from_id: Some("111".into()),
            created_time: 80,
        }]);
        fake.comments.lock().unwrap().insert(
            "111_10".into(),
            Ok(vec![
                comment("old", "hang loi", 90),
                comment("new", "hang loi", 150),
            ]),
        );
        let (app, log_path) = prepared(100, Vec::new(), fake.clone());
        let done = app.scan_once_at(200).await.unwrap();
        assert_eq!(done, ScanDone::Advanced { comments: 1 });
        assert_eq!(app.cursor(), 200);
        assert_eq!(fake.hides.lock().unwrap().as_slice(), ["new"]);
        let logs = read_logs(&log_path);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0]["comment_id"], "new");
        assert_eq!(logs[0]["source"], "scan");
        assert!(fake.ad_fetches.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn failed_scan_does_not_advance_the_cursor() {
        let fake = Arc::new(FakeGraph::new());
        *fake.posts.lock().unwrap() = Err(GraphError::RateLimited {
            code: 4,
            message: "limit".into(),
        });
        let (app, _) = prepared(100, Vec::new(), fake.clone());
        let err = app.scan_once_at(200).await.unwrap_err();
        assert!(err.is_rate_limited());
        assert_eq!(app.cursor(), 100);
        assert_eq!(app.wait_secs(), 2_000);
    }

    #[tokio::test]
    async fn webhook_and_scan_hide_the_same_comment_once() {
        let fake = Arc::new(FakeGraph::new());
        *fake.posts.lock().unwrap() = Ok(vec![PostRef {
            id: "111_10".into(),
            from_id: Some("111".into()),
            created_time: 120,
        }]);
        fake.comments
            .lock()
            .unwrap()
            .insert("111_10".into(), Ok(vec![comment("c1", "do ngu", 150)]));
        let (app, _) = prepared(100, Vec::new(), fake.clone());
        app.process_event(Event {
            source: Source::Webhook,
            field: "feed".into(),
            item: "comment".into(),
            verb: "add".into(),
            page_id: "111".into(),
            post_id: "111_10".into(),
            comment_id: "c1".into(),
            ad_id: None,
            message: "do ngu".into(),
            editor: None,
            created_time: 150,
        })
        .await;
        app.scan_once_at(200).await.unwrap();
        assert_eq!(fake.hides.lock().unwrap().as_slice(), ["c1"]);
    }

    #[tokio::test]
    async fn price_comparison_from_scan_is_not_hidden() {
        let fake = Arc::new(FakeGraph::new());
        *fake.posts.lock().unwrap() = Ok(vec![PostRef {
            id: "111_10".into(),
            from_id: Some("111".into()),
            created_time: 120,
        }]);
        fake.comments.lock().unwrap().insert(
            "111_10".into(),
            Ok(vec![comment("c1", "cheaper than hangdoitau", 150)]),
        );
        let (app, log_path) = prepared(100, Vec::new(), fake.clone());
        app.scan_once_at(200).await.unwrap();
        assert!(fake.hides.lock().unwrap().is_empty());
        assert_eq!(read_logs(&log_path)[0]["status"], "waiting");
    }

    #[tokio::test]
    async fn ad_stories_are_fetched_once_and_skipped_without_accounts() {
        let fake = Arc::new(FakeGraph::new());
        *fake.posts.lock().unwrap() = Ok(vec![
            PostRef {
                id: "111_10".into(),
                from_id: Some("111".into()),
                created_time: 120,
            },
            PostRef {
                id: "222_10".into(),
                from_id: Some("222".into()),
                created_time: 120,
            },
        ]);
        fake.ads.lock().unwrap().insert(
            "act_9".into(),
            Ok(vec![
                crate::graph::AdStory {
                    ad_id: "ad1".into(),
                    story_id: Some("111_10".into()),
                },
                crate::graph::AdStory {
                    ad_id: "ad2".into(),
                    story_id: Some("111_10".into()),
                },
                crate::graph::AdStory {
                    ad_id: "ad3".into(),
                    story_id: Some("111_11".into()),
                },
                crate::graph::AdStory {
                    ad_id: "ad4".into(),
                    story_id: None,
                },
            ]),
        );
        fake.comments
            .lock()
            .unwrap()
            .insert("111_10".into(), Ok(vec![comment("c1", "thanks", 150)]));
        fake.comments
            .lock()
            .unwrap()
            .insert("111_11".into(), Ok(vec![comment("c2", "thanks", 160)]));
        let (app, log_path) = prepared(100, vec!["act_9".into()], fake.clone());
        app.scan_once_at(200).await.unwrap();
        let mut fetches = fake.comment_fetches.lock().unwrap().clone();
        fetches.sort();
        assert_eq!(fetches, vec!["111_10".to_string(), "111_11".to_string()]);
        assert_eq!(fake.ad_fetches.lock().unwrap().as_slice(), ["act_9"]);
        assert!(fake.hides.lock().unwrap().is_empty());
        let logs = read_logs(&log_path);
        assert!(logs
            .iter()
            .any(|line| line["comment_id"] == "c1" && line["ad_id"] == "ad1"));
        assert!(logs
            .iter()
            .any(|line| line["post_id"] == "222_10" && line["category"] == "out_of_scope"));
        assert!(logs
            .iter()
            .any(|line| line["post_id"] == "ad4" && line["status"] == "unchecked"));
    }

    #[tokio::test]
    async fn permission_error_on_the_feed_does_not_retry() {
        let fake = Arc::new(FakeGraph::new());
        *fake.posts.lock().unwrap() = Err(GraphError::Permission {
            code: 10,
            message: "no".into(),
        });
        let (app, _) = prepared(100, Vec::new(), fake.clone());
        assert_eq!(app.scan_once_at(200).await.unwrap(), ScanDone::Blocked);
        assert_eq!(app.cursor(), 100);
        assert_eq!(app.scan_once_at(300).await.unwrap(), ScanDone::Blocked);
        assert_eq!(*fake.post_fetches.lock().unwrap(), 1);
    }
}
