---
id: adr:open-pencil/20261207203051
title: Selective adoption of arks governance and CI/CD standards
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-07T20:30:51Z
updated: 2026-12-07T20:30:51Z
rel:
  depends_on: [sot:open-pencil/agent-governance, sot:open-pencil/delivery-and-ci]
  governs: [.github, .agents, verify]
---

# Selective adoption of arks governance and CI/CD standards

## Context

`modootoday/arks` maintains a comprehensive Specfold-driven Rust governance and CI/CD system (`103` SoTs, `23` workflows, Docker clean-room matrices, multi-line release automation). Blindly copying all 23 workflows and multi-line port machinery into a clean single-branch Rust+Lua repository would recreate unnecessary complexity, whereas skipping `arks` governance would lose proven safety, quality, and Specfold discipline.

## Decision

1. **Adopt directly**:
   - `spec.toml` + `.spec/{sot,adr,plan,runbook,research}/` + `.spec.local/` isolation and `verify:` enforcement.
   - Router-only `AGENTS.md` + numbered `.agents/rules/NN-kebab.md` + `structural-conventions` (SRP, inner-to-outer rings, no flat dumps, anti-fragmentation, language-standard layouts).
   - `language-english-only` (Hangul ban on tracked surfaces, Korean interactive chat) + `public-surface` separation (`README.md` free of raw Specfold tokens).
   - PR-first linear history (`agy/<lane>/<slug>`, Conventional Commits, `Arks-Change-Id`, zero AI co-author trailers, noreply identity), `PR title` + fail-closed `CI gate` + `Public surface drift`, and declarative `.github/rulesets/*.json`.
2. **Merge with upstream `open-pencil` & `x.ws.github` best practices**:
   - Keep `open-pencil`'s SHA-pinned third-party actions (`zizmor`-compatible) and strict `[workspace.lints.clippy]` + `cargo-deny` + `cargo-shear`.
   - Use `x.ws.github`'s `runs-on: ${{ vars.CI_RUNNER_LABEL || 'ubuntu-24.04' }}` with repo variable `CI_RUNNER_LABEL=ubuntu-24.04` for Public-fork runner safety and `command -v specfold` reuse.
3. **Skip / Defer until justified**:
   - Multi-branch `port-policy`/`auto-port`/`close-port-conflicts` (only 1 active branch `modootoday/main` exists today).
   - `arks` Git/Hub/Daemon symmetry matrices and `playpilot`-specific external binary pins (replaced by lightweight zero-dependency `verify/scripts/governance-check.py` + inline Python `pr-title.yml`).
   - Heavy 63-service Docker clean-room compose (introduce targeted clean-room containers only when binary releases or pixel parity crates require them).

## Consequences

- `modootoday/main` starts with deterministic Specfold and hygiene gates that run in seconds on every PR with zero external runtime dependencies.
- All governance and CI rules stay transparent, editable, and proportionally scaled to the 4-crate Rust + Lua workspace.
