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
- Caller identity and mode survive normal/SSH/ACP launches; empty and legacy markers
  cannot grant Deep access. No marker denotes the person; human CLI use retains its chosen mode.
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

- [x] Add engine regressions for Agent/MCP vs UI/CLI approval answers, budget and enable choices;
  ordinary questions remain answerable. Add a competing-saved-budget check using existing locks.
- [x] Add CLI regressions for Clean room/legacy markers with --deep and saved Deep settings;
  agent-launched budget/approval commands cannot impersonate the person. Observe baseline failures.
- [x] Adapt caller guards and mode propagation; refusal checks run inside try_set_person.
- [x] Cover ordinary/SSH/ACP launch environment and new rebuild asset suppression; preserve
  successful human choices and explain ignored generate_assets. Run relevant groups to green.

## Task 2: asset path boundary

Files: engine/src/tools/asset_tools.rs; tests remain with the registered tool implementation.
Interfaces: use workspace::{OWN_NAMES,real_path,really_inside} and existing resolve/inside.

- [x] Add regressions for dot/space/colon/short-name aliases, owned records including planning,
  existing folders and ordinary safe paths. Observe baseline failures.
- [x] Cover linked app/output/source paths where supported, plus provider preflight using fake
  responses. Preserve planning state bytes while refusing paths in an in-place project.
- [x] Adapt path validation and image preflight before paid requests; verify focused tests.

## Task 3: integration and PR

- [x] Run affected engine permission/path/feed/workspace groups, CLI integration tests,
  AI agent/rebuild regressions, planning storage/session/migration and headless UI planning parity.
- [x] Build CLI (required helper) and desktop; strict affected-crate Clippy, fmt, layers, locks,
  secrets, generated tools/catalog consistency. No L0–L2 changes imply no repeated wasm check.
- [x] Review the full branch, resolve concrete findings, update STATUS/roadmap/pitfalls and local
  devlog. Report exactly what was tested and omitted.

Delivery target: commit/push this branch and open a draft PR into main; leave it unmerged.

## Execution record

The user approved the previously presented three-fix backport and preservation constraints.
Native implementation continues without another approval prompt; whole upstream files are
not substituted for fork-owned planning or persistence code.


### Task 1 and 2 execution evidence

Baseline tests failed for self-approved actions, aliases, Clean room escape, latest-budget
checks, mode propagation through plain/SSH/ACP launches and new-build asset flags. Restoring
the guarded implementations made the focused engine permission/path tests, agent boundary
tests and all 17 Windows CLI integration tests pass. The competing choice test covers both
a lower saved budget and a stricter saved approval while the caller waits for craft.lock.

The path tests also exposed a destination changed by a Windows junction while generation
was in progress; the writer now validates again before saving. Existing links/app directories
and linked image reads are tested on Windows using private temp junctions through the bounded
process runner. No desktop automation or privileged symbolic-link setup was required.

An in-place checks/ folder contains host verification evidence, so asset writes reserve it;
a normal app/checks/ folder remains available to the app. The planning record under
investigation.cany/extensions/planning is likewise protected. No global copy/record policy changed.

The CLI generation fixture stops at missing credentials, before a worker/provider request.
An unreachable API was unsuitable because the builder legitimately retries it; the fixture
was corrected rather than weakening the deadline. All paid-provider behavior uses stand-ins.
PowerShell command/result logs provide the execution ledger on this Windows host.

### Final review and validation

Independent review requested four changes: leave CLI approvals pending for the person,
read the addressed inbox request rather than trusting payload IDs from a scan, preserve
the exact resolved save destination, and refuse file-as-parent paths before billing.
Regression tests reproduced each failure and passed after correction. The same destination
identity fix covers the intermediate model image, including nested app/ and mixed-case GLB
names; its stand-in-provider regression also failed first. No findings remain from that review.

The final affected validation passed 554 distinct Windows tests with zero ignored,
CLI/desktop builds and all scoped static/catalog/schema checks. Planning, manifest/feed
writers and persisted versions are unchanged. The remote main base was refreshed before
delivery and still contains the merged first batch. See STATUS for the tested groups,
omissions and remaining save-after-billing limitation. No full workspace suite was run.
