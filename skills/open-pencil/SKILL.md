---
name: open-pencil
description: Headless pure-Rust CLI, lossless .fig patcher, sandboxed Lua 5.4 plugin host, and MCP 2025 server for Figma (.fig, .jam, .deck) files. Use when inspecting design trees, querying nodes, extracting tokens, diffing pages, linting/auto-fixing layers, or automating .fig workflows without Node or browser runtimes.
---

# OpenPencil (Rust + Lua 5.4 CLI & MCP)

Lightweight single-binary headless tooling built from 4 workspace crates (`op-core`, `op-lua`, `op-mcp`, `op-cli`) and sandboxed Lua 5.4 plugins (`plugins/`).

## Installation & Feature Profiles

- **Default binary** (zero-Tokio stdio MCP + pure-Rust `.fig` reader/patcher + Lua 5.4 sandbox):
  ```sh
  cargo build --release --locked --bin openpencil
  ```
- **Full binary** (adds Streamable HTTP `--features http` and pure-Rust `resvg` PNG preview `--features render`):
  ```sh
  cargo build --release --locked --all-features --bin openpencil
  ```

## Core CLI Commands

Pass `--json` for structured output and `--root <dir>` to enforce `SafeRoot` symlink-safe containment.

- `openpencil formats` — list supported container formats (`.fig`, `.jam`, `.deck`, read/write capabilities).
- `openpencil info <file>` — print document page counts, variable collection counts, and summary metadata.
- `openpencil pages <file>` — list pages and occurrence counts.
- `openpencil tree <file> [--page 0] [--depth <n>]` — print flattened layer hierarchy.
- `openpencil node <file> <node_id> [--page 0]` — inspect one node by canonical `session:local` GUID.
- `openpencil find <file> <query> [--page <n>]` — case-insensitive substring layer search.
- `openpencil query <file> <selector> [--page <n>]` — structured selector query (`kind:`, `type:`, `name:`, `id:`, `#`, `*`).
- `openpencil variables <file>` — inspect variable collections and design variables.
- `openpencil diff <before> <after> [--page 0]` — deterministic structural diff across two `.fig` files.
- `openpencil patch <file> [--rename id=name] [--set-text id=text] [--set-visible id=bool] [--set-opacity id=f32] [--set-fill id=#RRGGBB] [--ops-json <json>] [--output <out>] [--write]` — lossless incremental Kiwi patch (defaults to dry-run; pass `--write` to save atomically).
- `openpencil lint <file> [--page <n>] [--max-depth <n>] [--fix] [--write] [--output <out>]` — run Lua lint rules and optionally fix unnamed/duplicate layers.
- `openpencil preview <file> [--page 0] --output <out.png> [--scale 1.0]` *(requires `render` feature)* — rasterize wireframe SVG to PNG using pure-Rust `resvg`.

## Lua 5.4 Plugin Workflow

- Manifests live under `plugins/<name>/plugin.lua` with LuaCATS type stubs in `meta/op.d.lua`.
- Plugins run inside a fail-closed Lua 5.4 sandbox (`TABLE | STRING | MATH | UTF8`, `io`/`os`/`package`/`debug`/`ffi` disabled, RAII instruction fuel hook cleanup, 32 MiB memory ceiling).
- Every host document access requires explicit `capabilities = { "doc:read" }` (and `"doc:patch"` for `op.patch`).
- Integrity verification:
  - `openpencil plugin list` — list plugins, declared commands, MCP tools, and prompts.
  - `openpencil plugin run <plugin> <command> [--input '{}']` — execute an official plugin command (`lint check`, `analyze summary`, `tokens extract`, `export outline`, `hello summary`).
  - `openpencil plugin verify [--lockfile plugins.lock]` — verify SHA-256 checksums of every `plugin.lua`.
  - `openpencil plugin lock [--lockfile plugins.lock]` — regenerate `plugins.lock`.

## MCP 2025 Server (`openpencil mcp`)

- Default stdio JSON-RPC 2.0 server (`--features http` adds `--http --bind 127.0.0.1:8787 --token <secret> --scopes mcp,rpc,files`).
- Enforces `MAX_RESULT_BYTES = 900_000` with structured narrowing hints (`max_depth`, `root_id`, `node_types`, `cursor`, `limit`).
- Exposes:
  - Core tools: `fig_formats`, `fig_info`, `fig_pages`, `fig_tree`, `fig_node`, `fig_find`, `fig_query`, `fig_variables`, `fig_diff`, `fig_patch`, and optional `fig_preview` (`image/png`).
  - Dynamic plugin tools: `plugin:<name>:<tool>`.
  - Resources & Templates: `fig://doc/{path}/tree`, `fig://doc/{path}/variables`, `fig://doc/{path}/tokens/{format}`.
  - Lua-backed Prompts: `plugin:lint:audit_layers`, `plugin:analyze:design_review`.
