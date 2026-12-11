# Responsive projects and safe saves

Approved scope: the first upstream backport batch, requested on 2026-12-11.

Large saved conversations should avoid drawing settled offscreen items repeatedly. Keep
keyboard navigation, selection, accessibility, streaming rows and the native planning panel
functional. Bring the row-height correction and composer viewport fixes with the backport.

All craft.json writers must hold one bounded cross-process lock from reread through atomic
write. Keep the latest person-owned fields, refuse corrupt/unreadable/newer manifests without
overwriting them, and surface failed remembered approvals. Keep the fork's manifest version 6,
planning state version 1, strict Incomplete verdict and required planning-save/readiness hooks.

Use the current Rust/egui dependencies. Defer upstream spending limits, new providers,
shared-library/graphics migrations and release changes. Never test against saved user projects.

Selected upstream references: PR #2449 (including its row-height identity correction), PR #2474,
PR #2863 and PR #2909. Adapt their source to the current fork rather than replacing files.
