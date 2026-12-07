---
id: adr:open-pencil/20261208083000
title: Unified open-pencil-* crate naming, MIT license restoration, internal releases, and Wave 7 contracts
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-08T08:30:00Z
updated: 2026-12-08T08:30:00Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture, sot:open-pencil/delivery-and-ci, sot:open-pencil/public-surface]
  governs: [.spec, crates, meta, plugins, .github]
---

# Unified open-pencil-* crate naming, MIT license restoration, internal releases, and Wave 7 contracts

## Context

Waves 1-6 established the four-crate workspace (`op-{core,lua,mcp,cli}`) and `op.*` Lua bridge on `modootoday/main`. Continuing parity work with upstream `master` and internal ModooToday distribution revealed four naming, legal, and contract cleanups best resolved atomically before spawning Wave 7B parallel lanes:

1. Align workspace crate names and directories (`crates/open-pencil-{core,lua,mcp,cli}`) with upstream crate naming (`open-pencil-fig`, `open-pencil-scene-graph`) while retaining `publish = false` and binary name `openpencil`.
2. Unify the sandboxed Lua host bridge global to `openpencil.*` / `openpencil.doc.*` with stub types in `meta/openpencil.d.lua` and no legacy `op` global alias (`op == nil`).
3. Restore the root `LICENSE` preserving upstream MIT attribution (`Copyright (c) 2026 Danila Poyarkov and OpenPencil contributors`) alongside `Copyright (c) 2026 ModooToday contributors`.
4. Simplify `.github/workflows/release.yml` to GitHub Releases-only internal distribution (cross-OS archives, `.sha256`, `SHA256SUMS.txt`, CycloneDX 1.5 SBOM, and provenance attestations) without external Homebrew/Scoop package-manager push automation.
5. Freeze Wave 7B `PatchOp` extensions (`SetBounds`, `SetCornerRadius`, `SetStroke`, `SetAutoLayout`, `SetTextStyle`, `SetVariableBoolean`) and `DocumentEngine` read contracts (`ancestors`, `describe`, `sketch_inspect`) inside `crates/open-pencil-core` before parallel fan-out.

## Decision

Land all naming, license, release workflow simplification, and Wave 7B Rust contracts in one serial PR before Wave 7B parallel workers acquire crate leases, keeping explicit `version = "0.1.0"` on internal workspace dependencies so `deny.toml` (`wildcards = "deny"`) remains green without exceptions.

## Consequences

- Zero `op-core`/`op-lua`/`op-mcp`/`op-cli` or `op.*` global collisions across Wave 7B parallel lanes.
- Pure-Rust `.sketch` inspection reuses existing `rawzip`, `miniz_oxide`, and `serde_json` workspace dependencies with zero new external crates.
