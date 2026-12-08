---
id: adr:open-pencil/20261209003000
title: Pure-Rust .fig scratch writer, structural mutations, and deterministic op-log undo/redo
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-09T00:30:00Z
updated: 2026-12-09T00:30:00Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture, adr:open-pencil/20261208063200]
  governs: [.spec, crates/open-pencil-core, crates/open-pencil-mcp, crates/open-pencil-cli]
---

# Pure-Rust .fig scratch writer, structural mutations, and deterministic op-log undo/redo

## Context

Waves 1-8 established read-only `.fig` inspection and lossless single-record field patching (`PatchOp`) inside `crates/open-pencil-core`. Creating new `.fig` documents from scratch, inserting/deleting/reparenting/grouping nodes, converting interchange documents (`.pen`, `.sketch`, SceneGraph IR, headless HTML) into `.fig`, and providing deterministic stateless `undo`/`redo` for both CLI/MCP agents and Studio require pure-Rust structural document synthesis without importing Node/WASM runtime dependencies.

## Decision

1. **Pure-Rust `.fig` scratch writer & structural mutations (`crates/open-pencil-core/src/writer/`)**:
   - Synthesize valid `fig-kiwi` archives (`container` + `kiwi_wire`) readable by `open-pencil-fig` 0.3.0 from scratch (`create_document`), supporting `CreateNodeSpec` and `StructuralOp` (`CreateNode`, `DeleteNodes`, `ReparentNode`, `GroupNodes`, `UngroupNodes`).
   - Support converting `.pen` / `.sketch` / SceneGraph inputs into valid `.fig` archives (`convert_to_fig`) strictly inside `SafeRoot` using atomic temp-file replacement.
2. **Deterministic local op-log (`crates/open-pencil-core/src/oplog.rs`)**:
   - Record bounded, deterministic before/after `.fig` state transitions (using compressed snapshots or inverse patch descriptors under a strict per-workspace log cap inside `.openpencil/oplog/` contained within `SafeRoot`) so `undo`, `redo`, and `oplog_history` work identically across CLI, MCP (`fig_undo`/`fig_redo`), and Studio without requiring a persistent GUI daemon.

## Consequences

- Agents and users can create, mutate, convert, and undo/redo `.fig` documents in pure Rust with zero JS/TS/CanvasKit dependencies.
- All file reads, writes, and op-log journals enforce `SafeRoot` canonical symlink containment.
