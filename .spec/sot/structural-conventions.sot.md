---
id: sot:open-pencil/structural-conventions
title: Structural and Modular Conventions
status: active
verify: specfold check && python3 verify/scripts/governance-check.py ci
owners: ["@myso-kr"]
created: 2026-12-07T20:30:45Z
updated: 2026-12-07T20:30:45Z
rel:
  governs: [AGENTS.md, .agents, .spec, verify]
---

# Structural and Modular Conventions

Version 0.1.0. Normative structure, modularity, directory layout, and lightweight budget rules for `modootoday/open-pencil` on `modootoday/main`.

## Rule

### 1. Single Responsibility Principle (SRP)

1. **One bounded responsibility per crate and primary module.** Split only when dependency direction, binary vs library target, or security/sandbox isolation requires it.
2. Never merge unrelated concerns (such as binary `.fig` parsing and MCP network/stdio framing) into a single crate.
3. Never create catch-all `util`, `common`, `helpers`, or `misc` modules; place shared semantics inside the context that owns them.

### 2. Modularization (Inner to Outer Rings)

4. Depend strictly inward toward pure domain logic:
   - Ring 0 (External): `open-pencil-fig`, `open-pencil-scene-graph` (upstream crates.io).
   - Ring 1 (`open-pencil-core`): Pure headless document model, queries, diff IR, token IR, and `SafeRoot` containment.
   - Ring 2 (`open-pencil-lua`): Sandboxed Lua 5.4 host (`mlua`) and host API bridges over `open-pencil-core`.
   - Ring 3 (`open-pencil-mcp`): Native Rust MCP server wiring `open-pencil-core` + dynamic tools from `open-pencil-lua`.
   - Ring 4 (`open-pencil-cli`): Thin `clap` CLI binary (`openpencil`) composing Rings 1-3.
5. Composition roots (`open-pencil-cli`, `open-pencil-mcp`) wire services and format I/O; they MUST NOT re-own domain parsing, variable resolution, or security invariants.

### 3. Anti-Flat-Listing & Context-Based Directories

6. **No flat dumps.** Unrelated modules, scripts, or specs MUST NOT be dumped at repository root, inside `crates/*/src/*.rs`, or at `verify/`.
7. Group files by bounded domain context:
   - `.spec/{sot,adr,plan,runbook,research}/`
   - `.agents/rules/` (`NN-kebab.md`)
   - `crates/open-pencil-<context>/{Cargo.toml,src/<domain>/,tests/,testdata/}`
   - `plugins/<plugin-name>/{plugin.lua,lib/*.lua,tests/*.lua}`
   - `verify/scripts/` (deterministic checks)

### 4. Naming Conventions

8. Workspace crates use `open-pencil-<context>` (`open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `open-pencil-cli`); installed CLI binary is `openpencil`.
9. Rust items follow ecosystem standards (`snake_case` modules/functions, `PascalCase` types/traits, `SCREAMING_SNAKE_CASE` constants).
10. Lua plugin manifests use `plugin.lua`; plugin tool names exposed through MCP use `plugin:<plugin>:<tool>`.

### 5. Anti-Fragmentation & Lightweight Budget Law

11. **4-Crate Hard Cap**: The workspace on `modootoday/main` MUST NOT exceed **4 crates** (`open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `open-pencil-cli`) unless a superseding active ADR proves dependency-direction or target necessity.
12. **Zero JS/Node/Bun Runtime Bloat**: `modootoday/main` MUST NOT reintroduce `package.json`, `bun.lock`, `node_modules/`, Electron/Tauri WebViews, or CanvasKit WASM bundles into the core CLI/MCP workspace.
13. **Plugin-First Extensibility**: High-churn rules and exporters (lint rules, design analyzers, token/code formatters, agent helpers) belong in sandboxed Lua 5.4 plugins (`plugins/`), NOT compiled as monolithic Rust sub-libraries.

### 6. Language-Standard Directory Layouts

14. Cargo virtual workspace at root (`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `clippy.toml`, `rustfmt.toml`, `deny.toml`) with standard `src/lib.rs` / `src/main.rs`, inline `#[cfg(test)]` unit tests, crate `tests/`, and `testdata/` fixtures.
15. Orthogonal overlays (`.spec/`, `.agents/`, `.github/`, `verify/`) MUST NOT distort Cargo source paths.

## Why

Upstream `master` accumulated 29 packages, 39 internal tool packages, and 1,494 npm packages. Enforcing strict SRP, inner-to-outer rings, and a 4-crate + Lua plugin boundary keeps cold builds fast, binaries small, and agent changes isolated.

## Verification

1. `specfold check` exits 0 with zero warnings.
2. `python3 verify/scripts/governance-check.py ci` exits 0.
3. Once `Cargo.toml` exists, `cargo metadata --no-deps` confirms at most 4 workspace members under `crates/open-pencil-*`.
