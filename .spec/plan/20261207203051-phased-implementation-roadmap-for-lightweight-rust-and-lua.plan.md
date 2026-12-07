---
id: plan:open-pencil/20261207203051
title: Phased implementation roadmap for lightweight Rust and Lua CLI and MCP
status: active
created: 2026-12-07T20:30:51Z
updated: 2026-12-07T20:30:51Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture, sot:open-pencil/master-baseline-inventory]
  governs: [.spec]
---

# Phased implementation roadmap for lightweight Rust and Lua CLI and MCP

## Goal

Deliver a fast, lightweight, security-hardened `openpencil` Rust binary and Lua 5.4 plugin ecosystem on `modootoday/main` through small, PR-gated milestones.

## Steps

1. **Phase 0 — Canon, Governance & Clean Baseline (Current PR)**:
   - Initialize clean orphan `modootoday/main` while preserving `master` as upstream mirror.
   - Canonize structural conventions, `arks` governance/CI/CD rules, zero-exception `master` inventory, and Rust+Lua architecture under `.spec/`.
   - Enable `CI gate`, `PR title`, `Public surface drift`, `Upstream Mirror Sync`, and GitHub Rulesets.
2. **Phase 1 — Ring 0 & Ring 1 (`crates/open-pencil-core`)**:
   - Initialize root Cargo workspace (`rust-toolchain.toml`, strict `clippy.toml`, `deny.toml`).
   - Implement `open-pencil-core` wrapping `open-pencil-fig 0.3.0` and `open-pencil-scene-graph 0.2.0` (`FigDocument`, `info`, `pages`, `tree`, `find`, `query`, `variables`, `diff`, `SafeRoot` containment) with `.fig` fixture tests.
3. **Phase 2 — Ring 2 (`crates/open-pencil-lua`)**:
   - Embed Lua 5.4 (`mlua` vendored) with fail-closed stdlib sandbox (`TABLE|STRING|MATH|UTF8`), memory/fuel limits, `SafeRoot`-gated `openpencil.*` host callbacks, and `plugins/<name>/plugin.lua` discovery/manifest validation.
4. **Phase 3 — Ring 3 & Ring 4 (`crates/open-pencil-mcp` + `crates/open-pencil-cli`)**:
   - Build native Rust stdio JSON-RPC 2.0 MCP server (`open-pencil-mcp`) serving core `.fig` tools + dynamic `plugin:<name>:<tool>` tools.
   - Build `clap` CLI (`open-pencil-cli`, bin `openpencil`) covering inspection, `plugin {list,run,eval}`, and `mcp`, plus `cargo-deny`/`cargo-shear` CI checks.
5. **Phase 4 — Official Lua 5.4 Plugin Pack (`plugins/`)**:
   - Ship standard Lua plugins for design linting, analyzers (`colors`, `typography`, `spacing`, `overlaps`), and exporters (`css`, `tailwind`, `dtcg`, `jsx`, `md`).
6. **Phase 5 — Cross-OS Release (`modoo-v*`)**:
   - Add cross-OS release workflow (`ubuntu-24.04`, `windows-2025`, `macos-15`) with `SHA256SUMS`, CycloneDX SBOM, and provenance attestations.

## Record

- Phase 0 authored in PR #1 (`agy/gov/specfold-canon-and-rust-lua-design`).
- Phases 0-5 completed across PRs #2-#8 (clean orphan core, Lua 5.4 SDK + `meta/openpencil.d.lua` + `plugins.lock`, lossless incremental `.fig` patcher, MCP 2025 + optional HTTP, optional `resvg` PNG preview, and cross-OS CI/supply-chain gates).
