# OpenPencil (ModooToday Lightweight Edition)

ModooToday's clean-slate, lightweight edition of OpenPencil on `modootoday/main`: a pure Rust headless core paired with a sandboxed Lua 5.4 plugin runtime for CLI automation and MCP agent tooling.

## Branch Policy

- `master`: Untouched fast-forward mirror of upstream `open-pencil/open-pencil:master`.
- `modootoday/main`: Default managed branch built from a clean orphan root with Specfold governance, strict Rust + Lua modularity, and PR-gated CI/CD.

## Planned Architecture

| Layer | Crate / Path | Responsibility |
| --- | --- | --- |
| Ring 0 (External) | `open-pencil-fig`, `open-pencil-scene-graph` | Upstream crates.io `.fig` parser and variable/binding resolution |
| Ring 1 (Core) | `crates/op-core` | Pure Rust document engine, query/diff IR, and path containment (`SafeRoot`) |
| Ring 2 (Plugins) | `crates/op-lua`, `plugins/` | Sandboxed Lua 5.4 host (`mlua`) and modular lint, analyzer, and exporter plugins |
| Ring 3 (MCP) | `crates/op-mcp` | Native Rust MCP server exposing core tools and dynamic Lua plugin tools |
| Ring 4 (CLI) | `crates/op-cli` | Single native binary (`openpencil`) composing core, Lua host, and MCP server |

## Governance

Design specifications, architecture decisions, master baseline inventory, and delivery rules live in `.spec/` and are validated by `specfold check`.
