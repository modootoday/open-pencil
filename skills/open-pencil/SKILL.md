---
name: open-pencil
description: Headless pure-Rust CLI, lossless .fig patcher, sandboxed Lua 5.4 plugin host, and MCP 2025 server for Figma (.fig, .jam, .deck), Sketch (.sketch), and interchange (.pen, .drawio, .mermaid) files. Use when inspecting design trees, node ancestors/bounds/details, resolved variables, components, bindings, fonts, specs, diffing or patching documents, extracting or importing tokens, linting/fixing layers, exporting code or diagrams, or running MCP automation without Node or browser runtimes.
license: MIT
compatibility: Requires the native openpencil CLI binary (built from crates/open-pencil-cli)
metadata:
  author: ModooToday
  version: "0.2.0"
---

# OpenPencil (Rust + Lua 5.4 CLI & MCP)

Lightweight single-binary headless tooling built from 4 workspace crates (`open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `open-pencil-cli`) and sandboxed Lua 5.4 plugins (`plugins/`).

## Feature Profiles

- **Default binary** (stdio MCP + pure-Rust `.fig`/`.sketch` reader + lossless `.fig` patcher + Lua 5.4 sandbox):
  ```sh
  cargo build --release --locked --bin openpencil
  ```
- **Full binary** (adds Streamable HTTP `--features http` and pure-Rust `resvg` PNG preview `--features render`):
  ```sh
  cargo build --release --locked --all-features --bin openpencil
  ```

## Core Capabilities

- **Document inspection & diffing**: inspect `.fig`/`.jam`/`.deck` and `.sketch` files (`info`, `pages`, `tree`, `node --detail`, `find`, `query`, `variables --resolve`, `components`, `bindings`, `fonts`, `specs`, `sketch`, `diff [create|show|apply|jsx]`).
- **Lossless incremental patching**: modify `.fig` records via Kiwi wire-level patching (`patch` with dry-run default and atomic `--write`), supporting names, text, visibility, opacity, fills, bounds, corner radius, strokes, auto-layout, text styles, and boolean/string/float/color variables.
- **Sandboxed Lua 5.4 plugins**: run lint rules (`lint` with presets and `--fix`), design analyzers (`analyze`), DTCG/CSS/Tailwind token extraction & import (`tokens`), exports (`markdown`, `spec`, `svg`, `jsx`, `tailwind-jsx`, `html`, `vue`, `react`, `component-map`, `storybook`, plus `drawio` and `mermaid` plugins), and `.pen`/`.drawio`/`.mermaid` inspection through `openpencil.*` and `openpencil.doc.*`.
- **MCP 2025 server**: serve tools, `fig://doc` resources, and Lua prompts over stdio or bearer-scoped loopback HTTP (`--http`) with `ToolPolicy` (`--disable-tool`, `--no-eval`), unauthenticated `GET /health`, and `900_000`-byte response budgets.
- **Containment & integrity**: enforce symlink-safe `SafeRoot` path resolution via `--root <dir>` and verify plugin SHA-256 checksums against `plugins.lock`.

## Reference Guides

Load the focused reference guide matching your task:

- [CLI Command Reference](references/cli.md): complete syntax for inspection, `diff`, extended `patch`, `lint`, `analyze`, `tokens`, `export`, `sketch`, `tool`, `libraries`, `plugin`, and `mcp config`.
- [Lua 5.4 Plugin & Sandbox Guide](references/lua-plugins.md): `plugins/<name>/plugin.lua` manifest contract, `openpencil.*` / `openpencil.doc.*` bridge, `doc:read` / `doc:patch` capabilities, `meta/openpencil.d.lua`, `plugins.lock`, and sandbox limits.
- [MCP 2025 Server Setup](references/mcp-setup.md): stdio setup, `mcp config`, `ToolPolicy`, `--http` bearer auth + `GET /health`, tools, resources, prompts, and response budgets.
