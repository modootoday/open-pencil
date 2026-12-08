---
id: adr:open-pencil/20261209003001
title: Optional Cargo feature matrix preserving ultra-light default binary
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-09T00:30:01Z
updated: 2026-12-09T00:30:01Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture, sot:open-pencil/structural-conventions]
  governs: [Cargo.toml, crates, .spec]
---

# Optional Cargo feature matrix preserving ultra-light default binary

## Context

Absorbing `taffy` flexbox/grid layout, 2D path boolean operations, pure-Rust PDF generation, headless HTML/CSS parsing, and the native desktop Studio must NOT bloat the default CLI/MCP `openpencil` binary (`--no-default-features` / default features empty) or violate the 4-crate hard cap.

## Decision

1. **Zero-heavy-default feature policy (`default = []`)**:
   - Preserve `default = []` across `open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, and `open-pencil-cli`.
   - `--no-default-features` excludes `meari*`, `taffy`, `kurbo`, `i_overlay`, `resvg`, `pdf-writer`, `winit`, `wgpu`, `vello`, and `tiny_http_dh`, keeping the stripped release binary ultra-light (`< 9 MiB` with `opt-level = "z"`, `lto = true`, `strip = true`).
2. **Explicit opt-in feature graph**:
   - `layout`: `taffy` Auto-Layout tree computation (`compute_layout`, `fig_layout`).
   - `vector`: `kurbo` + `i_overlay` pure-Rust 2D boolean path operations (`union`, `subtract`, `intersect`, `exclude`).
   - `render`: `resvg` pure-Rust SVG rasterization and deterministic RGBA `diff_pixels` comparison.
   - `pdf`: `render` + `pdf-writer` pure-Rust SVG-to-PDF vector/page export (`export_pdf`, `fig_export_pdf`).
   - `html-import`: headless `meari-dom` + `meari-html` (`ComputedTreeSnapshot`) HTML/CSS -> `.fig` import without windowing or GPU crates.
   - `http`: loopback `tiny_http_dh` Streamable HTTP MCP transport with `/health` and Bearer token auth.
   - `studio`: `render` + `layout` + `meari` + `meari-native` (`window`, CPU+softbuffer) + `meari-platform` + `meari-paint` (`CustomPaintSurface`) launching `openpencil studio`.

## Consequences

- Default `openpencil` installs and CI smoke builds stay fast and compact (`~7.5-9.0 MiB`).
- Heavy layout, PDF, HTML import, and desktop Studio workloads remain opt-in within the exact 4-crate workspace.
