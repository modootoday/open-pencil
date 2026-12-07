# OpenPencil (ModooToday Lightweight Edition)

ModooToday's clean-slate, lightweight edition of OpenPencil on `modootoday/main`: a pure Rust headless core and lossless incremental patcher paired with a sandboxed Lua 5.4 plugin runtime for CLI automation and MCP 2025 agent tooling.

## Branch Policy

- `master`: Untouched fast-forward mirror of upstream `open-pencil/open-pencil:master`.
- `modootoday/main`: Default managed branch with strict Rust + Lua modularity, Specfold governance, and PR-gated cross-OS CI/CD.

## Architecture

| Layer | Crate / Path | Responsibility |
| --- | --- | --- |
| Ring 0 (External) | `open-pencil-fig`, `open-pencil-scene-graph` | Upstream crates.io `.fig` parser and variable/binding resolution |
| Ring 1 (Core) | `crates/open-pencil-core` | Pure Rust `.fig` semantic inspection (`ancestors`, `describe`), lossless Kiwi patching (14 `PatchOp` variants), pure-Rust `.sketch` ZIP+JSON inspection, `SafeRoot` containment, and optional `resvg` PNG preview (`--features render`) |
| Ring 2 (Plugins) | `crates/open-pencil-lua`, `plugins/`, `meta/` | Sandboxed Lua 5.4 host (`mlua`) with RAII hook guards, capability manifests, prompt rendering, generated `meta/openpencil.d.lua`, and `plugins.lock` SHA-256 verification |
| Ring 3 (MCP) | `crates/open-pencil-mcp` | MCP 2025 server with `ToolPolicy`, `900_000`-byte output budgets, cursor pagination, `fig://doc` resources, Lua prompts, tool annotations, `fig_patch`/`fig_preview_patch`/`fig_import_tokens`, and optional loopback HTTP (`--features http`) with `GET /health` |
| Ring 4 (CLI) | `crates/open-pencil-cli` | Single native binary (`openpencil`) composing semantic inspect, `sketch`, `diff`, `patch`, `lint`, `analyze`, `tokens`, `export`, `tool`, `libraries`, optional `preview`, `plugin`, and `mcp` |
| Agent Skill | `skills/open-pencil/` | `agentskills.io`-compliant skill entrypoint and progressive references (`cli.md`, `lua-plugins.md`, `mcp-setup.md`) |

## Quick Start

```sh
# Build default ultra-light binary (stdio MCP + .fig/.sketch reader + .fig patcher + Lua 5.4 sandbox)
cargo build --release --locked --bin openpencil

# Build full-featured binary (+ Streamable HTTP MCP and pure-Rust resvg PNG preview)
cargo build --release --locked --all-features --bin openpencil

# Verify plugin SHA-256 integrity
openpencil plugin verify --lockfile plugins.lock
```

## CLI Usage

All commands support global `--json`, `--root <dir>`, and `--plugins-dir <dir>` flags. See [skills/open-pencil/references/cli.md](skills/open-pencil/references/cli.md) for complete flags.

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
| `sketch <file.sketch>` | Pure-Rust `.sketch` ZIP+JSON inspection | `--json` |
| `diff` | Compare documents or manage JSON diff patches | `<before> <after> [--nodes]`, `create`, `show`, `apply`, `jsx` |
| `patch <file>` | Lossless incremental Kiwi patch (dry-run by default) | `--rename`, `--set-text`, `--set-visible`, `--set-opacity`, `--set-fill`, `--set-bounds`, `--set-radius`, `--set-stroke`, `--set-layout`, `--set-text-style`, `--set-var-bool`, `--ops-json`, `--output`, `--write` |
| `lint [file]` | Run 19 Lua lint rules or auto-fix layers | `--page <n>`, `--max-depth <n>`, `--preset <minimal\|recommended\|strict\|a11y\|design-system>`, `--rule <id>`, `--list-rules`, `--fix`, `--write`, `--output` |
| `analyze <file>` | Run Lua design analyzers | `--kind <summary\|colors\|typography\|spacing\|clusters\|overlaps>`, `--page <n>` |
| `tokens` | Extract resolved tokens or import DTCG JSON | `<file> --format <dtcg\|css\|tailwind>`, `import <tokens.json> <file.fig> [--write]` |
| `export <file>` | Export page tree, code outline, SVG, or Storybook story | `--format <markdown\|spec\|svg\|jsx\|tailwind-jsx\|html\|vue\|react\|component-map\|storybook>`, `--page <n>` |
| `preview <file>` | Rasterize page wireframe SVG to PNG (`--features render`) | `--page <n>`, `--output <out.png>`, `--scale <f32>` |
| `tool` | Inspect or invoke MCP tools directly from CLI | `list`, `describe <name>`, `call <name> [--args '{}']` |
| `libraries` | List or publish `.fig` component library catalogs | `list [dir]`, `publish <file.fig> [--output <catalog.json>]` |
| `plugin <action>` | List, run, eval, lock, or verify Lua 5.4 plugins | `list`, `run <plugin> <cmd>`, `eval <code>`, `verify`, `lock` |
| `mcp` | Start MCP 2025 server or generate client config | `config`, `--disable-tool <NAME>`, `--no-eval`, `--http`, `--bind`, `--token`, `--scopes` |

## Pure-Rust `.sketch` Inspection

`open-pencil-core` inspects `.sketch` ZIP+JSON archives natively using `rawzip`, `miniz_oxide`, and `serde_json` with `SafeRoot` containment and strict decompression-bomb limits (32 MiB archive ceiling, 512 entries max, 4 MiB per JSON entry, 16 MiB total decompressed). Verified offline against `verify/fixtures/minimal.sketch`.

## Lua 5.4 Plugins

Plugins live under `plugins/<name>/plugin.lua`, declare explicit `capabilities` (`doc:read`, `doc:patch`), run inside a 32 MiB / 1M-instruction sandbox (`openpencil.*` / `openpencil.doc.*`), and are verified against `plugins.lock`. See [skills/open-pencil/references/lua-plugins.md](skills/open-pencil/references/lua-plugins.md).

| Plugin | Commands / MCP Tools | Purpose |
| --- | --- | --- |
| `hello` | `summary` | Report supported container formats |
| `lint` | `check` | Inspect layers across 19 rules (`minimal`, `recommended`, `strict`, `a11y`, `design-system`), filter by `--rule`, and emit `fix_ops` (`rename_node`, `set_visible`, `set_bounds`) |
| `analyze` | `summary`, `colors`, `typography`, `spacing`, `clusters`, `overlaps` | Compute structural metrics, histograms, spacing, and overlap pairs |
| `tokens` | `extract`, `plan_import` | Emit resolved DTCG, CSS, or Tailwind tokens and plan `PatchOp` imports |
| `export` | `outline` | Render Markdown, spec, standalone SVG, HTML, JSX, Tailwind JSX, Vue, React, component maps, or Storybook `.stories.tsx` templates |
| `pen` | `inspect` | Inspect `.pen` JSON theme variables, frames, and nodes |
| `drawio` | `inspect`, `export` | Inspect `.drawio`/`.dio` XML diagrams and export `.fig` trees to `<mxfile>` XML |
| `mermaid` | `inspect`, `export` | Inspect `.mmd`/`.mermaid` graphs and export `.fig` trees to `flowchart TD` syntax |

## MCP 2025 Server

Start via `openpencil mcp` (stdio), print client configs via `openpencil mcp config`, or launch loopback HTTP with `openpencil mcp --http --bind 127.0.0.1:8787 --token <secret>` (`--features http`). `ToolPolicy` (`--disable-tool <NAME>`, `--no-eval`) filters exposed tools on both `tools/list` and `tools/call`. In HTTP mode, `POST /mcp` enforces Bearer token scopes while `GET /health` returns unauthenticated `200 OK` readiness JSON. Responses enforce a `900_000`-byte budget with cursor pagination and narrowing hints. See [skills/open-pencil/references/mcp-setup.md](skills/open-pencil/references/mcp-setup.md).

| Surface | Exposed Identifiers |
| --- | --- |
| Core & Semantic Tools | `fig_formats`, `fig_info`, `fig_pages`, `fig_tree`, `fig_node`, `fig_node_detail`, `fig_page_details`, `fig_find`, `fig_query`, `fig_ancestors`, `fig_bounds`, `fig_describe`, `fig_variables`, `fig_resolved_variables`, `fig_components`, `fig_bindings`, `fig_fonts`, `fig_specs`, `fig_diff`, `fig_diff_nodes`, `fig_calc`, `fig_patch`, `fig_preview_patch`, `fig_import_tokens`, `sketch_inspect`, `fig_preview` (`--features render`) |
| Dynamic Plugin Tools | `plugin:<name>:<tool>` (e.g., `plugin:lint:check`, `plugin:tokens:extract`, `plugin:export:outline`, `plugin:pen:inspect`, `plugin:drawio:inspect`, `plugin:drawio:export`, `plugin:mermaid:inspect`, `plugin:mermaid:export`) |
| Resource Templates | `fig://doc/{path}/tree`, `fig://doc/{path}/variables`, `fig://doc/{path}/tokens/{format}`, `fig://doc/{path}/components`, `fig://doc/{path}/fonts`, `fig://doc/{path}/bindings` |
| Prompts | `plugin:lint:audit_layers`, `plugin:analyze:design_review` |

## Binary Distribution (Internal GitHub Releases)

Prebuilt `openpencil` binaries are distributed exclusively through internal GitHub Releases via `.github/workflows/release.yml` on `modoo-v*` tags (`ubuntu-24.04`, `windows-2025`, `macos-15`, built with `--all-features --locked`). Each release publishes platform archives (`.tar.gz` / `.zip`), per-archive `.sha256` files, `SHA256SUMS.txt`, a CycloneDX 1.5 SBOM (`openpencil-sbom.cdx.json`), and SLSA build provenance attestations.

## Governance & License

- Design specifications, architecture decisions, and delivery rules live in `.spec/` and are validated by `specfold check` and `verify/scripts/governance-check.py`.
- Licensed under the MIT License ([LICENSE](LICENSE)), preserving upstream OpenPencil MIT attribution alongside ModooToday contributors.
