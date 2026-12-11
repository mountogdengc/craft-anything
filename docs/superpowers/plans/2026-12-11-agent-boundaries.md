# Agent Boundaries Implementation Plan

> Execute inline with superpowers:executing-plans; independent whole-branch review at the end.

**Goal:** Backport the three approved permission/path fixes without weakening planning or saves.
**Architecture:** Adapt guards at current engine/CLI/agent seams; retain locked save implementations.
**Tech Stack:** Safe Rust, current workspace dependencies.
**Spec:** ../specs/2026-12-11-agent-boundaries.md

## Constraints

No dependency or persisted-format changes; no unsafe exceptions. No user projects, live paid
providers, host desktop testing or full workspace test suite. One existing isolated checkout
and its own target directory are reused from the merged batch; primary checkout stays intact.

## Review focus

- Agent changes compare the latest saved budget/approvals under the manifest lock, including
  a person reducing a budget during a competing call; refusals change neither disk nor memory.
- Caller identity and mode survive normal/SSH/ACP launches; missing, empty and legacy markers
  cannot accidentally grant Deep access. Human CLI use remains functional.
- Fresh and existing rebuild starts cannot enable paid assets for Agent/MCP callers; ordinary
  questions and planning tools remain available.
- Alternate spellings, symlinked app directories, output folders, in-place projects and native
  planning records cannot redirect asset output; invalid paths fail before provider billing.
- Native required planning and strict Incomplete/no-write behavior still pass after adaptation.

## Task 1: permission and mode boundary

Files: engine/src/tools/project_tools.rs, engine/src/tool.rs, engine/src/lib.rs;
ai/src/cli_agents/{mod.rs,acp.rs}, ai/src/rebuild/tools.rs;
apps/craft-anything-cli/src/{main.rs,rebuild_cmd.rs}, tests/cli.rs.

Interfaces: use Workspace::try_set_person unchanged; introduce agent_env_value(deep: bool)
and cli_run_mode(agent: Option<&OsStr>, asked: Option<bool>) -> CliRunMode with deep_for_run
and deep_refused fields. ACP gets with_deep(bool). No planning API changes.

- [ ] Add engine regressions for Agent/MCP vs UI/CLI approval answers, budget and enable choices;
  ordinary questions remain answerable. Add a competing-saved-budget check using existing locks.
- [ ] Add CLI regressions for Clean room/legacy markers with --deep and saved Deep settings;
  agent-launched budget/approval commands cannot impersonate the person. Observe baseline failures.
- [ ] Adapt caller guards and mode propagation; refusal checks run inside try_set_person.
- [ ] Cover ordinary/SSH/ACP launch environment and new rebuild asset suppression; preserve
  successful human choices and explain ignored generate_assets. Run relevant groups to green.

## Task 2: asset path boundary

Files: engine/src/tools/asset_tools.rs; tests remain with the registered tool implementation.
Interfaces: use workspace::{OWN_NAMES,real_path,really_inside} and existing resolve/inside.

- [ ] Add regressions for dot/space/colon/short-name aliases, owned records including planning,
  existing folders and ordinary safe paths. Observe baseline failures.
- [ ] Cover linked app/output/source paths where supported, plus provider preflight using fake
  responses. Preserve planning state bytes while refusing paths in an in-place project.
- [ ] Adapt path validation and image preflight before paid requests; verify focused tests.

## Task 3: integration and PR

- [ ] Run affected engine permission/path/feed/workspace groups, CLI integration tests,
  AI agent/rebuild regressions, planning storage/session/migration and headless UI planning parity.
- [ ] Build CLI (required helper) and desktop; strict affected-crate Clippy, fmt, layers, locks,
  secrets, generated tools/catalog consistency. No L0–L2 changes imply no repeated wasm check.
- [ ] Review the full branch, resolve concrete findings, update STATUS/roadmap/pitfalls and local
  devlog, commit/push and open a draft PR. Report exactly what was tested and omitted.

## Execution record

The user approved the previously presented three-fix backport and preservation constraints.
Native implementation continues without another approval prompt; whole upstream files are
not substituted for fork-owned planning or persistence code.
