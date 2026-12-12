# Backend Settings Stability Implementation Plan

> Execute inline with superpowers:executing-plans; one independent whole-branch review.

**Goal:** Newer settings choices survive out-of-order workers; Start uses confirmed roles.
**Architecture:** One typed, ordered backend snapshot for refresh/model results. Queue role
choices on the UI controller, save through the existing hub API, and gate the current Start
entry point before its existing native planning/build path. Do not substitute whole files.
**Tech Stack:** Safe Rust and current dependencies.
**Spec:** ../specs/2026-12-11-backend-settings.md

## Global constraints

No dependencies/unsafe/tool/schema changes or agent rediscovery. Keep manifest 6/feed 5/
planning 1, native planning readiness, strict Incomplete, two-turn no-write, human approval,
run mode and environment-key handling. Keep locked writers and answer-only updates unchanged.
Reuse the clean isolated checkout and its own Cargo target cache; primary files stay intact.
Only affected checks and direct preservation seams; no full workspace/live service/desktop run.

## Review focus

- A refresh delivered after a newer model save must not restore old model/context settings.
- An old model-save result must not stop or clear the latest save's controls.
- Multiple role clicks while one save runs must serialize and keep the latest per role.
- Start during a save must launch once only after confirmation; any failed role save must
  cancel the deferred start, preserve the Make draft and surface its error.
- Reads predating successful/failed role saves must not reset the selected builder/extractor;
  normal planning preparation, live answer patching and locked writers remain authoritative.

## Task 1: ordered settings and confirmed role choices

Files: crates/ui-egui/src/lib.rs, builders.rs, project.rs, jobs.rs;
settings_ui.rs/headless_parity.rs/smoke.rs only as required by focused fixtures and call sites.
Interfaces: BackendSnapshot with read/backends/builder/extractor/options/replaced fields;
read_backends(&AiHub) -> BackendSnapshot and backends(&AiHub) -> Done. Shared application
gate apply_backends(snapshot, job, roles_saved) -> bool. Queue roles through existing
set_role; roles_saved_next/roles_saving manage in-flight state and deferred MakeDraft.
Jobs::next_id provides a floor for stale role reads. Model-save jobs are tracked per backend.

- [x] Run an existing model/options headless baseline. Add controlled result-order and role/
  Start regressions, with valid fixtures for the old interface; observe behavioral failures.
- [x] Introduce the typed snapshot and common result-order gate. Model/option jobs return
  snapshots and only the matching save clears its busy state. Keep key-result guards intact.
- [x] Queue/deduplicate role choices, saving one at a time. Gate start_make before build
  preparation, resume exactly once after confirmation, and cancel a deferred start on failure.
- [x] Ignore role values from reads started below the completed-save job floor. Exercise
  newer/older snapshots, save failures, choice replacement and planning entry with stand-ins.
- [x] Run affected regressions to green and commit the implementation.

## Task 2: preservation, review and draft PR

- [x] Run backend/model/role/headless smoke groups and affected Start tests, plus planning
  view/parity, required readiness/no-write, live answer refresh and locked feed/workspace seams.
- [x] CLI/desktop builds as required, strict touched-crate Clippy, fmt, layers, locks, secrets;
  no repeated wasm/generators unless L0-L2 or tool/schema definitions change.
- [x] One independent whole-branch review; fix important findings in one RED-to-GREEN pass.
- [x] Update roadmap/STATUS/pitfalls as needed and local devlog. Commit and push named branch,
  then open a draft PR into main; leave it unmerged and report exact validation omissions.

## Execution record

The user's go-ahead approves the preceding settings-stability design and explicitly excludes
agent rediscovery. Implementation is inline, as in earlier batches; shell-only ledger helpers
are replaced by PowerShell command/result logs on this Windows host. These settings changes
share result/job ordering, so they are one cohesive implementation task rather than separate
concurrent edits to the same controller. The sibling craftrules AGENTS.md remains absent.

Task 1 evidence: original model picker smoke passed; nine ordering/role unit failures and both deferred-Start failures were observed before implementation. The role-floor guard was temporarily backed out to prove its regression, then restored. Four additional fork handoff regressions exposed edited drafts, checked/refused pictures and queued role display reverting; all pass after adaptation. Focused groups: 14 backend, 2 picture, 2 Start and 6 parity tests pass. Snapshot model/options/roles come from one hub configuration view. Native writer and planning implementations are unchanged.

Task 2 evidence: 224 distinct scoped tests pass; one existing live-clipboard test is ignored.
Desktop build, strict UI all-target Clippy, fmt/layers/locks/secrets pass. CLI source was not
changed, so its helper build was not repeated. No L0-L2/tool/schema changes require wasm or
generators. The one independent whole-branch review found six important issues: stale role
confirmation before Start, concurrent model writes, removed-backend false success, pending
role indicators, dropped unattempted roles after failure, and competing picture/role Start
handoffs. Six regressions reproduced them; fixes pass the focused 20-test backend group and
the affected preservation checks. A corrected helper drains hidden workers too; backing out
the removed-backend check demonstrated a real behavioral failure, then passed restored.
The parity inventory excludes immutable queries and crate-visible helpers consistently with
its existing scanner; its two new scanned private helpers have plumbing rows. No re-review
or full workspace/live/native Unix/manual desktop acceptance was run. Documentation and the
review fix commit are delivered on the named branch in a draft PR, left unmerged.

2026-12-12 premerge review: one important catalog/context overlap finding. Both catalog
selection and context writes now share the same backend queue, retaining captured-context
validation. Three regressions failed before the fix and passed afterward: both overlap
directions and removed catalog backend. Agent default selection avoids live catalog I/O.
Fresh final validation: 122 scoped tests, zero ignored; desktop, strict UI Clippy, fmt,
layers, locks and source secrets pass. No new dependencies, writers, planning or formats.
The user authorized review and merge of PR #11; this finding is fixed in that PR before
squash merge. Agent rediscovery remains discussion only and unclaimed.
