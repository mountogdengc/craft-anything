# Agent permissions and asset paths

Approved by the user on 2026-12-11: adapt upstream #2773, #2830 and #2866 to this fork.
Only the person may answer approvals, raise asset budgets or enable generated assets. Agents
and MCP clients may answer ordinary questions and tighten existing choices. Check changes
against current person-owned fields inside our existing locked try_set_person transaction.

Agent-launched CLI commands inherit the run's Clean room/Deep mode. A Clean room or legacy
marker cannot escape via --deep or saved Deep settings. The person's own CLI retains its
chosen mode. Propagate mode through ordinary, SSH and ACP agent launch paths. Agent-started
new builds keep paid assets off and report that choice; existing-project behavior stays strict.

Asset output paths must stay inside the real app directory, refuse portable Windows aliases,
existing directories and project-owned records including native planning data. Check output
paths before a paid provider request and reject linked local image sources outside the project.
This is path validation for existing links, not a new operating-system sandbox.

Retain safe Rust, current dependencies, manifest version 6, feed version 5 and planning state 1;
retain required planning preparation/readiness, independent revision, confirmed saves, strict
Incomplete outcomes and the two-turn no-write limit. Keep the new manifest/feed locks and
answer-only persistence. No provider, spending-limit, framework, release or Windows-unsafe work.
