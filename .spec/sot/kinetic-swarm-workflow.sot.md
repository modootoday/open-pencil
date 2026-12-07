---
id: sot:open-pencil/kinetic-swarm-workflow
title: Arks Kinetic Parallel Swarm Workflow
status: active
verify: specfold check && python3 verify/scripts/governance-check.py ci
owners: ["@myso-kr"]
created: 2026-12-07T20:44:37Z
updated: 2026-12-07T20:44:37Z
rel:
  depends_on: [sot:open-pencil/structural-conventions, sot:open-pencil/agent-governance, sot:open-pencil/rust-lua-architecture]
  governs: [.arks/profiles, spec.toml]
---

# Arks Kinetic Parallel Swarm Workflow

Version 0.1.0. Normative workflow maximizing throughput across parallel AI agent lanes using `arks` v2.x Kinetic (`K-Flow`, `K-Scale`, `K-Agent`, `K-Forge`) while preserving standard `.git` integrity and linear history on `modootoday/main`.

## Rule

### 1. Opt-In & Portable History Boundary

1. `modootoday/open-pencil` enables Kinetic dual-plane metadata (`arks kinetic enable`) locally without mutating `.git/objects` or `master`.
2. Verification attestations and `ChangeUid` evolution metadata MAY be exported to portable `git-notes` (`refs/notes/arks/meta`) via `arks history export`.

### 2. Wave 0 Contract Freeze (Pre-Swarm Gate)

3. Before spawning parallel Wave 1 lanes, a single Wave 0 PR MUST freeze all Hot Files (`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `clippy.toml`, `rustfmt.toml`, `spec.toml`) and crate interface traits/DTOs (`open_pencil_core::contract`, `open_pencil_lua::contract`) plus `.arks/profiles/*.toml`.
4. Wave 1 workers MUST NOT modify Hot Files or frozen trait signatures.

### 3. Wave 1 Disjoint Write-Sets, Leases & Hybrid Workspaces

5. Acquire scoped resource and symbol leases (`arks lease acquire --path|--symbol`) before spawning parallel workers:
   - `w1-core` (`crates/open-pencil-core`) -> Tier 1B `--cow --profile core`
   - `w1-lua` (`crates/open-pencil-lua`) -> Tier 1B `--cow --profile lua` + speculative `arks sandbox fork --count 2 --cow`
   - `w1-mcp` (`crates/open-pencil-mcp`) -> Tier 1B `--cow --profile mcp`
   - `w1-cli` (`crates/open-pencil-cli`) -> Tier 1B `--cow --profile cli`
   - `w1-plugins` (`plugins`) -> Tier 1A `--in-memory`
   - `w1-verify` (`verify`, `deny.toml`, `.github/workflows/release.yml`) -> Tier 1A `--in-memory`
6. Compiling Tier 1B Cargo workers MUST set distinct `CARGO_TARGET_DIR` paths per lane to eliminate Windows `.cargo-lock` contention while sharing `~/.cargo/registry`.

### 4. SHA-256 Attestations, Atomic Fan-In & Rollback

7. Security-critical lanes (`w1-lua`) record verification attestations via `arks sandbox eval` and select passing candidates via `arks revset 'agent("*") & verified() & ~conflicts()'`.
8. Wave 2 integrates all 6 Wave 1 outputs atomically via `arks swarm integrate ... --onto agy/int/wave1-rust-lua-mvp --json`, inspecting non-blocking conflicts with `arks conflict list` if any arise.
9. Any failed integration or verification regression MUST preview rollback via `arks undo --preview` before executing `arks undo`.

## Why

Locking contracts in Wave 0, separating sparse CoW/in-memory workspaces per lane, and enforcing leases plus atomic `swarm integrate` eliminates rebase storms and Hot File collisions across concurrent AI workers.

## Verification

1. `specfold check` passes with zero errors and zero warnings.
2. `arks kinetic status --json` confirms active Kinetic state and all `.arks/profiles/*.toml` files pass `governance-check.py ci`.
