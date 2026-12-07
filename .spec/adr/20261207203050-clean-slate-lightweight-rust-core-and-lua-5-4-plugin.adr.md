---
id: adr:open-pencil/20261207203050
title: Clean-slate lightweight Rust Core and Lua 5.4 Plugin architecture
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-07T20:30:50Z
updated: 2026-12-07T20:30:50Z
rel:
  depends_on: [sot:open-pencil/structural-conventions, sot:open-pencil/rust-lua-architecture]
  governs: [.spec]
---

# Clean-slate lightweight Rust Core and Lua 5.4 Plugin architecture

## Context

Upstream `master@16921e067` has grown into a 67-workspace JS/TS/Bun/Tauri/Cloud monorepo installing 1,494 npm packages (~11 minutes cold install on Windows) while duplicating `.fig` and `scene-graph` readers in TypeScript and Rust. Our primary goals on `modootoday/main` are advancing headless CLI automation and MCP agent tooling with minimal footprint, fast cold builds, and clean extensibility.

## Decision

1. Initialize `modootoday/main` from a clean-slate orphan root with zero Node/Bun/npm/Tauri/browser dependencies, while preserving `master` as an untouched 100% fast-forward mirror of `open-pencil/open-pencil:master`.
2. Adopt upstream's already-published pure Rust crates (`open-pencil-fig = "0.3.0"` and `open-pencil-scene-graph = "0.2.0"`) as Ring 0 foundations rather than re-implementing Kiwi binary parsing or maintaining a TypeScript engine.
3. Cap the Rust workspace at 4 strictly layered crates (`open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `open-pencil-cli`) and embed a fail-closed Lua 5.4 sandbox (`mlua` vendored) so lint rules, design analyzers, code/token exporters, and custom agent tools evolve as lightweight `plugins/<name>/plugin.lua` scripts.

## Consequences

- Cold environment setup drops from ~11 minutes / 1,494 npm packages to a standard Cargo toolchain and a single stripped native binary (`openpencil`).
- Upstream `.fig` format improvements arrive cleanly via crates.io upgrades tracked by `upstream-sync.yml`, avoiding constant 3-way Git merge conflicts across TypeScript UI files.
- Browser CanvasKit/Skia pixel rendering, Tauri desktop UI, and Cloud SaaS are intentionally dropped from `modootoday/main`; any future raster/layout capability requires an explicit superseding ADR.
