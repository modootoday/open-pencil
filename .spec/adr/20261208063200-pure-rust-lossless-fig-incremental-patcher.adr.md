---
id: adr:open-pencil/20261208063200
title: Pure-Rust lossless incremental .fig patch engine
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-08T06:32:00Z
updated: 2026-12-08T06:32:00Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture, adr:open-pencil/20261207203050]
  governs: [.spec, crates/open-pencil-core, crates/open-pencil-cli]
---

# Pure-Rust lossless incremental .fig patch engine

## Context

Phase 1 delivered read-only `.fig` / `.jam` / `.deck` inspection on top of `open-pencil-fig = "0.3.0"` and `open-pencil-scene-graph = "0.2.0"`. Enabling safe document edits (`openpencil patch`, `openpencil lint --fix`, and `fig_patch`) requires writing modified `.fig` archives back without re-encoding untouched records or pulling in upstream's heavy TypeScript/CanvasKit serializer.

Upstream `master` (`packages/fig/src/record-patch/{entry,fields,index,merge,pages,scan}.ts`) demonstrates that a `.fig` file's embedded Kiwi `Schema` + `Reader` allows scanning `Message.nodeChanges` by byte range so untouched records and unmodeled fields remain byte-for-byte intact.

## Decision

1. Implement a schema-driven lossless Kiwi record patcher inside `crates/open-pencil-core/src/patch/` (`mod.rs`, `kiwi_wire.rs`, `scanner.rs`, `container.rs`) reusing existing workspace crates (`open-pencil-fig`, `miniz_oxide = "0.9.1"`, `rawzip = "0.5.3"`) with zero new external dependencies.
2. Scan top-level `Message` fields and each `NodeChange` record against the file's embedded `open_pencil_fig::kiwi::Schema`:
   - Copy untouched top-level fields, untouched `nodeChanges` records, and untouched fields within modified records (including nested `TextData`, `Paint`, and `VariableData` fields) verbatim as raw slices.
   - Rewrite only targeted fields (`name`, `visible`, `opacity`, `textData.characters`, solid `fillPaints`, and literal variable values) using dynamic schema field IDs and Kiwi primitives (`varuint`, ZigZag `varint`, exponent-first `float`, null-terminated UTF-8 `string`, `GUID`).
3. Re-package the patched `canvas.fig` (keeping the compressed schema chunk verbatim and re-deflating the patched message chunk via `miniz_oxide`) alongside untouched ZIP archive entries (`thumbnail.png`, `meta.json`, `images/*`, preserving original CRC-32 and compression metadata via `rawzip`).
4. Enforce `SafeRoot` containment and atomic sibling temporary file + replace writes for all CLI/MCP patch operations, defaulting CLI/MCP commands to dry-run preview unless `--write` / `dry_run: false` is explicitly supplied.

## Consequences

- `open-pencil-fig` remains read-only upstream without requiring a fork while `open-pencil-core` gains `.fig` write parity (`writable: true`).
- Zero-dependency crate hygiene holds cleanly (`Cargo.lock` stays minimal with no new ZIP/Deflate dependencies).
- Full scene-graph structural node insertion/deletion remains deferred until needed; record-level in-place patching handles naming, text, paint, visibility, opacity, variable overrides, and lint auto-fixes safely.
