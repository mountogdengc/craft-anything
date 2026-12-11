//! A project's conversation, as data: what the person asked, what the builder did and said, its
//! checklist, questions and checks. It's kept in the project folder (`feed.json`); a rebuild run
//! appends to it as it goes (`ai::rebuild::feed`), and every client reads the same file.

use crate::inbox::{Inbox, Request};
use crate::workspace::{CheckResult, Status, Step, Workspace};
use craft_anything_evidence::ToolError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Where the conversation is kept in the project folder.
pub const FEED_FILE: &str = "feed.json";

/// The format written today (5 marks open plan steps stopped at a run's end; 4 saves a dismissed
/// plan card with it; 3 saved a prompt's pictures); files without a version are the earlier bare
/// list. An older Craft Anything won't rewrite a file it can't read (`save` refuses a newer version).
pub const FEED_VERSION: u32 = 5;

/// What the person sent: as the feed shows it, and the pictures attached to it (their copies in
/// the project's `attachments/`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UserItem {
    /// No pictures: saved as a plain string, as every earlier feed was.
    Text(String),
    WithPictures {
        text: String,
        pictures: Vec<PathBuf>,
    },
}

impl UserItem {
    pub fn new(text: String, pictures: Vec<PathBuf>) -> Self {
        if pictures.is_empty() { UserItem::Text(text) } else { UserItem::WithPictures { text, pictures } }
    }

    pub fn text(&self) -> &str {
        match self {
            UserItem::Text(text) | UserItem::WithPictures { text, .. } => text,
        }
    }

    /// The copies in the project's `attachments/`, in the order they were attached.
    pub fn pictures(&self) -> &[PathBuf] {
        match self {
            UserItem::Text(_) => &[],
            UserItem::WithPictures { pictures, .. } => pictures,
        }
    }
}

impl From<String> for UserItem {
    fn from(text: String) -> Self {
        UserItem::Text(text)
    }
}

/// One step of the builder's own checklist (from its TodoWrite list).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanStep {
    pub text: String,
    /// What it says while doing this step ("Drawing the map").
    pub doing: String,
    pub status: PlanStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanStatus {
    Todo,
    Doing,
    Done,
    /// A run ended with the step still open: stopped, not done (#504).
    Stopped,
}

/// One entry in a project's activity feed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FeedItem {
    /// The builder's checklist, kept up to date in place (shown pinned above the prompt box).
    Plan(Vec<PlanStep>),
    User(UserItem),
    Step {
        step: Step,
        text: String,
    },
    /// The agent's words (streamed).
    Agent {
        text: String,
        streaming: bool,
    },
    /// A run of tool calls, collapsed in Simple mode: (tool, finished ok?).
    Work {
        tools: Vec<(String, Option<bool>)>,
        notes: Vec<String>,
    },
    /// A question or approval; `answer` is the person's reply once given.
    Ask {
        request: Request,
        answer: Option<String>,
    },
    Check(CheckResult),
    Error {
        message: String,
        remediation: Option<String>,
        /// A log with everything known about the failure, to open and inspect.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        log: Option<std::path::PathBuf>,
    },
    /// The person paused the run (not a failure); a message or Continue carries on.
    Paused,
    /// The person folded the plan card above the prompt box (#504). It marks the plan before it as
    /// hidden; the steps are kept, and a later run's checklist shows again.
    PlanDismissed,
}

/// The plan card to show: the checklist, unless the person folded it after it was last updated.
pub fn visible_plan(feed: &[FeedItem]) -> Option<&[PlanStep]> {
    let at = feed.iter().rposition(|i| matches!(i, FeedItem::Plan(_)))?;
    if feed[at + 1..].iter().any(|i| matches!(i, FeedItem::PlanDismissed)) {
        return None;
    }
    match &feed[at] {
        FeedItem::Plan(steps) => Some(steps.as_slice()),
        _ => None,
    }
}

/// Fold the plan card in a feed. Returns false when there's no plan to fold or it's folded already.
pub fn dismiss_plan(feed: &mut Vec<FeedItem>) -> bool {
    if visible_plan(feed).is_none() {
        return false;
    }
    feed.push(FeedItem::PlanDismissed);
    true
}

/// Fold the plan card in a project's saved conversation (the UI's write, while no run is going).
pub fn dismiss_plan_saved(ws: &Workspace) -> Result<bool, ToolError> {
    let mut feed = load(ws);
    let folded = dismiss_plan(&mut feed);
    if folded {
        save(&ws.root, &feed)?;
    }
    Ok(folded)
}

/// Mark a question or approval answered, with the words shown for the answer.
pub fn answered(feed: &mut [FeedItem], id: &str, shown: &str) {
    for item in feed {
        if let FeedItem::Ask { request, answer: a @ None } = item
            && request.id == id
        {
            *a = Some(shown.to_string());
        }
    }
}

/// The saved file: `{version, items}`. Earlier files were the bare list.
#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    items: Vec<FeedItem>,
}

/// The feed for a project: what was saved, else rebuilt from its manifest. Questions still
/// waiting in its inbox are always there.
pub fn load(ws: &Workspace) -> Vec<FeedItem> {
    let saved = std::fs::read(ws.root.join(FEED_FILE)).ok().and_then(|b| {
        serde_json::from_slice::<Saved>(&b)
            .ok()
            .filter(|s| s.version <= FEED_VERSION)
            .map(|s| s.items)
            .or_else(|| serde_json::from_slice::<Vec<FeedItem>>(&b).ok())
    });
    let Some(mut feed) = saved else { return history(ws) };
    // Nothing is streaming any more after a restart.
    for item in &mut feed {
        if let FeedItem::Agent { streaming, .. } = item {
            *streaming = false;
        }
    }
    let shown: HashSet<String> = feed.iter().filter_map(|i| if let FeedItem::Ask { request, .. } = i { Some(request.id.clone()) } else { None }).collect();
    feed.extend(Inbox::new(ws.inbox_dir()).pending().into_iter().filter(|r| !shown.contains(&r.id)).map(|request| FeedItem::Ask { request, answer: None }));
    feed
}

/// A feed rebuilt from what a project saved: the request, the checks, the agent's last words,
/// and anything still waiting for an answer.
pub fn history(ws: &Workspace) -> Vec<FeedItem> {
    let m = &ws.manifest;
    let mut feed = vec![FeedItem::User(UserItem::new(m.request.clone(), Vec::new()))];
    feed.extend(m.checks.iter().cloned().map(FeedItem::Check));
    if !m.last_reply.is_empty() {
        feed.push(FeedItem::Agent { text: m.last_reply.clone(), streaming: false });
    }
    if matches!(m.status, Status::NeedsYou) && !m.note.is_empty() {
        feed.push(FeedItem::Error { message: m.note.clone(), remediation: None, log: None });
    }
    if m.status == Status::Incomplete && !m.note.is_empty() {
        let step = if m.checks.is_empty() { Step::Study } else { Step::Check };
        feed.push(FeedItem::Step { step, text: m.note.clone() });
    }
    feed.extend(Inbox::new(ws.inbox_dir()).pending().into_iter().map(|request| FeedItem::Ask { request, answer: None }));
    feed
}

/// Write the feed into the project folder (only one that exists; never creates one). A feed
/// saved by a newer Craft Anything is never written over (docs/file-formats.md).
pub fn save(root: &Path, feed: &[FeedItem]) -> Result<(), ToolError> {
    save_waiting(root, feed, std::time::Duration::ZERO)
}

/// A worker may wait briefly for another writer; foreground clients use `save` instead.
pub fn save_background(root: &Path, feed: &[FeedItem]) -> Result<(), ToolError> {
    save_waiting(root, feed, std::time::Duration::from_secs(2))
}

fn save_waiting(root: &Path, feed: &[FeedItem], wait: std::time::Duration) -> Result<(), ToolError> {
    if !root.is_dir() {
        return Ok(());
    }
    let _guard = crate::inbox::lock_record(root, "feed.lock", wait)?;
    let mut items = feed.to_vec();
    let mut errors: HashSet<_> = items
        .iter()
        .filter_map(|item| match item {
            FeedItem::Error { message, remediation, log } => Some((message.clone(), remediation.clone(), log.clone())),
            _ => None,
        })
        .collect();
    if let Some(previous) = saved_items(root)? {
        for item in previous {
            match item {
                FeedItem::Ask { request, answer: Some(answer) } => answered(&mut items, &request.id, &answer),
                FeedItem::Error { message, remediation, log } if errors.insert((message.clone(), remediation.clone(), log.clone())) => {
                    let error = FeedItem::Error { message, remediation, log };
                    let at = items.len().saturating_sub(1);
                    items.insert(at, error);
                }
                _ => {}
            }
        }
    }
    write_feed(root, items)
}

/// Read without projection: live streaming state is retained while another writer appends.
fn saved_items(root: &Path) -> Result<Option<Vec<FeedItem>>, ToolError> {
    let path = root.join(FEED_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ToolError::io(path.display(), error)),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| ToolError::invalid("The saved conversation is damaged; nothing was written."))?;
    if value.get("version").and_then(Value::as_u64).is_some_and(|v| v > u64::from(FEED_VERSION)) {
        return Err(ToolError::unsupported("This project's conversation was saved by a newer Craft Anything, so it isn't changed.")
            .with_remediation("Update Craft Anything to keep its conversation up to date."));
    }
    serde_json::from_slice::<Saved>(&bytes)
        .map(|saved| saved.items)
        .or_else(|_| serde_json::from_slice::<Vec<FeedItem>>(&bytes))
        .map(Some)
        .map_err(|_| ToolError::invalid("The saved conversation is unreadable; nothing was written."))
}

fn write_feed(root: &Path, items: Vec<FeedItem>) -> Result<(), ToolError> {
    let json = serde_json::to_vec(&Saved { version: FEED_VERSION, items }).map_err(|e| ToolError::internal(e.to_string()))?;
    crate::project::write_atomic(&root.join(FEED_FILE), &json)
}

/// A one-time approval stands when remembering it fails; retain a visible explanation.
/// This updates the saved conversation; the live snapshot sees it on its next reload.
pub fn note_approval_not_saved(ws: &Workspace, error: &ToolError) {
    let outcome = (|| {
        let _guard = crate::inbox::lock_record(&ws.root, "feed.lock", std::time::Duration::from_secs(2))?;
        let mut items = saved_items(&ws.root)?.unwrap_or_else(|| history(ws));
        let notice = FeedItem::Error {
            message: "The action was allowed this time, but \"always for this project\" couldn't be saved.".into(),
            remediation: Some(format!("It will be asked again next time. {}", error.remediation.as_deref().unwrap_or(&error.message))),
            log: None,
        };
        let at = if matches!(items.last(), Some(FeedItem::Agent { streaming: true, .. })) { items.len().saturating_sub(1) } else { items.len() };
        items.insert(at, notice);
        write_feed(&ws.root, items)
    })();
    if let Err(error) = outcome {
        log::warn!("Couldn't report an unsaved approval: {}", error.message);
    }
}

/// Record an answer given while no run is going (straight into the saved feed). `request` is the
/// question, taken before it was answered: one the saved conversation doesn't have yet (posted
/// from outside a run) is added with its answer, rather than lost once it stops waiting (#176).
pub fn record_answer(ws: &Workspace, request: &Request, shown: &str) -> Result<(), ToolError> {
    record_answer_waiting(&ws.root, request, shown, std::time::Duration::ZERO, || Ok(history(ws)))
}

/// Patch just an answer into the latest saved feed, retrying brief contention on a worker.
/// Never saves a detached run's old conversation over a replacement run's messages.
pub fn record_answer_background(root: &Path, request: &Request, shown: &str) -> Result<(), ToolError> {
    record_answer_waiting(root, request, shown, std::time::Duration::from_secs(2), || Workspace::open(root).map(|ws| history(&ws)))
}

fn record_answer_waiting(
    root: &Path,
    request: &Request,
    shown: &str,
    wait: std::time::Duration,
    fallback: impl FnOnce() -> Result<Vec<FeedItem>, ToolError>,
) -> Result<(), ToolError> {
    let _guard = crate::inbox::lock_record(root, "feed.lock", wait)?;
    let mut feed = match saved_items(root)? {
        Some(feed) => feed,
        None => fallback()?,
    };
    if !feed.iter().any(|i| matches!(i, FeedItem::Ask { request: r, .. } if r.id == request.id)) {
        feed.push(FeedItem::Ask { request: request.clone(), answer: None });
    }
    answered(&mut feed, &request.id, shown);
    write_feed(root, feed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_background_answer_reads_the_latest_feed_after_waiting_for_its_lock() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::create(dir.path(), "x", "A thing", TargetRef::None).unwrap();
        let inbox = Inbox::new(ws.inbox_dir());
        let id = inbox.post(crate::inbox::RequestKind::Question, "Blue?", "", vec![], true, None).unwrap();
        let request = inbox.pending().into_iter().find(|r| r.id == id).unwrap();
        save(&ws.root, &[]).unwrap();
        let held = crate::inbox::lock_record(&ws.root, "feed.lock", std::time::Duration::ZERO).unwrap();
        let copy = ws.clone();
        let (done, received) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            done.send(record_answer_background(&copy.root, &request, "Yes")).unwrap();
        });
        assert!(received.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        // Another cooperating writer commits newer rows while holding the stable lock.
        write_feed(&ws.root, vec![FeedItem::User(UserItem::Text("Newest request".into())), FeedItem::Agent { text: "Newest reply".into(), streaming: true }])
            .unwrap();
        drop(held);
        received.recv_timeout(std::time::Duration::from_secs(3)).unwrap().unwrap();
        writer.join().unwrap();
        let latest = saved_items(&ws.root).unwrap().unwrap();
        assert!(matches!(&latest[0], FeedItem::User(u) if u.text() == "Newest request"));
        assert!(matches!(&latest[1], FeedItem::Agent {text, streaming: true} if text == "Newest reply"));
        assert!(matches!(&latest[2], FeedItem::Ask {request, answer: Some(a)} if request.id == id && a == "Yes"));
        assert_eq!(latest.len(), 3);
        let before = std::fs::read(ws.root.join(FEED_FILE)).unwrap();
        std::fs::write(ws.root.join(FEED_FILE), b"broken").unwrap();
        let question = latest
            .iter()
            .find_map(|item| match item {
                FeedItem::Ask { request, .. } => Some(request),
                _ => None,
            })
            .unwrap();
        assert!(record_answer_background(&ws.root, question, "Changed").is_err());
        assert_eq!(std::fs::read(ws.root.join(FEED_FILE)).unwrap(), b"broken");
        std::fs::write(ws.root.join(FEED_FILE), &before).unwrap();
        record_answer_background(&ws.root, question, "Changed").unwrap();
        assert_eq!(std::fs::read(ws.root.join(FEED_FILE)).unwrap(), before, "an existing shown answer is not replaced");
    }

    #[test]
    fn an_approval_notice_waits_for_a_background_feed_writer() {
        use std::sync::mpsc;
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::create(dir.path(), "kept", "x", TargetRef::None).unwrap();
        let held = crate::inbox::lock_record(&ws.root, "feed.lock", std::time::Duration::ZERO).unwrap();
        let copy = ws.clone();
        let (done, received) = mpsc::channel();
        let writer = std::thread::spawn(move || {
            note_approval_not_saved(&copy, &ToolError::invalid("manifest was busy"));
            let _ = done.send(());
        });
        let early = received.recv_timeout(std::time::Duration::from_millis(100));
        drop(held);
        writer.join().unwrap();
        assert!(early.is_err(), "a background notice must retry transient contention");
        assert!(load(&ws).iter().any(|item| matches!(item, FeedItem::Error { message, .. } if message.contains("couldn't be saved"))));
    }

    #[test]
    fn a_busy_feed_lock_never_waits_on_a_foreground_save() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::create(dir.path(), "kept", "x", TargetRef::None).unwrap();
        let held = crate::inbox::lock_record(&ws.root, "feed.lock", std::time::Duration::ZERO).unwrap();
        let started = std::time::Instant::now();
        assert!(save(&ws.root, &[]).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        drop(held);
        save(&ws.root, &[]).unwrap();
    }

    #[test]
    fn a_stale_feed_save_keeps_an_approval_failure_notice() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "notes", "Keep notes", TargetRef::None).unwrap();
        let live = vec![FeedItem::Agent { text: "Still working".into(), streaming: true }];
        save(&ws.root, &live).unwrap();
        let notice = FeedItem::Error { message: "Approval was not remembered".into(), remediation: Some("Try again".into()), log: None };
        let mut newer = live.clone();
        newer.push(notice.clone());
        save(&ws.root, &newer).unwrap();
        save(&ws.root, &live).unwrap();
        let saved = load(&ws);
        assert!(saved.contains(&notice), "a live snapshot must not erase the notice");
        assert!(matches!(saved.last(), Some(FeedItem::Agent { .. })), "keep streaming text at the tail");
    }
    use super::*;
    use crate::inbox::RequestKind;
    use crate::workspace::TargetRef;

    #[test]
    fn file_formats_doc_lists_current_manifest_and_feed_versions() {
        let doc = include_str!("../../../docs/file-formats.md");
        let manifest = format!("`MANIFEST_VERSION` = {} ", crate::workspace::MANIFEST_VERSION);
        let feed = format!("`FEED_VERSION` = {} ", FEED_VERSION);
        assert!(doc.contains(&manifest), "docs/file-formats.md must list {manifest}");
        assert!(doc.contains(&feed), "docs/file-formats.md must list {feed}");
    }

    #[test]
    fn history_rebuilds_from_the_manifest() {
        let d = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create(d.path(), "x", "Clone it", TargetRef::None).unwrap();
        ws.manifest.checks.push(CheckResult { similarity: Some(70.0), ..CheckResult::new(CheckResult::WEB_VISUAL, 1, true, "") });
        ws.manifest.last_reply = "Built a page.".into();
        ws.save().unwrap();
        Inbox::new(ws.inbox_dir()).post(RequestKind::Question, "Blue or red?", "", vec![], true, None).unwrap();
        let f = history(&ws);
        assert!(matches!(&f[0], FeedItem::User(r) if r.text() == "Clone it"));
        assert!(matches!(f.last(), Some(FeedItem::Ask { answer: None, .. })), "pending questions come back");
        assert_eq!(f.len(), 4);
    }

    #[test]
    fn incomplete_reasons_survive_a_missing_or_unreadable_feed() {
        let d = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create(d.path(), "Draft", "A notes app", TargetRef::None).unwrap();
        ws.manifest.checks.push(CheckResult::new("persistence", 1, false, "Drafts disappear."));
        ws.set_status(Status::Incomplete, "Drafts do not survive reopening yet.").unwrap();
        for broken in [false, true] {
            if broken {
                std::fs::write(ws.root.join(FEED_FILE), "{").unwrap();
            }
            let items = load(&Workspace::open(&ws.root).unwrap());
            assert!(matches!(items.last(), Some(FeedItem::Step { step: Step::Check, text }) if text == &ws.manifest.note));
            assert!(!items.iter().any(|i| matches!(i, FeedItem::Step { step: Step::Done, .. } | FeedItem::Error { .. })));
        }
    }

    #[test]
    fn an_incomplete_plan_without_checks_does_not_imply_the_build_ran() {
        let d = tempfile::tempdir().unwrap();
        let mut ws = Workspace::create(d.path(), "Draft", "A notes app", TargetRef::None).unwrap();
        ws.set_status(Status::Incomplete, "The project plan is not ready yet.").unwrap();
        let items = history(&ws);
        assert!(matches!(items.last(), Some(FeedItem::Step { step: Step::Study, .. })));
    }

    #[test]
    fn a_prompt_keeps_its_pictures_with_it() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "x", "Clone it", TargetRef::None).unwrap();
        let pictures = vec![ws.root.join("attachments/picture-1.png"), ws.root.join("attachments/picture-2.webp")];
        save(&ws.root, &[FeedItem::User(UserItem::new("Make it blue".into(), pictures.clone()))]).unwrap();
        let loaded = load(&ws);
        assert!(matches!(&loaded[0], FeedItem::User(u) if u.text() == "Make it blue" && u.pictures() == pictures.as_slice()));
        // A prompt with no pictures is still saved as the plain string older feeds hold.
        save(&ws.root, &[FeedItem::User(UserItem::new("Add tags".into(), Vec::new()))]).unwrap();
        let raw: Value = serde_json::from_slice(&std::fs::read(ws.root.join(FEED_FILE)).unwrap()).unwrap();
        assert_eq!(raw["items"][0]["User"], "Add tags");
        assert!(raw["items"][0]["User"].is_string());
    }

    /// #504: a plan card can be folded, the steps stay in the conversation, and a folded plan stays
    /// folded after a restart. A file from before folding (version 3) still shows its plan.
    #[test]
    fn a_folded_plan_stays_folded_and_its_steps_are_kept() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "x", "A game", TargetRef::None).unwrap();
        let steps = vec![PlanStep { text: "Lay out the arena".into(), doing: "Laying out the arena".into(), status: PlanStatus::Doing }];
        save(&ws.root, &[FeedItem::User(UserItem::Text("A game".into())), FeedItem::Plan(steps.clone())]).unwrap();
        assert!(visible_plan(&load(&ws)).is_some(), "the plan shows before it's folded");
        assert!(dismiss_plan_saved(&ws).unwrap(), "the plan folds");
        let folded = load(&ws);
        assert!(visible_plan(&folded).is_none(), "folded after a restart too");
        assert!(folded.iter().any(|i| matches!(i, FeedItem::Plan(p) if p == &steps)), "the steps are kept");
        assert!(!dismiss_plan_saved(&ws).unwrap(), "folding again changes nothing");
        save(&ws.root, &[FeedItem::User(UserItem::Text("Hi".into()))]).unwrap();
        assert!(!dismiss_plan_saved(&ws).unwrap(), "a conversation with no plan has nothing to fold");
        std::fs::write(ws.root.join(FEED_FILE), br#"{"version":3,"items":[{"Plan":[{"text":"Lay out","doing":"Laying out","status":"Doing"}]}]}"#).unwrap();
        assert!(visible_plan(&load(&ws)).is_some(), "a version 3 plan still shows");
    }

    /// #504: a step marked stopped when a run ended stays in the saved conversation (it's part of
    /// the plan card's data, not a display flourish).
    #[test]
    fn a_stopped_step_is_kept_across_saves() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "x", "A game", TargetRef::None).unwrap();
        let steps = vec![
            PlanStep { text: "Lay out the arena".into(), doing: "Laying out the arena".into(), status: PlanStatus::Done },
            PlanStep { text: "Add the snake".into(), doing: "Adding the snake".into(), status: PlanStatus::Stopped },
            PlanStep { text: "Keep score".into(), doing: "Keeping score".into(), status: PlanStatus::Todo },
        ];
        save(&ws.root, &[FeedItem::User(UserItem::Text("A game".into())), FeedItem::Plan(steps)]).unwrap();
        let loaded = load(&ws);
        assert!(matches!(visible_plan(&loaded), Some(p) if p.iter().any(|s| s.status == PlanStatus::Stopped)));
    }

    #[test]
    fn older_files_load_answers_are_kept_and_newer_files_are_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "x", "Clone it", TargetRef::None).unwrap();
        save(&ws.root, &[FeedItem::User(UserItem::Text("Clone it".into())), FeedItem::Agent { text: "Done.".into(), streaming: true }]).unwrap();
        assert!(matches!(load(&ws).as_slice(), [FeedItem::User(_), FeedItem::Agent { streaming: false, .. }]), "nothing streams after a restart");
        let raw: Value = serde_json::from_slice(&std::fs::read(ws.root.join(FEED_FILE)).unwrap()).unwrap();
        assert_eq!(raw["version"], FEED_VERSION);
        // A feed saved before versioning (the bare list) still loads.
        std::fs::write(ws.root.join(FEED_FILE), br#"[{"User":"Old request"}]"#).unwrap();
        assert!(matches!(load(&ws).as_slice(), [FeedItem::User(r)] if r.text() == "Old request"));
        // Answers given with no run going are saved too.
        let inbox = Inbox::new(ws.inbox_dir());
        let id = inbox.post(RequestKind::Question, "Blue or red?", "", vec![], true, None).unwrap();
        let question = inbox.pending().into_iter().find(|r| r.id == id).unwrap();
        inbox.answer(&id, &crate::inbox::Answer { choice: Some("Blue".into()), ..Default::default() }).unwrap();
        record_answer(&ws, &question, "Blue").unwrap();
        assert!(std::fs::read_to_string(ws.root.join(FEED_FILE)).unwrap().contains("\"Blue\""));
        // #176: one the saved conversation never had (posted from outside a run, answered before
        // anything saved it) is kept with its answer, once, and still after the inbox forgets it.
        save(&ws.root, &[FeedItem::User(UserItem::Text("Clone it".into()))]).unwrap();
        let id = inbox.post(RequestKind::Question, "Which scope?", "", vec![], true, None).unwrap();
        let question = inbox.pending().into_iter().find(|r| r.id == id).unwrap();
        inbox.answer(&id, &crate::inbox::Answer { choice: Some("Minimal".into()), ..Default::default() }).unwrap();
        let _ = std::fs::remove_file(inbox.dir().join(format!("{id}.request.json")));
        let _ = std::fs::remove_file(inbox.dir().join(format!("{id}.answer.json")));
        record_answer(&ws, &question, "Minimal").unwrap();
        let asks = |f: &[FeedItem]| f.iter().filter(|i| matches!(i, FeedItem::Ask { request, answer: Some(a) } if request.id == id && a == "Minimal")).count();
        assert_eq!(asks(&load(&ws)), 1, "kept with its answer");
        record_answer(&ws, &question, "Minimal").unwrap();
        assert_eq!(asks(&load(&ws)), 1, "not twice");
        // One from a newer Craft Anything is shown as far as we can, never written over.
        let newer = br#"{"version":99,"items":[{"User":"From the future"}],"extra":1}"#;
        std::fs::write(ws.root.join(FEED_FILE), newer).unwrap();
        assert!(save(&ws.root, &[FeedItem::User(UserItem::Text("x".into()))]).is_err());
        assert_eq!(std::fs::read(ws.root.join(FEED_FILE)).unwrap(), newer);
    }
}
