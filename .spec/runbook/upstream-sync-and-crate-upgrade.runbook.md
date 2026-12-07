---
id: runbook:open-pencil/upstream-sync-and-crate-upgrade
title: Upstream master sync and crate upgrade
status: active
created: 2026-12-07T20:30:51Z
updated: 2026-12-07T20:30:51Z
rel:
  depends_on: [sot:open-pencil/delivery-and-ci, sot:open-pencil/master-baseline-inventory]
  governs: [.github/workflows]
---

# Upstream master sync and crate upgrade

## When to use

Run weekly via `.github/workflows/upstream-sync.yml` or manually when checking upstream `open-pencil/open-pencil` for `.fig` / `scene-graph` crate updates or reference changes.

## Steps

1. **Fast-forward `master` mirror (never merge into `modootoday/main`)**:
   - Trigger `Upstream Mirror Sync` or run `gh api -X POST repos/modootoday/open-pencil/merge-upstream -f branch=master`.
   - Fetch locally via `arks fetch origin master` (do not push `master` from Windows clones due to upstream `.lfsconfig`).
2. **Inspect upstream crate changes**:
   - Run `git show origin/master:crates/open-pencil/Cargo.toml` and `git diff <prev-sha>..origin/master -- crates/ packages/fig/crate/ packages/scene-graph/crate/`.
3. **Adopt new upstream `.fig` / `scene-graph` crate versions via PR**:
   - Create a branch `agy/core/bump-upstream-crates` from `modootoday/main`.
   - Bump `open-pencil-fig` / `open-pencil-scene-graph` versions in `Cargo.toml` (`cargo update -p open-pencil-fig -p open-pencil-scene-graph`).
   - Update `.spec/sot/master-baseline-inventory.sot.md` if new upstream capabilities or baseline revisions are adopted.
   - Run `specfold check`, `cargo test --workspace`, and open a PR into `modootoday/main`.

## Rollback

Revert the dependency-bump PR on `modootoday/main` (`git revert <squash-sha>`); `master` never needs rollback since it strictly mirrors upstream.
