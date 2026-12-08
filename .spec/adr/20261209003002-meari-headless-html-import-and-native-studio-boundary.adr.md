---
id: adr:open-pencil/20261209003002
title: Meari integration boundary for headless HTML import and native Studio
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-09T00:30:02Z
updated: 2026-12-09T00:30:02Z
rel:
  depends_on: [adr:open-pencil/20261209003001, sot:open-pencil/delivery-and-ci]
  governs: [Cargo.toml, deny.toml, crates, studio, .spec]
---

# Meari integration boundary for headless HTML import and native Studio

## Context

`open-pencil` requires headless HTML/CSS layout resolution (`--features html-import`) and an optional pure-Rust native desktop Studio (`--features studio`) powered by ModooToday's `meari` framework (`CustomPaintSurface`, `ComputedTreeSnapshot`, React/TSX + Tailwind UI, `VirtualList`, `SplitPane`, `NativeMenuPort`, `FileDialogPort`, `ClipboardPort`). Crates.io `meari 0.3.0` predates those APIs (`#5-#8` on `modootoday/meari`).

## Decision

1. **Clean crate consumption (zero vendoring/copying)**:
   - NEVER copy `meari` Rust source files into `open-pencil`. Consume `meari` crates via Cargo (`git = "https://github.com/modootoday/meari"`, pinned to exact commit `be3ac723ec283c24dbedd93d94ad297af231eedc`, migrating to crates.io semver `0.4.x` once published).
   - Authorize ONLY `https://github.com/modootoday/meari` in `deny.toml` `allow-git` while keeping `wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, zero `osv-scanner` ignores, and `cargo-shear` clean.
2. **Strict feature isolation**:
   - `html-import` pulls ONLY headless `meari-dom` (`default-features = false`, `features = ["system-fonts", "svg"]`) and `meari-html` (zero `winit`/`wgpu`/`rfd`/display-server deps).
   - `studio` composes `meari`, `meari-dom`, `meari-html`, `meari-paint`, `meari-platform` (`features = ["window"]`), `anyrender`, `anyrender_vello_cpu`, `softbuffer`, and `winit` (`default-features = false`, omitting `wayland-csd-adwaita`) inside `open-pencil-cli` under `#[cfg(feature = "studio")]` so `Cargo.lock` remains free of unmaintained `ttf-parser` (`RUSTSEC-2026-0192`) with zero `osv-scanner` ignores, Skia C++, or Node/JS.
3. **Headless CI testability**:
   - Structure `crates/open-pencil-cli/src/studio/` and `studio/` so offscreen frame synthesis, `CustomPaintSurface` scene recording, pointer/selection state, and inspector updates run cleanly in headless unit/E2E tests without a display server.

## Consequences

- Both headless HTML->`.fig` conversion and native desktop Studio share `meari`'s pure-Rust stack with zero Node.js/Bun/Skia C++ bloat and zero duplication of `meari` source code.
