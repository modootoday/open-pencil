# Agent Guide (modootoday/open-pencil)

Short router only. Authoritative rules live in `.spec/sot/` and `.agents/rules/`.

## Mission

Build and maintain a lightweight **Rust Core + Lua 5.4 Plugin** CLI and MCP workspace on the "modootoday/main" branch, while keeping `master` as an untouched upstream mirror of "open-pencil/open-pencil".

## Hard Constraints

1. **Upstream Mirror Safety**: Never commit directly to, amend, or force-push `master`.
2. **PR-First & Linear History**: Never commit directly to "modootoday/main". Branch as `agy/<lane>/<slug>`, pass all CI checks, and squash-merge via PR.
3. **English-Only Tracked Files**: Keep all tracked source, `.spec/`, `.agents/`, `README.md`, comments, commit messages, and PR text 100% English (zero Hangul). Interactive chat with the owner stays Korean.
4. **Lightweight Budget**: Maximum 4 workspace crates (`open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `open-pencil-cli`). Zero Node/Bun/JS/browser-bundle dependencies on the managed `modootoday` main branch. Offload lint rules, analyzers, and code/token exporters to sandboxed Lua 5.4 plugins.
5. **Spec-First Discipline**: Run `specfold context <path>` and `specfold show <id>` before editing governed paths; run `specfold check` before finishing.
6. **Tool Priority & Commit Hygiene**: Use `arks` CLI first (fallback to `git`/`gh` only when unavailable, stating why). Use Conventional Commits (`<= 72` char header) with `Arks-Change-Id: chg-<hex>` and zero AI `Co-authored-by` trailers.
7. **Evidence Honesty**: Only report checks as passing after observing exit code `0` on the final state.

## Progressive Disclosure

| Topic | Owner |
| --- | --- |
| Structural & modular layout rules | `.spec/sot/structural-conventions.sot.md` |
| Agent & parallel lane governance | `.spec/sot/agent-governance.sot.md` |
| English-only & public surface rules | `.spec/sot/language-english-only.sot.md`, `.spec/sot/public-surface.sot.md` |
| CI/CD, runners & rulesets | `.spec/sot/delivery-and-ci.sot.md` |
| Master branch exhaustive inventory | `.spec/sot/master-baseline-inventory.sot.md` |
| Rust Core + Lua Plugin architecture | `.spec/sot/rust-lua-architecture.sot.md` |
| Arks Kinetic parallel swarm workflow | `.spec/sot/kinetic-swarm-workflow.sot.md` |
| Upstream sync runbook | `.spec/runbook/upstream-sync-and-crate-upgrade.runbook.md` |
