# Backend settings stability

Approved by the user on 2026-12-11 after the upstream batch review. Adapt same-project
upstream #1721 (c71cef7d), model/option snapshot ordering (25de66b0), queued role saves and
Start waiting (e0ac49c7), and stale role-read protection (4edd6c87). Agent rediscovery #2848
is explicitly deferred.

Newer background settings results win over older snapshots. Model and model-option saves
participate in the same ordering as settings refreshes, retaining successful choices and
restoring controls correctly after failure. An older job must not clear a newer save's busy
state or overwrite a newer model/context choice.

Builder/extractor choices save one job at a time, keeping the latest queued choice for each
role. A quick Start waits until those choices are confirmed saved, then starts once with the
confirmed builder. A failed save prevents that deferred build, keeps the person's Make draft
and reports the failure. A read begun before a role save finished cannot overwrite the
confirmed role, including the read after a failed save. Normal Start still enters required
planning preparation; no resume/completion shortcut is introduced.

Keep slow hub reads/saves on workers. Preserve this fork's environment-key handling, human
approval guards, run-mode propagation, live-answer refresh and native planning extension.
Keep manifest/feed locks, answer-only updates and formats (manifest 6, feed 5, planning 1).
No dependency, unsafe, tool/schema, spending-limit or agent-rediscovery changes.

Validate controlled out-of-order result delivery, serialized role writes, deferred Start and
save failure with headless UI/engine stand-ins. Scope checks to changed behavior and directly
affected planning/save seams. No full workspace suite, live providers/agents, user projects,
desktop automation, release packaging or native Unix acceptance.

Preservation detail: an edited Make draft cancels a deferred Start. Checked pictures update the captured role-waiting draft; refused pictures cancel it. Intermediate role results retain the latest queued dropdown choice while that choice saves. Read related model/options/role values from the same hub configuration view.

Review adaptation: serialize/coalesce model and option writes per backend, report a removed
backend as failure, and save one queued role per worker so an invalid choice cannot discard
another. Keep pending role indicators separate from confirmed builder/extractor values. If
a role-save result is older than the latest snapshot, wait for a tracked authoritative read
before resuming Start. A role failure cancels every pending Start handoff. Preserve existing
cross-client hub semantics; broader configuration concurrency is outside this UI batch.

Premerge adaptation: catalog-backed agent selections share the per-backend model/context
queue. Preserve the original captured ModelContext for validation at execution time; a
stale queued picker fails rather than rebasing its selection silently. Removed catalog
backends report failure. No change to agent discovery or the underlying hub APIs.
