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
- [ ] Run existing activity smoke baseline. Extend it for card-before-action, held action,
  answered card and Unicode bound; observe failures with old now_words.
- [ ] Give unanswered cards precedence; share truncation for action/card labels and add
  the translation key. Run the focused smoke and relevant label tests, then commit.

## Task 2: CLI/activity/ACP progress

Files: crates/ai/src/rebuild/activity.rs, cli_agents/acp.rs;
apps/craft-anything-cli/src/rebuild_cmd.rs.
Interfaces: activity::agent_line(&AgentEvent) -> Option<(LineKind,String)> and
activity::logged(&str) -> String; show_agent(event, out, err, line_open) -> io::Result<()>;
ACP think(&mut self, &str) -> Vec<Out>, end_thought(&mut self) -> Vec<Out>.
- [ ] Add CLI output and ACP fragment regressions; expose existing CLI selected-event
  behavior as an injectable formatter for a behavioral baseline. Observe dropped status,
  stderr and fragmented-thought failures before the fixes.
- [ ] Share scrubbed/bounded activity wording without newer event variants. Route CLI
  status/turn/output events through it, warn once on output error, keep approval dispatch.
- [ ] Add ACP thought buffer (2000-byte flush threshold); flush remainder at transitions,
  cancel and process exit, retaining with_deep propagation. Test failed writes and quiet events.
- [ ] Run CLI units and activity/ACP groups to green, then commit.

## Task 3: preservation and delivery

- [ ] Build CLI helper; run affected CLI, activity/ACP, UI status/smoke and planning parity
  groups plus engine feed/workspace/planning integrations and two-turn Windows regression.
- [ ] Desktop build, affected-crate strict Clippy, fmt, layers, locks, secrets; no wasm
  repeat because L0–L2 remain unchanged and no tool/schema generation changes are needed.
- [ ] One independent full-branch review. Resolve important findings in one RED-to-GREEN pass.
- [ ] Update roadmap/STATUS/pitfalls if warranted and local devlog. Commit, push named branch
  and open a draft PR into main. Leave it unmerged; report exact scope and omissions.

## Execution record

Approved two-fix design from the preceding upstream review; no new product decision is open.
Execute inline as in the earlier approved batches. Windows PowerShell result logs replace
the skill's shell-only ledger helpers. Task 1 and 2 share no implementation interfaces.
Task 2's activity helper is consumed by its CLI formatter. Task 3 verifies preservation.
The sibling craftrules AGENTS.md is absent, as in earlier batches.
