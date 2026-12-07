---
name: open-pencil
description: Headless pure-Rust CLI, lossless .fig patcher, sandboxed Lua 5.4 plugin host, and MCP 2025 server for Figma (.fig, .jam, .deck) and interchange (.pen, .drawio, .mermaid) files. Use when inspecting design trees, node styles, resolved variables, components, bindings, fonts, specs, diffing pages, extracting tokens, linting/fixing layers, or automating design workflows without Node or browser runtimes.
---

# OpenPencil (Rust + Lua 5.4 CLI & MCP)

Lightweight single-binary headless tooling built from 4 workspace crates (`open-pencil-core`, `open-pencil-lua`, `open-pencil-mcp`, `open-pencil-cli`) and sandboxed Lua 5.4 plugins (`plugins/`).

## Installation & Feature Profiles

- **Default binary** (zero-Tokio stdio MCP + pure-Rust `.fig` reader/patcher + Lua 5.4 sandbox):
  ```sh
  cargo build --release --locked --bin openpencil
  ```
- **Full binary** (adds Streamable HTTP `--features http` and pure-Rust `resvg` PNG preview `--features render`):
  ```sh
  cargo build --release --locked --all-features --bin openpencil
  ```

## CLI Commands

Pass `--json` for structured output and `--root <dir>` to enforce `SafeRoot` symlink-safe containment.

### Document & Semantic Inspection
- `openpencil formats` — list supported container formats (`.fig`, `.jam`, `.deck`, read/write capabilities).
- `openpencil info <file>` — print page counts, variable collection counts, and summary metadata.
- `openpencil pages <file>` — list pages and occurrence counts.
- `openpencil tree <file> [--page 0] [--depth <n>]` — print flattened layer hierarchy.
- `openpencil node <file> <node_id> [--page 0] [--detail]` — inspect node summary or full detail (`--detail`: bounds, fills, strokes, text style, auto-layout, bound variables).
- `openpencil find <file> <query> [--page <n>]` — case-insensitive substring layer search.
- `openpencil query <file> <selector> [--page <n>]` — structured selector query (`kind:`, `type:`, `name:`, `id:`, `#`, `*`).
- `openpencil variables <file> [--resolve] [--mode <id>] [--collection <name>] [--value-type <TYPE>]` — list variable collections/variables or resolve mode values with `--resolve`.
- `openpencil components <file>` — list component/symbol and state-group definitions with variant counts.
- `openpencil bindings <file> [--page <n>]` — list layer-to-variable bindings.
- `openpencil fonts <file>` — aggregate font family and style usage counts across text layers.
- `openpencil specs <file>` — collect spec and annotation records present in the document.
- `openpencil diff <before> <after> [--page 0] [--nodes]` — structural page diff or property-level node diff with `--nodes`.

### Patching, Linting & Plugin Ergonomics
- `openpencil patch <file> [--rename id=name] [--set-text id=text] [--set-visible id=bool] [--set-opacity id=f32] [--set-fill id=#RRGGBB] [--ops-json <json>] [--output <out>] [--write]` — lossless incremental Kiwi patch (defaults to dry-run; pass `--write` to save atomically).
- `openpencil lint [file] [--page <n>] [--max-depth <n>] [--preset <recommended|strict|minimal>] [--rule <id>] [--list-rules] [--fix] [--write] [--output <out>]` — run Lua lint rules, list available rules (`--list-rules`), or auto-fix layers (`--fix`).
- `openpencil analyze <file> [--kind <summary|colors|typography|spacing|clusters|overlaps>] [--page <n>]` — run Lua design analyzers.
- `openpencil tokens <file> [--format <dtcg|css|tailwind>] [--mode <id>] [--collection <name>] [--value-type <TYPE>]` — extract resolved design tokens.
- `openpencil export <file> [--format <markdown|spec|svg|jsx|tailwind-jsx|html|vue|react|component-map>] [--page 0]` — export page structure, code outlines, or standalone SVG.
- `openpencil preview <file> [--page 0] --output <out.png> [--scale 1.0]` *(requires `render` feature)* — rasterize wireframe SVG to PNG using pure-Rust `resvg`.

## Lua 5.4 Plugin Workflow

- Manifests live under `plugins/<name>/plugin.lua` with LuaCATS type stubs in `meta/openpencil.d.lua`.
- Plugins run inside a fail-closed Lua 5.4 sandbox (`TABLE | STRING | MATH | UTF8`, `io`/`os`/`package`/`debug`/`ffi`/`print`/`warn` disabled, RAII instruction fuel hook cleanup, 32 MiB memory ceiling).
- Host document access requires explicit `capabilities = { "doc:read" }` (and `"doc:patch"` for `openpencil.patch`). `openpencil.read_text` enforces `SafeRoot` containment and an extension allowlist (`.pen`, `.drawio`, `.dio`, `.mmd`, `.mermaid`, `.svg`, `.json`, `.md`, `.txt`).
- Official plugins:
  - Design & tokens: `hello` (`summary`), `lint` (`check`), `analyze` (`summary`, `colors`, `typography`, `spacing`, `clusters`, `overlaps`), `tokens` (`extract`, `plan_import`), `export` (`outline`).
  - Interchange inspectors: `pen` (`inspect` for `.pen` JSON), `drawio` (`inspect` for `.drawio`/`.dio` XML), `mermaid` (`inspect` for `.mmd`/`.mermaid` diagrams).
- Management commands:
  - `openpencil plugin list` — list plugins, declared commands, MCP tools, and prompts.
  - `openpencil plugin run <plugin> <command> [--input '{}']` — execute a plugin command (e.g. `pen inspect`, `drawio inspect`, `mermaid inspect`).
  - `openpencil plugin eval <code> [--input '{}']` — run an inline Lua 5.4 snippet in the sandbox.
  - `openpencil plugin verify [--lockfile plugins.lock]` — verify SHA-256 checksums of every `plugin.lua`.
  - `openpencil plugin lock [--lockfile plugins.lock]` — regenerate `plugins.lock`.

## MCP 2025 Server (`openpencil mcp`)

- Default stdio JSON-RPC 2.0 server (`--features http` adds `--http --bind 127.0.0.1:8787 --token <secret> --scopes mcp,rpc,files`).
- Enforces `MAX_RESULT_BYTES = 900_000` with structured narrowing hints (`max_depth`, `root_id`, `node_types`, `cursor`, `limit`).
- Core & semantic tools: `fig_formats`, `fig_info`, `fig_pages`, `fig_tree`, `fig_node`, `fig_node_detail`, `fig_page_details`, `fig_find`, `fig_query`, `fig_variables`, `fig_resolved_variables`, `fig_components`, `fig_bindings`, `fig_fonts`, `fig_specs`, `fig_diff`, `fig_diff_nodes`, `fig_patch`, `fig_preview_patch`, and optional `fig_preview` (`image/png`).
- Dynamic plugin tools: `plugin:<name>:<tool>` (including `plugin:pen:inspect`, `plugin:drawio:inspect`, `plugin:mermaid:inspect`).
- Resource templates: `fig://doc/{path}/tree`, `fig://doc/{path}/variables`, `fig://doc/{path}/tokens/{format}`, `fig://doc/{path}/components`, `fig://doc/{path}/fonts`, `fig://doc/{path}/bindings`.
- Lua-backed prompts: `plugin:lint:audit_layers`, `plugin:analyze:design_review`.