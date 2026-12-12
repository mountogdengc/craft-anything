//! `rebuild`: the whole study → build → check workflow, headless. Questions and approvals are
//! answered on the terminal, or automatically with `--unattended` (first choice; approvals are
//! refused, so nothing outside the project happens without a person).

use crate::{Cli, INTERRUPTED, make_engine};
use clap::Args;
use craft_anything_ai::rebuild::{self, RebuildRun, RunEvent, RunOptions};
use craft_anything_ai::{AgentEvent, AiHub, BackendKind};
use craft_anything_engine::inbox::{Answer, Request, RequestKind};
use craft_anything_engine::workspace::Workspace;
use craft_anything_evidence::ToolError;
use std::io::{BufRead as _, Write as _};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Debug, Args)]
pub struct RebuildArgs {
    /// A web address, an absolute path to an app, game or file, or `-` for none.
    pub target: String,
    /// What to make, in your words.
    pub request: String,
    /// Where the new project folder goes (default: the projects folder from settings).
    #[arg(long, conflicts_with = "project_folder")]
    pub projects_dir: Option<PathBuf>,
    /// Start the new project in this folder itself (it's added to the project list). If it
    /// already has files, --existing says what they are.
    #[arg(long, conflicts_with = "continue_in")]
    pub project_folder: Option<PathBuf>,
    /// With --project-folder that has files: `edit` (they're the app, edited in place) or
    /// `start-from` (material to start from; the app is built in app/ beside them).
    #[arg(long, requires = "project_folder", value_parser = ["edit", "start-from"])]
    pub existing: Option<String>,
    /// Continue an existing project folder; the request becomes a follow-up message.
    #[arg(long)]
    pub continue_in: Option<PathBuf>,
    /// With --continue-in: carry on where the project's last run stopped (paused, or the app or
    /// the computer stopped); the request is ignored.
    #[arg(long, requires = "continue_in")]
    pub resume: bool,
    /// The coding agent to use (an enabled backend name from `ai list`, or an installed agent
    /// such as `Claude Code`).
    #[arg(long)]
    pub backend: Option<String>,
    /// Refinement rounds after the first build.
    #[arg(long, default_value_t = 2)]
    pub rounds: u32,
    /// Answer questions with the first choice and refuse approvals, without asking.
    #[arg(long)]
    pub unattended: bool,
    /// What to build with: an engine (unity, unreal, godot, rust) or a stack's full name.
    /// New projects only; otherwise it's chosen from the request and target.
    #[arg(long)]
    pub build_with: Option<String>,
    /// Let the builder generate pictures and 3D models for a new game (needs a fal.ai key; paid
    /// within the project's asset budget). Change it later with `project-assets-allow`.
    #[arg(long)]
    pub generate_assets: bool,
}

pub fn rebuild(cli: &Cli, a: &RebuildArgs) -> u8 {
    match run(cli, a) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "rebuild: {}", e.message);
            if let Some(r) = e.remediation {
                let _ = writeln!(std::io::stderr(), "  {r}");
            }
            1
        }
    }
}

/// Add the agent app this run asks for, or the first one found when no enabled AI can build.
fn ensure_agent(hub: &AiHub, requested: Option<&str>) -> Result<(), ToolError> {
    let configured = hub.backends();
    // An enabled backend can build, so a run that names none needs no agent app.
    if requested.is_none() && configured.iter().any(|b| b.enabled) {
        return Ok(());
    }
    // A name that is configured is left alone (including a backend that is off): don't add a
    // second one under the same name; the run itself refuses a backend that is off.
    if requested.is_some_and(|name| configured.iter().any(|b| b.name == name)) {
        return Ok(());
    }
    // An explicit name may be an installed agent that isn't added yet: add only that one. With no
    // name, add the first agent found.
    if let Some(d) = hub.detect().into_iter().find(|d| d.suggestion.kind == BackendKind::AgentCli && requested.is_none_or(|name| d.suggestion.name == name)) {
        let _ = writeln!(std::io::stderr(), "Using {} ({}).", d.suggestion.name, d.reason);
        hub.add_backend(d.suggestion, None)?;
    }
    Ok(())
}

fn run(cli: &Cli, a: &RebuildArgs) -> Result<bool, ToolError> {
    let engine = make_engine(None, cli.deep_for_run())?;
    let hub = AiHub::new(engine.clone());
    // Before the build starts, while no session lock is held (#1225).
    if let Err(e) = hub.ensure_session_id() {
        log::warn!("couldn't save the OpenCode Go session id: {e}");
    }
    if a.build_with.is_some() && a.continue_in.is_some() {
        return Err(ToolError::invalid("--build-with is for new projects; a project keeps the stack it was built with.")
            .with_remediation("Leave out --build-with, or start a new project."));
    }
    if a.generate_assets && a.continue_in.is_some() {
        return Err(ToolError::invalid("--generate-assets is for new projects.").with_remediation("Use project-assets-allow for an existing project."));
    }
    ensure_agent(&hub, a.backend.as_deref())?;
    // Refuse an unknown or switched-off name before opening or making a project: a command that
    // can't build must not leave a new folder behind.
    if let Some(name) = a.backend.as_deref() {
        rebuild::builder_backend(&hub.config(), Some(name))?;
    }
    let (ws, message) = match &a.continue_in {
        Some(dir) => (Workspace::open(&std::path::absolute(dir).map_err(|e| ToolError::io(dir.display(), e))?)?, (!a.resume).then(|| a.request.clone())),
        None => {
            use craft_anything_ai::rebuild::project::Place;
            use craft_anything_engine::workspace::ExistingFiles;
            let settings = engine.session().settings.clone();
            let existing = a.existing.as_deref().map(|e| if e == "edit" { ExistingFiles::Edit } else { ExistingFiles::StartFrom });
            let folder = a.project_folder.as_deref().map(std::path::absolute).transpose().map_err(|e| ToolError::io("--project-folder", e))?;
            let place = match (&folder, &a.projects_dir) {
                (Some(f), _) => Place::At(f, existing),
                (None, Some(d)) => Place::In(d),
                (None, None) => Place::Projects,
            };
            let agent = std::env::var_os(craft_anything_engine::AGENT_ENV).is_some();
            if agent && a.generate_assets {
                let _ = writeln!(
                    std::io::stderr(),
                    "craft-anything-cli: --generate-assets is ignored for an agent command; only the person can enable generated assets. The new project starts with them off."
                );
            }
            let generate_assets = a.generate_assets && !agent;
            let ws = rebuild::project::new_project(&settings, &a.target, &a.request, place, a.build_with.as_deref(), generate_assets, a.backend.as_deref())?;
            if folder.is_some() {
                engine.session().remember_project(&ws.root)?;
            }
            (ws, None)
        }
    };
    crate::out(&format!("Project: {}", ws.root.display()));
    // The saved builder may be off or gone; say who builds once the run has started, so a failed
    // start doesn't claim an AI that never ran.
    let replacement = rebuild::builder_replacement(&hub.config(), &ws, a.backend.as_deref());
    // A follow-up shows in the project's feed as the person typed it.
    let shown = message.clone();
    let good_enough = engine.session().settings.build.good_enough;
    let opts = RunOptions {
        backend: a.backend.clone(),
        message,
        shown,
        continuing: a.resume,
        max_rounds: a.rounds,
        good_enough,
        beginner: !cli.json,
        clean_room: Some(engine.session().clean_room()),
        ..RunOptions::default()
    };
    let mut run = RebuildRun::start(&hub, ws, opts)?;
    if let Some(replacement) = replacement {
        let _ = writeln!(std::io::stderr(), "{}", rebuild::replaced_builder_notice(&replacement.saved, &replacement.used));
    }
    let mut ok = false;
    let mut line_open = false;
    let mut print_failed = false;
    loop {
        if INTERRUPTED.load(Ordering::SeqCst) {
            run.stop();
        }
        for e in run.poll() {
            report_event(&e, &mut std::io::stdout().lock(), &mut std::io::stderr().lock(), &mut line_open, &mut print_failed);
            match e {
                RunEvent::Ask(r) => {
                    if let Some(answer) = answer_request(crate::caller(), &r, a.unattended, prompt_answer) {
                        run.answer(&r.id, &answer)?;
                    } else {
                        crate::out(&format!("Approval {} waits for the person in the app or another CLI. This agent command cannot answer it.", r.id));
                    }
                }
                RunEvent::Finished { ok: finished, .. } => ok = finished,
                _ => {}
            }
        }
        if !run.is_running() && run.poll().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::io::stdout().flush();
    Ok(ok)
}

fn report_event(e: &RunEvent, out: &mut impl std::io::Write, err: &mut impl std::io::Write, line_open: &mut bool, failed: &mut bool) {
    if let Err(error) = show_event(e, out, err, line_open)
        && !std::mem::replace(failed, true)
    {
        let _ = writeln!(err, "craft-anything-cli: couldn't print the run's progress: {error}");
    }
}

fn show_event(e: &RunEvent, out: &mut impl std::io::Write, err: &mut impl std::io::Write, line_open: &mut bool) -> std::io::Result<()> {
    if let RunEvent::Agent(agent) = e {
        return show_agent(agent, out, err, line_open);
    }
    end_line_in(out, line_open)?;
    match e {
        RunEvent::Step { step, text } => writeln!(out, "[{}] {text}", step.label())?,
        RunEvent::Note { shown, .. } => writeln!(out, "  + {shown}")?,
        RunEvent::Checked(c) => match c.similarity {
            Some(s) => writeln!(out, "[Check {}] {s:.0}% alike — {}", c.round, c.note)?,
            None => writeln!(out, "[Check {}] {}", c.round, c.note)?,
        },
        RunEvent::Preview(url) => writeln!(out, "Preview: {url}")?,
        RunEvent::Finished { ok, message, paused } => {
            if *ok {
                writeln!(out, "Done. {message}")?;
            } else if *paused {
                writeln!(out, "{message}")?;
            } else {
                writeln!(out, "Stopped: {message}")?;
            }
        }
        RunEvent::Ask(_) | RunEvent::Agent(_) => {}
    }
    out.flush()
}

fn show_agent(e: &AgentEvent, out: &mut impl std::io::Write, err: &mut impl std::io::Write, line_open: &mut bool) -> std::io::Result<()> {
    match e {
        AgentEvent::TextDelta { text } => {
            write!(out, "{text}")?;
            *line_open = !text.ends_with('\n');
        }
        AgentEvent::ToolStarted { tool, input, .. } => {
            end_line_in(out, line_open)?;
            writeln!(out, "  · {}", rebuild::activity::describe(tool, input, &[]).words())?;
        }
        AgentEvent::Error { message, remediation, log } => {
            end_line_in(out, line_open)?;
            writeln!(out, "  ! {message}")?;
            if let Some(r) = remediation {
                writeln!(out, "{r}")?;
            }
            if let Some(l) = log {
                writeln!(out, "  log: {}", l.display())?;
            }
        }
        _ => match rebuild::activity::agent_line(e).map(|(kind, words)| (kind, rebuild::activity::logged(&words))) {
            Some((_, line)) if line.is_empty() => {}
            // A program's own stderr goes on stderr, on a line of its own where both reach one
            // terminal.
            Some((rebuild::activity::LineKind::Output, line)) => {
                end_line_in(out, line_open)?;
                out.flush()?;
                writeln!(err, "{line}")?;
            }
            Some((_, line)) => {
                end_line_in(out, line_open)?;
                writeln!(out, "  - {line}")?;
            }
            None => {}
        },
    }
    out.flush()
}

fn end_line_in(out: &mut impl std::io::Write, open: &mut bool) -> std::io::Result<()> {
    if *open {
        writeln!(out)?;
        *open = false;
    }
    Ok(())
}

fn answer_request(caller: craft_anything_engine::Caller, request: &Request, unattended: bool, prompt: impl FnOnce(&Request) -> Answer) -> Option<Answer> {
    if !request.answerable_by(caller) {
        return None;
    }
    Some(if unattended { auto_answer(request) } else { prompt(request) })
}

fn auto_answer(r: &Request) -> Answer {
    match r.kind {
        RequestKind::Question => {
            crate::out(&format!("? {} → {} (unattended)", r.title, r.choices.first().map(String::as_str).unwrap_or("no preference")));
            Answer {
                choice: r.choices.first().cloned(),
                text: r.choices.is_empty().then(|| "No preference; use your best judgement.".to_string()),
                ..Default::default()
            }
        }
        RequestKind::Approval => {
            crate::out(&format!("? {} → refused (unattended)", r.title));
            Answer { allow: Some(false), text: Some("Unattended run: actions outside the project aren't allowed.".into()), ..Default::default() }
        }
    }
}

fn read_line() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
    s.trim().to_string()
}

fn prompt_answer(r: &Request) -> Answer {
    crate::out(&format!("\n? {}", r.title));
    if !r.detail.is_empty() {
        crate::out(&format!("  {}", r.detail.lines().take(12).collect::<Vec<_>>().join("\n  ")));
    }
    match r.kind {
        RequestKind::Question => {
            for (i, c) in r.choices.iter().enumerate() {
                crate::out(&format!("  {}) {c}", i + 1));
            }
            let _ = write!(std::io::stdout(), "Your answer (number or text): ");
            let _ = std::io::stdout().flush();
            let line = read_line();
            match line.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| r.choices.get(i)) {
                Some(c) => Answer { choice: Some(c.clone()), ..Default::default() },
                None => Answer { text: Some(line), ..Default::default() },
            }
        }
        RequestKind::Approval => {
            let _ = write!(std::io::stdout(), "Allow? [y]es / [a]lways for this project / [n]o: ");
            let _ = std::io::stdout().flush();
            let line = read_line().to_lowercase();
            Answer { allow: Some(line.starts_with('y') || line.starts_with('a')), always: line.starts_with('a'), ..Default::default() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_anything_engine::Caller;

    fn shown(events: &[AgentEvent]) -> (String, String) {
        let (mut out, mut err, mut open) = (Vec::new(), Vec::new(), false);
        for event in events {
            show_agent(event, &mut out, &mut err, &mut open).unwrap();
        }
        (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn review_closed_progress_streams_survive_later_workflow_events_and_warn_once() {
        struct Closed;
        impl std::io::Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let events = [
            RunEvent::Agent(AgentEvent::Status { text: "Starting".into() }),
            RunEvent::Step { step: craft_anything_engine::workspace::Step::Build, text: "Building".into() },
            RunEvent::Finished { ok: false, message: "Incomplete".into(), paused: false },
        ];
        let (mut err, mut open, mut failed) = (Vec::new(), false, false);
        for event in &events {
            report_event(event, &mut Closed, &mut err, &mut open, &mut failed);
        }
        assert!(failed);
        let notice = String::from_utf8(err).unwrap();
        assert_eq!(notice.lines().count(), 1, "the warning is visible once without depending on a logger");
        assert!(notice.contains("couldn't print"));
        for event in &events {
            report_event(event, &mut Closed, &mut Closed, &mut open, &mut false);
        }
    }

    #[test]
    fn progress_status_and_turn_end_are_printed_as_log_lines() {
        let events = [
            AgentEvent::TextDelta { text: "Looking at it".into() },
            AgentEvent::Status { text: "Checking\nnext step".into() },
            AgentEvent::TurnDone { backend: "B".into(), input_tokens: 5, output_tokens: 7, cost_usd: Some(3.0), cost_is_estimate: true },
        ];
        assert_eq!(shown(&events), ("Looking at it\n  - Checking next step\n  - The builder's turn ended (5 tokens in, 7 out)\n".into(), String::new()));
    }

    #[test]
    fn progress_program_stderr_closes_stdout_and_remains_separate() {
        let events = [AgentEvent::TextDelta { text: "Half".into() }, AgentEvent::Output { text: "warning: slow disk".into() }];
        assert_eq!(shown(&events), ("Half\n".into(), "warning: slow disk\n".into()));
    }

    #[test]
    fn progress_builder_text_and_quiet_events_keep_their_behavior() {
        assert_eq!(
            shown(&[AgentEvent::TextDelta { text: "Built ".into() }, AgentEvent::TextDelta { text: "it.\nDone".into() }]),
            ("Built it.\nDone".into(), String::new())
        );
        assert_eq!(
            shown(&[
                AgentEvent::ToolFinished { call_id: "1".into(), tool: "Read".into(), ok: false, summary: "no file".into(), evidence_id: None },
                AgentEvent::ConsentNeeded { call_id: "2".into(), tool: "Bash".into(), title: "Run it".into(), explanation: String::new() },
                AgentEvent::Status { text: "  ".into() },
            ]),
            (String::new(), String::new())
        );
    }

    #[test]
    fn progress_status_is_scrubbed_and_bounded_before_terminal_output() {
        let secret = "sk-test-abcdefghijklmnopqrstuvwxyz";
        let (out, err) = shown(&[AgentEvent::Status { text: format!("key {secret} {}", "界".repeat(700)) }]);
        assert!(!out.contains(secret));
        assert!(out.starts_with("  - key "));
        assert!(out.ends_with("…\n"));
        assert!(out.chars().count() <= 606);
        assert!(err.is_empty());
    }

    #[test]
    fn progress_output_errors_are_returned_without_panicking() {
        struct Closed;
        impl std::io::Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let result = show_agent(&AgentEvent::Status { text: "Checking".into() }, &mut Closed, &mut Vec::new(), &mut false);
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn review_agent_rebuilds_leave_approvals_for_the_person() {
        for caller in [Caller::Agent, Caller::Mcp, Caller::Cli, Caller::Ui] {
            for unattended in [false, true] {
                for kind in [RequestKind::Approval, RequestKind::Question] {
                    let request = Request {
                        id: "waiting-1".into(),
                        kind,
                        title: "Choose".into(),
                        detail: String::new(),
                        choices: vec!["Blue".into()],
                        allow_text: true,
                        action: None,
                        created_ms: 0,
                    };
                    let prompted = std::cell::Cell::new(false);
                    let answer = answer_request(caller, &request, unattended, |_| {
                        prompted.set(true);
                        Answer { allow: Some(true), always: true, ..Default::default() }
                    });
                    let forbidden = matches!(caller, Caller::Agent | Caller::Mcp) && kind == RequestKind::Approval;
                    assert_eq!(answer.is_none(), forbidden, "{caller:?} {kind:?} unattended={unattended}");
                    assert_eq!(prompted.get(), !forbidden && !unattended);
                }
            }
        }
    }
}
