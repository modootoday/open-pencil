# OpenPencil (ModooToday Lightweight Edition)

ModooToday's clean-slate, lightweight edition of OpenPencil on `modootoday/main`: a pure Rust headless core and lossless incremental patcher paired with a sandboxed Lua 5.4 plugin runtime for CLI automation and MCP 2025 agent tooling.

## Branch Policy

- `master`: Untouched fast-forward mirror of upstream `open-pencil/open-pencil:master`.
- `modootoday/main`: Default managed branch built from a clean orphan root with Specfold governance, strict Rust + Lua modularity, and PR-gated cross-OS CI/CD.

## Architecture

| Layer | Crate / Path | Responsibility |
| --- | --- | --- |
| Ring 0 (External) | `open-pencil-fig`, `open-pencil-scene-graph` | Upstream crates.io `.fig` parser and variable/binding resolution |
| Ring 1 (Core) | `crates/open-pencil-core` | Pure Rust `.fig` semantic inspection, schema-driven lossless patching, `SafeRoot` containment, design text reader, and optional `resvg` PNG preview (`--features render`) |
| Ring 2 (Plugins) | `crates/open-pencil-lua`, `plugins/`, `meta/` | Sandboxed Lua 5.4 host (`mlua`) with RAII hook guards, capability manifests, prompt rendering, generated `meta/openpencil.d.lua`, and `plugins.lock` SHA-256 verification |
| Ring 3 (MCP) | `crates/open-pencil-mcp` | MCP 2025 server with 900 KB output budgets, cursor pagination, `fig://doc` resources, Lua prompts, tool annotations, `fig_patch`/`fig_preview_patch`, and optional loopback HTTP (`--features http`) |
| Ring 4 (CLI) | `crates/open-pencil-cli` | Single native binary (`openpencil`) composing semantic inspect, `patch`, `lint`, `analyze`, `tokens`, `export`, optional `preview`, `plugin` management, and `mcp` |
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

## CLI Usage

All commands support global `--json`, `--root <dir>`, and `--plugins-dir <dir>` flags.

| Command | Purpose | Key Options |
| --- | --- | --- |
| `formats` | List supported container formats | `--json` |
| `info <file>` | Document page and variable summary | `--json` |
| `pages <file>` | List pages and occurrence counts | `--json` |
| `tree <file>` | Print flattened layer hierarchy | `--page <n>`, `--depth <n>` |
| `node <file> <id>` | Inspect a node summary or full detail | `--page <n>`, `--detail` |
| `find <file> <query>` | Case-insensitive substring layer search | `--page <n>` |
| `query <file> <sel>` | Structured selector (`kind:`, `type:`, `name:`, `id:`, `#`, `*`) | `--page <n>` |
| `variables <file>` | List or resolve variables across modes | `--resolve`, `--mode <id>`, `--collection <name>`, `--value-type <TYPE>` |
| `components <file>` | List component/symbol and state-group definitions | `--json` |
| `bindings <file>` | List layer-to-variable bindings | `--page <n>` |
| `fonts <file>` | Aggregate font family and style usage | `--json` |
| `specs <file>` | Collect spec and annotation records | `--json` |
| `diff <before> <after>` | Structural page diff or property-level node diff | `--page <n>`, `--nodes` |
| `patch <file>` | Lossless incremental Kiwi patch (dry-run by default) | `--rename`, `--set-text`, `--set-visible`, `--set-opacity`, `--set-fill`, `--ops-json`, `--output`, `--write` |
| `lint [file]` | Run Lua lint rules or auto-fix layers | `--page <n>`, `--max-depth <n>`, `--preset <recommended\|strict\|minimal>`, `--rule <id>`, `--list-rules`, `--fix`, `--write`, `--output` |
| `analyze <file>` | Run Lua design analyzers | `--kind <summary\|colors\|typography\|spacing\|clusters\|overlaps>`, `--page <n>` |
| `tokens <file>` | Extract resolved design tokens | `--format <dtcg\|css\|tailwind>`, `--mode <id>`, `--collection <name>`, `--value-type <TYPE>` |
| `export <file>` | Export page tree, code outline, or standalone SVG | `--format <markdown\|spec\|svg\|jsx\|tailwind-jsx\|html\|vue\|react\|component-map>`, `--page <n>` |
| `preview <file>` | Rasterize page wireframe SVG to PNG (`--features render`) | `--page <n>`, `--output <out.png>`, `--scale <f32>` |
| `plugin <action>` | List, run, eval, lock, or verify Lua 5.4 plugins | `list`, `run <plugin> <cmd>`, `eval <code>`, `verify`, `lock` |
| `mcp` | Start MCP 2025 server (stdio default) | `--http`, `--bind`, `--token`, `--scopes` (`--features http`) |

## Lua 5.4 Plugins

Plugins live under `plugins/<name>/plugin.lua`, declare explicit `capabilities` (`doc:read`, `doc:patch`), and are verified against `plugins.lock`.

| Plugin | Commands / MCP Tools | Purpose |
| --- | --- | --- |
| `hello` | `summary` | Report supported container formats |
| `lint` | `check` | Inspect layers (`recommended`, `strict`, `minimal` presets, rule filter, auto-fix ops) |
| `analyze` | `summary`, `colors`, `typography`, `spacing`, `clusters`, `overlaps` | Compute structural metrics, histograms, spacing, and overlap pairs |
| `tokens` | `extract`, `plan_import` | Emit resolved DTCG, CSS, or Tailwind tokens and plan `PatchOp` imports |
| `export` | `outline` | Render Markdown, spec, standalone SVG, HTML, JSX, Vue, React, or component maps |
| `pen` | `inspect` | Inspect `.pen` JSON theme variables, frames, and nodes |
| `drawio` | `inspect` | Inspect `.drawio`/`.dio` XML diagrams, vertices, and edges |
| `mermaid` | `inspect` | Inspect `.mmd`/`.mermaid` graph directions, nodes, and edges |

## MCP 2025 Server

Start via `openpencil mcp` (stdio) or `openpencil mcp --http --bind 127.0.0.1:8787 --token <secret>` (`--features http`). Responses enforce a `900_000`-byte budget with cursor pagination and narrowing hints.

| Surface | Exposed Identifiers |
| --- | --- |
| Core & Semantic Tools | `fig_formats`, `fig_info`, `fig_pages`, `fig_tree`, `fig_node`, `fig_node_detail`, `fig_page_details`, `fig_find`, `fig_query`, `fig_variables`, `fig_resolved_variables`, `fig_components`, `fig_bindings`, `fig_fonts`, `fig_specs`, `fig_diff`, `fig_diff_nodes`, `fig_patch`, `fig_preview_patch`, `fig_preview` (`--features render`) |
| Dynamic Plugin Tools | `plugin:<name>:<tool>` (e.g., `plugin:lint:check`, `plugin:tokens:extract`, `plugin:pen:inspect`, `plugin:drawio:inspect`, `plugin:mermaid:inspect`) |
| Resource Templates | `fig://doc/{path}/tree`, `fig://doc/{path}/variables`, `fig://doc/{path}/tokens/{format}`, `fig://doc/{path}/components`, `fig://doc/{path}/fonts`, `fig://doc/{path}/bindings` |
| Prompts | `plugin:lint:audit_layers`, `plugin:analyze:design_review` |

## Governance

Design specifications, architecture decisions, master baseline inventory, and delivery rules live in `.spec/` and are validated by `specfold check`.