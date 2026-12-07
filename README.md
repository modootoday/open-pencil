# OpenPencil (ModooToday Lightweight Edition)

ModooToday's clean-slate, lightweight edition of OpenPencil on `modootoday/main`: a pure Rust headless core and lossless incremental patcher paired with a sandboxed Lua 5.4 plugin runtime for CLI automation and MCP 2025 agent tooling.

## Branch Policy

- `master`: Untouched fast-forward mirror of upstream `open-pencil/open-pencil:master`.
- `modootoday/main`: Default managed branch built from a clean orphan root with Specfold governance, strict Rust + Lua modularity, and PR-gated cross-OS CI/CD.

## Architecture

| Layer | Crate / Path | Responsibility |
| --- | --- | --- |
| Ring 0 (External) | `open-pencil-fig`, `open-pencil-scene-graph` | Upstream crates.io `.fig` parser and variable/binding resolution |
| Ring 1 (Core) | `crates/op-core` | Pure Rust `.fig` inspection, schema-driven lossless incremental patching, `SafeRoot` containment, and optional `resvg` PNG preview (`--features render`) |
| Ring 2 (Plugins) | `crates/op-lua`, `plugins/`, `meta/` | Sandboxed Lua 5.4 host (`mlua`) with RAII hook guards, capability manifests, prompt rendering, generated `meta/op.d.lua`, and `plugins.lock` SHA-256 verification |
| Ring 3 (MCP) | `crates/op-mcp` | MCP 2025 server with 900 KB output budgets, cursor pagination, `fig://doc` resources, Lua prompts, tool annotations, `fig_patch`, and optional loopback HTTP (`--features http`) |
| Ring 4 (CLI) | `crates/op-cli` | Single native binary (`openpencil`) composing inspect, `patch`, `lint --fix`, optional `preview`, `plugin` management, and `mcp` |
| Agent Skill | `skills/open-pencil/` | Standalone Agent Skill specification for native `openpencil` CLI and MCP workflows |

## Quick Start

```sh
# Build default ultra-light binary (stdio MCP + .fig reader/patcher + Lua 5.4 sandbox)
cargo build --release --locked --bin openpencil

# Build full-featured binary (+ Streamable HTTP MCP and pure-Rust resvg PNG preview)
cargo build --release --locked --all-features --bin openpencil

# Verify plugin SHA-256 integrity
openpencil plugin verify --lockfile plugins.lock
```

## Governance

Design specifications, architecture decisions, master baseline inventory, and delivery rules live in `.spec/` and are validated by `specfold check`.
