---
id: adr:open-pencil/20261209003003
title: Pure-Lua OOXML .pptx exporter via bounded in-memory zip_bundle bridge
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-09T00:30:03Z
updated: 2026-12-09T00:30:03Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture]
  governs: [crates/open-pencil-lua, meta, plugins, .spec]
---

# Pure-Lua OOXML .pptx exporter via bounded in-memory zip_bundle bridge

## Context

`master` relied on `pptxgenjs` (Node.js) to export `.pptx` slide decks from `.fig` pages. Bringing `.pptx` export to `modootoday/main` inside `plugins/pptx/plugin.lua` preserves zero JS/Node bloat in Rust Core, provided sandboxed Lua 5.4 can deterministically package OOXML XML files into a valid `.pptx` ZIP archive without filesystem access (`io == nil`, `os == nil`).

## Decision

1. **Capability-gated in-memory ZIP bundler (`openpencil.zip_bundle(entries)`)**:
   - Expose `openpencil.zip_bundle(entries)` in `open-pencil-lua` gated behind `"doc:read"` capability, returning base64-encoded ZIP bytes built in memory with `rawzip` + `miniz_oxide` (zero new crates, zero disk I/O).
   - Enforce strict fail-closed bounds: maximum 256 entries, safe relative entry paths validated by raw UTF-8 check (no empty, leading `/`/`\`, `\`, `:`, `\0`, or `..`), maximum 4 MiB uncompressed per entry, and maximum 16 MiB total payload.
2. **Pure-Lua OOXML deck generator (`plugins/pptx/plugin.lua`)**:
   - Generate valid OOXML parts (`[Content_Types].xml`, `_rels/.rels`, `ppt/presentation.xml`, `ppt/_rels/presentation.xml.rels`, `ppt/slides/slideN.xml`, `ppt/slideLayouts/`, `ppt/slideMasters/`, `ppt/theme/theme1.xml`) directly from `openpencil.info` + `openpencil.page_details` and return the ZIP payload (or write inside `SafeRoot` via CLI `export -f pptx --output`).

## Consequences

- `.pptx` slide deck export runs 100% inside the memory- and instruction-bounded Lua 5.4 sandbox with zero external binaries or Node.js packages.
- All ZIP assembly stays bounded in memory and path-validated.
