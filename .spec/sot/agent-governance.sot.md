---
id: sot:open-pencil/agent-governance
title: Agent and Parallel Lane Governance
status: active
verify: specfold check && python3 verify/scripts/governance-check.py ci
owners: ["@myso-kr"]
created: 2026-12-07T20:30:46Z
updated: 2026-12-07T20:30:46Z
rel:
  depends_on: [sot:open-pencil/structural-conventions, sot:open-pencil/language-english-only]
  governs: [AGENTS.md, .agents, spec.toml, .spec]
---

# Agent and Parallel Lane Governance

Version 0.1.0. Governance model adapted from `modootoday/arks` for spec-first, PR-centric, parallel-safe development on `modootoday/main`.

## Rule

### 1. Router-Only `AGENTS.md`

1. Root `AGENTS.md` stays a concise router; normative contracts live in `.spec/sot/` and always-on reminders in `.agents/rules/`. On conflict, the owning SoT wins.

### 2. Spec-First Commit Order & Specfold Discipline

2. Before editing governed paths, agents MUST inspect `specfold context <path>` and `specfold show <id>`.
3. Architectural or policy changes require updating or authoring the governing SoT/ADR/Plan before or in the same PR as implementation.
4. `rel.governs` MUST name only paths that already exist in the tree so `specfold check` remains warning-free.

### 3. Branch Taxonomy, PR-First & Linear History

5. `master` is a read-only upstream mirror; `modootoday/main` accepts changes **only via Pull Requests**.
6. Branch naming follows `agy/<lane>/<slug>` (for example `agy/core/fig-reader`, `agy/lua/sandbox`, `agy/gov/specfold-canon`).
7. Enforce **Zero-Orphan Invariant**: push topic branch and open its PR in the same session; merge with **Squash merge** for linear history and auto-delete merged branches.
8. Commit messages use Conventional Commits (`feat|fix|refactor|perf|docs|test|build|ci|chore`), header `<= 72` chars, noreply author `Choi Won <1237913+myso-kr@users.noreply.github.com>`, one `Arks-Change-Id: chg-<hex>` trailer, and **zero** AI `Co-authored-by` trailers.

### 4. Parallel Lanes & Hot-File Exclusivity

9. Active lanes: `L-core`, `L-lua`, `L-mcp`, `L-cli`, `L-plugins`, `L-verify`, `L-docs`, `L-security`, `L-gov`.
10. Hot files (`Cargo.toml`, `Cargo.lock`, `spec.toml`, `AGENTS.md`, `.github/workflows/ci.yml`) require explicit declaration in the PR's `## Parallel Lease` section; concurrent PRs targeting `modootoday/main` MUST NOT touch overlapping hot files.

### 5. Tool Priority & Evidence Honesty

11. Prefer `arks` CLI (Priority 0) for VCS operations; fall back to `git` or `gh` only when `arks` lacks a subcommand or active forge login, stating why.
12. Never use `--no-verify`. Never claim a test, lint, or CI check passed without directly observing exit code `0` on the final state.

## Why

Adopting `arks`'s proven spec-first workflow, lane isolation, and commit/evidence rules prevents parallel agent collisions and preserves a clean, auditable linear history on `modootoday/main`.

## Verification

1. `specfold check` exits 0 with zero errors and zero warnings.
2. `python3 verify/scripts/governance-check.py ci` exits 0.
