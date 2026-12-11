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

- [ ] Claim and publish this batch before implementation.
- [ ] Add the targeted UI and manifest regression tests; observe baseline failures.
- [ ] Adapt settled-row caching and bounded feed/composer viewports in ui-egui.
- [ ] Serialize manifest save/person updates using a reserved bounded file lock, reread under
      lock, refuse unreadable/newer state and retain approval-save failure notices.
- [ ] Verify affected engine/UI tests and directly affected AI/MCP dependencies; run planning
      storage/session/readiness regressions, relevant Clippy, formatting, layers, locks, secrets.
- [ ] Review the whole branch, resolve findings, update STATUS/roadmap and open a draft PR.

## Execution record

The work uses an isolated checkout and its own target directory. Only unchanged third-party
artifacts may seed the build cache; every workspace package is rebuilt from this checkout.
