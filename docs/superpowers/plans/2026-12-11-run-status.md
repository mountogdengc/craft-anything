# Run Status Implementation Plan

> Execute inline with superpowers:executing-plans; one independent whole-branch review.

**Goal:** Adapt #2849 and #2901 without changing planning or persistence semantics.
**Architecture:** UI presentation reads existing card state; shared activity helpers format
statuses; CLI consumes them; ACP core buffers thought fragments. Preserve fork-owned seams.
**Tech Stack:** Safe Rust and current dependencies.
**Spec:** ../specs/2026-12-11-run-status.md

## Global constraints

Keep manifest 6/feed 5/planning 1 and existing AgentEvent fields. No dependencies, unsafe,
new tools, backend discovery or spending changes. Required planning, strict Incomplete,
two-turn no-write, human approval guards, inherited modes and locked saves remain intact.
Use the clean isolated checkout and its own existing Cargo target cache; primary files stay intact.
Validation is scoped; no full workspace suite or live service/desktop acceptance.

## Review focus

- A card before its ToolStarted event must say what waits (UI card-title regression).
- Answered cards must not leave stale waiting labels (UI state transition regression).
- Program stderr between text fragments must close stdout first (CLI output regression).
- ACP unfinished or newline-free thought must flush on stop/turn/exit, not disappear or grow
  forever (ACP transition and long-thought regressions).
- Existing agent approval refusal, native planning and locked answer writes must survive
  nearby adaptations (scoped preservation groups and unchanged-writer diff check).

## Task 1: waiting status

Files: crates/ui-egui/src/project.rs, i18n/awaiting.txt, tests/smoke.rs.
Interface: retain now_words(app: &CraftApp, now: &ActivityNow) -> Option<String>.
- [x] Run existing activity smoke baseline. Extend it for card-before-action, held action,
  answered card and Unicode bound; observe failures with old now_words.
- [x] Give unanswered cards precedence; share truncation for action/card labels and add
  the translation key. Run the focused smoke and relevant label tests, then commit.

## Task 2: CLI/activity/ACP progress

Files: crates/ai/src/rebuild/activity.rs, cli_agents/acp.rs;
apps/craft-anything-cli/src/rebuild_cmd.rs.
Interfaces: activity::agent_line(&AgentEvent) -> Option<(LineKind,String)> and
activity::logged(&str) -> String; show_agent(event, out, err, line_open) -> io::Result<()>;
ACP think(&mut self, &str) -> Vec<Out>, end_thought(&mut self) -> Vec<Out>.
- [x] Add CLI output and ACP fragment regressions; expose existing CLI selected-event
  behavior as an injectable formatter for a behavioral baseline. Observe dropped status,
  stderr and fragmented-thought failures before the fixes.
- [x] Share scrubbed/bounded activity wording without newer event variants. Route CLI
  status/turn/output events through it, warn once on output error, keep approval dispatch.
- [x] Add ACP thought buffer (2000-byte flush threshold); flush remainder at transitions,
  cancel and process exit, retaining with_deep propagation. Test failed writes and quiet events.
- [x] Run CLI units and activity/ACP groups to green, then commit.

## Task 3: preservation and delivery

- [x] Build CLI helper; run affected CLI, activity/ACP, UI status/smoke and planning parity
  groups plus engine feed/workspace/planning integrations and two-turn Windows regression.
- [x] Desktop build, affected-crate strict Clippy, fmt, layers, locks, secrets; no wasm
  repeat because L0–L2 remain unchanged and no tool/schema generation changes are needed.
- [x] One independent full-branch review. Resolve important findings in one RED-to-GREEN pass.
- [x] Update roadmap/STATUS/pitfalls if warranted and local devlog. Commit, push named branch
  for delivery. Open a draft PR into main, leave it unmerged, and report exact scope and omissions.

## Execution record

Approved two-fix design from the preceding upstream review; no new product decision is open.
Execute inline as in the earlier approved batches. Windows PowerShell result logs replace
the skill's shell-only ledger helpers. Task 1 and 2 share no implementation interfaces.
Task 2's activity helper is consumed by its CLI formatter. Task 3 verifies preservation.
The sibling craftrules AGENTS.md is absent, as in earlier batches.

### Execution evidence

Task 1: baseline activity smoke passed. The extended card-before-action smoke and Unicode
waiting-card unit failed with the old status function, then passed with unanswered-card
precedence. The integration additionally verifies held actions and answered-card recovery.
An extra render after removing a temporary card fixes stale test click coordinates; no
production timing or readiness change was needed. An upstream-only submission field was
removed from the test fixture to retain this fork's card format.

Task 2: exposing the original CLI selected-event formatter provided a behavioral baseline:
three tests failed for dropped status/turn-end/stderr and absent scrubbed status output.
ACP tests failed for fragment-per-status behavior and lack of a buffered remainder. Shared
activity wording, CLI routing and ACP buffering made these pass. Existing builder text,
quiet events, output-error returns and long Unicode thought preservation also pass.
Use current event token totals: upstream's newer usage fields are outside this batch.

Same-project ACP implementation hunks were adapted without substituting the whole file;
the earlier with_deep propagation and CLI human-approval guard remain unchanged. Python
text-mode patch stdin changed newlines on Windows; binary patch bytes resolved the mismatch.
PowerShell logs provide the ledger for the shell-only skill helpers on this host.

Task 3: final scoped validation passed 331 distinct Windows tests with zero ignored. See STATUS for groups, checks and omissions. Independent review findings and any follow-ups are recorded in the PR. Delivery target is a draft PR into main, not a merge.

### Independent review resolution

Four Important findings were fixed in one regression-backed pass. External answers now
arrive on the throttled project worker and only fill matching unanswered cards; stale job
and project results are rejected. Live stream contents and locked writers remain unchanged.
CLI workflow events use fallible writers, and one best-effort warning avoids the logger's
own closed-stream risk. ACP thoughts are parsed in one pass with byte/character bounds;
program stderr flushes preceding thought under the same lock. Review regressions failed
before those fixes and passed afterward; the final affected suite was rerun.

Deferred minor: empty TextDelta may add a harmless blank line before a status; the roadmap
records this separately. Live providers/interactive desktop/Unix remain outside validation.
No second review was dispatched; regression results and the final scoped suite verify fixes.
