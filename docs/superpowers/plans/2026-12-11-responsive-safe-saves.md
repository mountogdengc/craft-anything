# Responsive projects and safe saves implementation plan

> For agentic workers: use superpowers:executing-plans for this approved batch.

**Goal:** Backport conversation responsiveness and reliable project saves without weakening planning.
**Architecture:** Retain current layer boundaries and dependency versions; adapt the upstream fixes.
**Tech stack:** Safe Rust, egui 0.36, existing versioned stores and bounded file locks.
**Spec:** ../specs/2026-12-11-responsive-safe-saves.md

## Constraints and review focus

Preserve planning preparation, required readiness, independent revision and format migrations.
Test long histories with changing/folded rows, narrow/high-zoom composer visibility, concurrent
person/run saves, unreadable or future manifests, lock timeout and linked reserved folders.
No full workspace suite by default; no live user projects or host desktop testing.

## Tasks

- [x] Claim and publish this batch before implementation.
- [x] Add the targeted UI and manifest regression tests; observe baseline failures.
- [x] Adapt settled-row caching and bounded feed/composer viewports in ui-egui.
- [x] Serialize manifest save/person updates using a reserved bounded file lock, reread under
      lock, refuse unreadable/newer state and retain approval-save failure notices.
- [x] Verify affected engine/UI tests and directly affected AI/MCP dependencies; run planning
      storage/session/readiness regressions, relevant Clippy, formatting, layers, locks, secrets.
- [x] Review the whole branch, resolve findings, update STATUS/roadmap and prepare a draft PR.

## Execution record

The work uses an isolated checkout and its own target directory. Only unchanged third-party
artifacts may seed the build cache; every workspace package is rebuilt from this checkout.


### Completed implementation and validation (2026-12-11)

Adapted upstream PRs #2449 (including row identity correction), #2474, #2863 and #2909.
No framework or dependency versions changed; the existing Unix nix dependency enables its fs
feature for safe directory-relative lock opens. No planning store/schema/workflow hooks changed.
Manifest format remains 6, feed format 5 and planning state 1. Required preparation/readiness,
strict Incomplete verdicts, copied capture modes and the text-tool rejection fix remain intact.

The first cache measurements proved unstable under navigation. Settled rows now require two
consistent heights and content identities; keyboard/selection/accessibility paths keep full
rendering. The prompt footer reserves Send/Pause before its truncated shortcut hint. Tab now
visits those controls before Attach; every control remains accessible.

Review caught foreground file/mutex waits and delayed failure ordering. Foreground feed writes
fail promptly, snapshots avoid worker mutex waits, workers retry brief file contention, answers
retain their shown state, and delayed queue errors compare the current manifest under its lock
before saving. The lock helper retains the directory handle to prevent final-directory redirects.

| Scoped Windows checks | Passed | Ignored |
|---|---:|---:|
| Platform fs helpers | 5 | 0 |
| Engine workspace, feed, inbox, migrations, planning storage/session and comparison | 70 | 0 |
| Planning crate and store integration | 12 | 0 |
| Rebuild module (including no-write limits, continuation and planning/readiness) | 210 | 0 |
| MCP library and consent | 23 | 0 |
| UI library, smoke, planning and headless parity | 219 | 1 |
| Total distinct tests | 539 | 1 |

The ignored test replaces the host clipboard and remains opt-in. Desktop/CLI debug builds,
strict Clippy for the five affected crates with all targets, fmt, layers, locks, secrets and the
shared L0–L2 WebAssembly compilation passed. Baseline failures covered corrupt/future manifests,
stale notice writes, real consent, long-history rendering and high zoom. The delayed-status race
and optimistic-answer refresh also have direct regression tests.

Full UI tests were warranted by the shared prompt-box footer; no full workspace test suite was
run. No live AI/provider builds, user targets, host desktop automation, native Unix execution or
release packaging was attempted. Unix race coverage is present but was not executed on Windows;
the nix 0.31.3 safe openat API was checked against its published source. Approval failure notices
are saved and survive stale snapshots, but direct live delivery remains a roadmap follow-up.

Opened as PR #8 against main. The final pre-merge review reproduced a delayed-answer data-loss
race: a detached old run could save its full feed after a replacement run had added messages.
The regression failed before the fix. Both answer paths now patch only the original answered
card into the latest raw feed under its lock, preserving replacement rows and streaming state.
A lock-contention test also covers a missing card, existing shown answer and corrupt-feed refusal.
The affected feed/rebuild/MCP/UI tests, CLI/desktop builds, affected Clippy and source gates were
rerun after the fix; independent review found no remaining blockers. Planning code is unchanged.
No full workspace or live-provider tests were added for this focused persistence correction.
