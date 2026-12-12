# Approval waiting status and CLI progress

The user approved adapting upstream #2849 and #2901 on 2026-12-11.
An unanswered question/approval card takes precedence over the current/last action label:
show Waiting for your answer with the current action, or the card title if no action is
recorded yet. Answered cards restore normal activity labels. Preserve bounded Unicode text.

CLI rebuilds show status and turn-end events using the activity log's scrubbed, bounded
wording. Program stderr stays on stderr and closes any open builder line first; builder
text streams unchanged. Tool results and internally answered consent events stay log-only.
A failed agent-event write is reported once and does not stop the build. ACP thought chunks
become complete status lines, with unfinished text flushed on a different event, stop, turn
end or process exit. A long unbroken thought is bounded at 2000 bytes before flushing.

Use our existing AgentEvent shape and exact token counts; do not import newer usage or cost
fields. Native planning remains authoritative, required readiness/strict Incomplete outcomes
and the two-turn no-write rule remain intact. Keep PR #9's human approval and inherited-mode
guards. Keep manifest/feed locks, answer-only updates and state formats unchanged (manifest 6,
feed 5, planning 1). No dependencies, unsafe code, new tools, backend discovery or spending work.

Validate affected UI labels, CLI output, ACP state transitions, shared activity and directly
affected planning/persistence seams. Use headless tests and stand-ins; no full workspace suite,
live paid providers, live agent services, user projects or desktop automation.

Review requirements: reconcile confirmed cross-client answers by ID on the existing background reader, without replacing live text or changing writers. Keep polling pending cards, reject stale jobs/projects, and never clear an answer by absence. Use fallible workflow/prompt output with one best-effort warning. Process thought chunks in one pass, respecting both the 2000-byte and existing 600-character display bounds; flush before program stderr. The empty-delta blank-line minor is deferred in the roadmap.
