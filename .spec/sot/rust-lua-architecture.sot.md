---
id: sot:open-pencil/rust-lua-architecture
title: Lightweight Rust Core and Lua 5.4 Plugin Architecture
status: active
verify: specfold check
owners: ["@myso-kr"]
created: 2026-12-07T20:30:49Z
updated: 2026-12-07T20:30:49Z
rel:
  depends_on: [sot:open-pencil/structural-conventions, sot:open-pencil/master-baseline-inventory]
  governs: [.spec, crates, plugins]
---

# Lightweight Rust Core and Lua 5.4 Plugin Architecture

Version 0.1.0. Target architecture on `modootoday/main` replacing the 67-workspace JS/Bun monorepo with a minimal 4-crate Rust engine and sandboxed Lua 5.4 plugin system.

## Rule

### 1. Core vs Plugin Split

1. **Rust Core owns performance, binary fidelity, security, and protocols**:
   - `.fig` / `.jam` / `.deck` archive & Kiwi decoding (`open-pencil-fig = "0.3.0"`), schema-driven lossless incremental record patching (`writable: true`), pure-Rust scratch `.fig` writer/mutator (`writer/`), converter, and deterministic local op-log (`oplog.rs`).
   - `.sketch` pure-Rust ZIP+JSON inspector (`rawzip` + `miniz_oxide` + `serde_json`).
   - Variable collections, modes, aliases, formulas, and layer bindings (`open-pencil-scene-graph = "0.2.0"`).
   - Canonical scene IR queries, path selectors, deterministic structural diffing, and `SafeRoot` symlink-safe containment.
   - Opt-in Cargo feature modules (`default = []`): `layout` (`taffy` Auto-Layout), `vector` (`kurbo` + `i_overlay` 2D booleans), `render` (`resvg` PNG preview + `diff_pixels`), `pdf` (`pdf-writer` pure-Rust PDF export), `html-import` (headless `meari-dom`/`meari-html`), `http` (`tiny_http_dh` loopback MCP + `/health`), and `studio` (`meari` + `meari-native` React/TSX native desktop shell in `open-pencil-cli`). Zero Skia C++, Node.js, Bun, or CanvasKit WASM.
   - Native stdio JSON-RPC 2.0 MCP 2025 transport and `clap` CLI binary.
2. **Lua 5.4 Plugins own extensible rules, analysis, and code/token generation**:
   - Design lint rules (19 rules across presets).
   - Design analyzers (`colors`, `typography`, `spacing`, `clusters`, `overlaps`).
   - Design token, code, interchange, and OOXML slide deck emitters (`css`, `tailwind`, `dtcg`, `jsx`, `html`, `vue`, `react`, `storybook`, `md`, `.drawio`, `.mmd`, `.pptx` via `openpencil.zip_bundle`).
   - Custom CLI subcommands and dynamic MCP tools (`plugin:<plugin>:<tool>`).

### 2. Four-Crate Dependency Graph (Inner to Outer)

| Ring | Crate | Key Dependencies | Forbidden Dependencies |
| --- | --- | --- | --- |
| 0 (Upstream) | `open-pencil-fig` 0.3.0, `open-pencil-scene-graph` 0.2.0 | crates.io | Any workspace crate |
| 1 | `crates/open-pencil-core` | `open-pencil-fig`, `open-pencil-scene-graph`, `serde`, `serde_json`, `thiserror` | `mlua`, `clap`, network/HTTP, subprocesses |
| 2 | `crates/open-pencil-lua` | `open-pencil-core`, `mlua` (`lua54`, `vendored`, `serialize`), `serde_json` | `clap`, MCP transport, `std::process::Command` |
| 3 | `crates/open-pencil-mcp` | `open-pencil-core`, `open-pencil-lua`, `serde`, `serde_json` | `clap`, UI frameworks |
| 4 | `crates/open-pencil-cli` (bin `openpencil`) | `open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `clap` | Duplicated domain/parser logic |

### 3. Lua 5.4 Sandbox & Plugin Contract

3. **Fail-closed standard library**: Instantiate Lua 5.4 via `mlua` allowing ONLY `StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8`. `io`, `os`, `package`, `debug`, and `ffi` MUST remain absent (`nil`).
4. **Bounded execution & RAII hook cleanup**: Enforce default `32 MiB` memory limit (`lua.set_memory_limit`) and instruction-count hook/fuel ceiling via an RAII `HookGuard` (`remove_hook()` on `Drop`) so hooks never leak across normal returns, Lua errors, or Rust unwinds.
5. **Capability-gated host bridge (`openpencil`) & `meta/openpencil.d.lua`**:
   - Plugins declare explicit capabilities (`capabilities = { "doc:read" }`, optional `"doc:patch"`). Undeclared capability access fails closed (`SandboxViolation`). Legacy `op` global alias is disabled (`op == nil`).
   - `openpencil.formats()` -> list supported formats
   - `openpencil.doc.open(path)`, `openpencil.doc.pages(handle)`, `openpencil.doc.tree(handle, page, depth)`, `openpencil.doc.node(...)`, `openpencil.doc.find(...)`, `openpencil.doc.query(...)`, `openpencil.doc.variables(handle)` (`"doc:read"`)
   - `openpencil.ancestors(path, page, id)`, `openpencil.describe(path, page, id)`, `openpencil.sketch_inspect(path)` (`"doc:read"`)
   - `openpencil.patch(path, ops, opts)` / `openpencil.doc.patch(...)` (`"doc:patch"`)
   - LuaCATS `---@meta` stubs in `meta/openpencil.d.lua` are auto-generated from Rust host definitions and verified against drift in CI.
6. **Manifest & Integrity Pinning (`plugins/<name>/plugin.lua`, `plugins.lock`)**:
   - Returns `{ name, version, description, capabilities = { ... }, hooks = { lint_rules, analyzers, exporters, transforms, prompts }, commands = { ... }, tools = { ... }, prompts = { ... } }`.
   - `commands.<cmd>` registers `openpencil plugin run <name> <cmd>`.
   - `tools.<tool>` registers dynamic MCP tool `plugin:<name>:<tool>` with JSON Schema `input_schema` into `open-pencil-mcp`.
   - `prompts.<prompt>` registers MCP prompts (`prompts/list`, `prompts/get`).
   - `plugins.lock` pins SHA-256 hashes of every `plugins/<name>/plugin.lua`, checked via `openpencil plugin verify`.

### 4. Strict Rust Quality & Binary Hygiene

7. Preserve upstream's strict `[workspace.lints.clippy]` (`unwrap_used`, `expect_used`, `todo`, `unimplemented`, `dbg_macro`, `undocumented_unsafe_blocks`, `use_self`) with `clippy.toml` test exemptions.
8. Zero Node.js, Bun, V8, Electron, Tauri, or CanvasKit WASM dependencies in the workspace. Target single native static-linked `openpencil` binary under 15 MB stripped (`lto = true`, `codegen-units = 1`, `strip = true`).

## Why

Upstream `master` requires 67 workspaces and 1,494 npm packages (~11 min cold install) because editor UI, Cloud Workers, CanvasKit, and headless CLI/MCP are tightly entangled. Leveraging upstream's already-published pure Rust crates (`open-pencil-fig` + `open-pencil-scene-graph`) plus `mlua` Lua 5.4 delivers instant native startup, strict memory/sandbox safety, and user-extensible CLI/MCP workflows without recompiling Rust.

## Verification

1. `specfold check` passes with zero errors and zero warnings.
2. When Rust crates land in Phase 1-3, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` verify sandbox isolation (`io == nil`, `os == nil`), `SafeRoot` containment, and MCP dynamic plugin dispatch.
