---
id: sot:open-pencil/master-baseline-inventory
title: Master Branch Exhaustive Baseline Inventory
status: active
verify: specfold check && python3 verify/scripts/governance-check.py ci
owners: ["@myso-kr"]
created: 2026-12-07T20:30:48Z
updated: 2026-12-07T20:30:48Z
rel:
  depends_on: [sot:open-pencil/structural-conventions]
  governs: [.spec]
---

# Master Branch Exhaustive Baseline Inventory

Version 0.1.0. Zero-exception baseline inventory of upstream `master@16921e067b8b95f999cad14e62997de86203e905` (v0.18.0) mapping every package, crate, subsystem, CLI command, Core/MCP tool, and file format to its disposition on `modootoday/main`.

## Disposition Key

- **Adopt-Crate**: Consumed directly from upstream crates.io (`open-pencil-fig`, `open-pencil-scene-graph`) or upstream Rust algorithm.
- **Core-Rust**: Reimplemented cleanly inside `crates/open-pencil-{core,lua,mcp,cli}` without JS/WASM bloat.
- **Lua-Plugin**: Implemented as a sandboxed Lua 5.4 plugin under `plugins/` instead of hardcoding inside Rust core.
- **Deferred**: Out of scope for Phase 1-3 lightweight CLI/MCP bootstrap; revisit only via explicit ADR.
- **Drop-Bloat**: Permanently excluded from `modootoday/main` (browser/Vue/Tauri GUI, Cloud SaaS, Bun/npm tooling).

## Rule

All features ported from `master` to `modootoday/main` MUST reference their baseline entry in this inventory and justify any promotion from `Lua-Plugin` or `Deferred` into `Core-Rust`.

## §1. Top-Level Repository Surface (`master@16921e067`)

### 1.1 Root Directories (23 trees)

| Directory | Upstream Role | Disposition |
| --- | --- | --- |
| `.cache`, `.claude`, `.devcontainer`, `.storybook`, `.vscode` | Local IDE, Storybook, DevContainer, Claude hints | Drop-Bloat (`.claude`/`.agents` replaced via `agent-governance`) |
| `.cargo` | Cargo config on `master` | Core-Rust (when `Cargo.toml` lands) |
| `.github` | 17 workflows, composite actions, zizmor, dependabot, templates | Core-Rust (replaced by lightweight SHA-pinned `ci.yml`, `pr-title.yml`, `public-surface-drift.yml`, `upstream-sync.yml`, rulesets) |
| `assets/brand` | Canonical SVG marks (`mark.svg`, `mark-micro.svg`) | Deferred (asset-only if CLI/docs need brand mark) |
| `changes` | Per-PR changelog fragments | Drop-Bloat (replaced by Specfold + release notes extraction) |
| `crates/open-pencil` | Umbrella crate v0.3.0 (`open-pencil-fig` + `open-pencil-scene-graph`) | Adopt-Crate |
| `desktop` | Tauri v2 desktop shell + macOS Swift packages (`pasteboard`, `sf-symbols`) | Drop-Bloat |
| `LICENSES` | REUSE license texts | Core-Rust (adopt clean MIT license hygiene) |
| `lint` | Repo-local Oxlint JS plugin bridges (11 files) | Drop-Bloat (replaced by `cargo clippy` + `governance-check.py`) |
| `packages` | 28 workspace packages + `demos` (enumerated in §2) | See §2 |
| `packaging` | Snapcraft packaging for `.deb` desktop | Drop-Bloat (replaced later by Homebrew/Scoop/GitHub Releases for `openpencil` binary) |
| `pages` | Multi-entry Vite HTML pages (`cloud`, `metrics`, `permission`, `presenter`, `updater`, `widget`) | Drop-Bloat |
| `patches` | `unifont@1.0.3.patch` | Drop-Bloat |
| `public` | `_redirects`, `demo.fig`, OAuth HTML helpers | Drop-Bloat |
| `skills/open-pencil` | Installable user skill (`SKILL.md` + `references/{cli,design-authoring,mcp-setup,scripting}.md`) | Deferred (re-author cleanly for Rust+Lua `openpencil` CLI & MCP) |
| `src` | Vue 3 editor app (`app/`, `components/`, `views/`, `service-worker/`, `cloud/`, `metrics/`, `permission/`, `presenter/`, `updater/`, `widget/`) | Drop-Bloat |
| `tests` | Central Playwright E2E, WebdriverIO native, Figma live, fixtures, shared helpers, integration specs | Core-Rust (small `.fig` fixtures only for `open-pencil-core` parity tests; E2E/Playwright/WDIO dropped) |
| `tools` | 39 private workspace packages across `checks/` (12), `generate/` (12), `release/` (3), `ci/` (5), `dev/` (5), plus root & tsconfig | Drop-Bloat (replaced by `cargo test`/`clippy` + `specfold` + `verify/scripts/governance-check.py`) |
| `vite` | `@open-pencil/vite-config` (18 modules) | Drop-Bloat |

### 1.2 Root Files (35 files)

| Group | Files | Disposition |
| --- | --- | --- |
| Rust & VCS | `Cargo.toml`, `Cargo.lock`, `clippy.toml`, `rust-toolchain.toml`, `.gitignore`, `.gitattributes`, `.git-blame-ignore-revs` | Core-Rust (re-created cleanly for 4-crate workspace) |
| Docs & Policy | `AGENTS.md`, `README.md`, `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`, `MAINTAINING.md`, `CHANGELOG.md`, `REUSE.toml` | Core-Rust (`AGENTS.md`, `README.md`, `LICENSE` curated for `modootoday/main`; `.spec/` replaces `CONTRIBUTING`/`MAINTAINING` bloat) |
| JS/TS/LFS/Tooling | `package.json`, `bun.lock`, `bunfig.toml`, `tsconfig*.json`, `oxlint.json`, `.oxfmtrc.jsonc`, `steiger.config.ts`, `knip.json`, `commitlint.config.ts`, `vite.config.ts`, `index.html`, `playwright.config.ts`, `wdio.conf.ts`, `portless.json`, `.coderabbit.yaml`, `.hadolint.yaml`, `.gitleaks.toml`, `.lfsconfig` | Drop-Bloat (`.lfsconfig` read-only upstream endpoint excluded on orphan branch; secret scanning uses GitHub Secret Scanning + `governance-check.py`) |

## §2. All 29 Workspace Entries under `packages/*`

| # | Package | Upstream Responsibility | Disposition |
| --- | --- | --- | --- |
| 1 | `@open-pencil/std` | Zero-dep JS timing/random/arrays/errors/records/async helpers | Drop-Bloat (Rust `std` + `thiserror`) |
| 2 | `@open-pencil/theme` | Tailwind v4 tokens and `tailwind-variants` configs | Drop-Bloat |
| 3 | `@open-pencil/canvaskit` | Pinned `open-pencil/skia` CanvasKit WASM 0.41.1 + PDF backend | Drop-Bloat (Deferred if headless raster/PDF crate added via ADR) |
| 4 | `@open-pencil/taffy` | Pinned `open-pencil/taffy` v0.16.1 WASM layout host | Deferred (native Rust `taffy` crate available directly if layout needed) |
| 5 | `@open-pencil/scene-graph` | TS SceneGraph (48 subpaths) + Rust crate `open-pencil-scene-graph` v0.2.0 | **Adopt-Crate** (`open-pencil-scene-graph` Rust crate) + **Core-Rust** (IR/query/diff) |
| 6 | `@open-pencil/kiwi` | Pure JS Kiwi schema/codec/container (`fig.kiwi`) | Adopt-Crate (superseded by `open-pencil-fig`'s internal Kiwi decoder) |
| 7 | `@open-pencil/fig` | TS `.fig` archive/clipboard + Rust `open-pencil-fig` v0.3.0 + `model-gen` | **Adopt-Crate** (`open-pencil-fig` Rust crate); Core-Rust for write/patch if needed |
| 8 | `@open-pencil/pen` | Pencil.dev `.pen` JSON reader/adapter | Lua-Plugin (optional importer) / Deferred |
| 9 | `@open-pencil/sketch` | Sketch `.sketch` archive + macOS clipboard adapter | Deferred (optional Rust `zip` + `serde_json` importer) |
| 10 | `@open-pencil/drawio` | draw.io `.drawio`/`.dio` XML reader/writer | Lua-Plugin / Deferred |
| 11 | `@open-pencil/mermaid` | Mermaid flowchart Jison parser | Lua-Plugin / Deferred |
| 12 | `@open-pencil/emit` | ESTree/JSX/Vue AST printer (`acorn`, `esrap`) | Lua-Plugin (template/emitter plugins) |
| 13 | `@open-pencil/design-jsx` | Design JSX runtime/parser/exporter (`Frame`, `Text`, etc.) | Lua-Plugin (JSX emitter) / Deferred |
| 14 | `@open-pencil/dom-css` | DOM/CSS/HTML/Tailwind <-> SceneGraph + Storybook export | Drop-Bloat (code/token emitters -> Lua-Plugin) |
| 15 | `@open-pencil/html-engine` | Blitz/Stylo/Parley/Taffy WASM (`crate/` -> `html-engine.wasm`) | Deferred (native Rust Blitz/Stylo possible without WASM if HTML import claimed) |
| 16 | `@open-pencil/comark` | Comark Markdown spec bundle reader + Vue component | Drop-Bloat (Markdown spec export -> Lua-Plugin) |
| 17 | `@open-pencil/collab` | Yjs CRDT room sync + automation RPC schemas | Drop-Bloat (live collab GUI out of scope) |
| 18 | `@open-pencil/embed` | Iframe `MessagePort`/postMessage frame protocol | Drop-Bloat |
| 19 | `@open-pencil/core` | Monolithic TS engine (renderer, editor, 123 tools, IO, lint, icons, profiler) | **Core-Rust** (`open-pencil-core` slim headless kernel) + **Lua-Plugin** (lint/analyze/export) |
| 20 | `@open-pencil/vue` | Headless Vue 3 SDK (69 subpaths, 12-locale i18n) | Drop-Bloat |
| 21 | `@open-pencil/cli` | `citty` + `agentfmt` 24-command CLI | **Core-Rust** (`open-pencil-cli`) + **Lua-Plugin** |
| 22 | `@open-pencil/mcp` | Hono HTTP/WS/Unix-socket + stdio MCP server | **Core-Rust** (`open-pencil-mcp`) + **Lua-Plugin** (dynamic plugin tools) |
| 23 | `@open-pencil/harness` | Pi / HarnessAgent Node companion | Drop-Bloat |
| 24 | `@open-pencil/oxlint-plugin` | Custom Oxlint rules (`data`, `imports`, `runtime`, `security`, `structure`, `types`) | Drop-Bloat (replaced by Clippy + `governance-check.py`) |
| 25 | `@open-pencil/feedback` | Cloudflare Worker D1 + PostHog telemetry backend | Drop-Bloat |
| 26 | `@open-pencil/cloud` | Self-hostable Cloud backend (PostgreSQL, S3/R2, Better Auth, `/mcp`) | Drop-Bloat |
| 27 | `@open-pencil/docs` | VitePress documentation site | Drop-Bloat (docs stay concise under `.spec/` + `README.md` / GitHub Pages later) |
| 28 | `@open-pencil/test-support` | Cross-owner TS test doubles and helpers | Drop-Bloat (standard Rust `#[cfg(test)]` + `crates/*/testdata/`) |
| 29 | `packages/demos` | WebReel video assets | Drop-Bloat |

## §3. All 24 Top-Level CLI Commands (`openpencil`)

| # | Command | Mode on `master` | Subcommands / Key Flags | `modootoday/main` Disposition |
| --- | --- | --- | --- | --- |
| 1 | `info` | Dual (file/RPC) | `[file] --document-id --page-id --json` | **Core-Rust** (`open-pencil-cli` -> `open-pencil-core`) |
| 2 | `pages` | Dual | `[file] --document-id --page-id --json` | **Core-Rust** (`open-pencil-cli` -> `open-pencil-core`) |
| 3 | `tree` | Dual | `[file] --depth --page --page-id --json` | **Core-Rust** (`open-pencil-cli` -> `open-pencil-core`) |
| 4 | `node` | Dual | `[file] --id --page-id --json` | **Core-Rust** (`open-pencil-cli` -> `open-pencil-core`) |
| 5 | `find` | Dual | `[file] --name --type --limit --page --json` | **Core-Rust** (`open-pencil-cli` -> `open-pencil-core`) |
| 6 | `query` | Dual | `[file] <selector> --limit --page --json` | **Core-Rust** (compact selector query in `open-pencil-core`) |
| 7 | `variables` | Dual | `[file] --collection --type --json` | **Core-Rust** (`open-pencil-cli` -> `open-pencil-core` via `open-pencil-scene-graph`) |
| 8 | `formats` | Headless | `--json` | **Core-Rust** (`open-pencil-cli` + registered Lua format plugins) |
| 9 | `fonts` | Dual | `[file] --json` | **Deferred** (font metadata inspection from `.fig` records if needed) |
| 10 | `tokens` | Dual | `[file] --collection --type --format(css\|tailwind\|dtcg) -o` | **Lua-Plugin** (official token exporter plugin over `open-pencil-core` variables) |
| 11 | `analyze` | Dual | `colors`, `typography`, `spacing`, `clusters`, `overlaps` | **Lua-Plugin** (official analyzer plugin over `open-pencil-core` scene tree) |
| 12 | `lint` | Headless | `<file> --preset --rule --fix -o --json --list-rules` | **Lua-Plugin** (rule engine in Lua 5.4 plugins) |
| 13 | `diff` | Dual + `files` | `files`, `create`, `jsx`, `show`, `apply`, `visual` | **Core-Rust** (`files`/`create` tree diff) + **Lua-Plugin** (`jsx`/patch); `visual` Deferred |
| 14 | `export` | Dual | `-f (png\|jpg\|webp\|svg\|pdf\|pptx\|fig\|drawio\|md\|spec\|jsx\|html\|vue\|react\|storybook)` | **Lua-Plugin** (`md`, `spec`, `jsx`, `html`, `vue`, `react`, `svg` text emitters); raster/PDF/PPTX Deferred |
| 15 | `convert` | Headless | `<file> -o -f(fig) --font-policy` | **Deferred** (requires `.fig` writer + interchange importers) |
| 16 | `import` | Headless | `<file\|url> -f(fig\|json) --css --tailwind ...` | **Deferred** (`pen`/`drawio`/`html` via Lua or native crate later) |
| 17 | `libraries` | Headless | `list`, `publish` (FS catalog + asset keys) | **Lua-Plugin** / **Deferred** |
| 18 | `eval` | Dual | `-c/--code --stdin` (JS `figma` API on `master`) | **Core-Rust** (`open-pencil-cli plugin eval <script.lua>` replacing unsafe JS `eval` with sandboxed Lua 5.4!) |
| 19 | `tool` | Dual | `list`, `describe`, `call` | **Core-Rust** (re-targeted to `open-pencil-cli plugin list|run` + MCP tool inspector) |
| 20 | `documents` | App-only RPC | `list`, `open`, `new`, `save`, `close`, `activate` | **Drop-Bloat** (desktop GUI session state; replaced by stateless/MCP workspace root) |
| 21 | `undo` | App-only RPC | `--document-id --page-id --json` | **Drop-Bloat** (editor GUI history stack) |
| 22 | `redo` | App-only RPC | `--document-id --page-id --json` | **Drop-Bloat** |
| 23 | `selection` | App-only RPC | `--document-id --page-id --json` | **Drop-Bloat** |
| 24 | `settings` | App-only RPC | `get [key]`, `set <key> <value>` | **Drop-Bloat** (replaced by explicit CLI flags / `open-pencil-lua` config) |

## §4. Core Tools (123), MCP-Only Tools (14), and MCP Server Architecture

### 4.1 Core Tools Registry on `master` (27 Core + 96 Extended = 123 Tools)

| Domain | Exact Tool Names on `master` | Count | Disposition |
| --- | --- | --- | --- |
| Read & Navigation | `get_selection`, `get_node`, `find_nodes`, `get_jsx`, `get_page_tree`, `get_current_page`, `list_pages`, `set_selection`, `query_nodes`, `get_bounds`, `get_ancestors`, `get_bindings`, `get_document_info`, `switch_page`, `zoom_to_fit`, `get_viewport`, `set_viewport`, `describe` | 18 | **Core-Rust** (`fig_info`, `fig_pages`, `fig_tree`, `fig_node`, `fig_find`, `fig_query`, `fig_bindings`); viewport/selection editor commands **Drop-Bloat** |
| Document Creation & Mutation | `render`, `create_shape`, `create_page`, `create_vector`, `create_slice`, `create_connector`, `update_node`, `batch_update`, `delete_nodes`, `reparent_node`, `replace_node`, `clone_nodes`, `group_nodes`, `ungroup_nodes`, `flatten_nodes`, `arrange`, `set_layout`, `set_layout_child`, `set_radius`, `set_fill`, `set_stroke`, `set_text`, `set_text_properties`, `set_effects`, `set_font`, `set_constraints`, `set_size_limits`, `set_text_range`, `set_blend_mode`, `set_image_fill`, `boolean`, `get_path`, `set_path`, `transform_path` | 34 | **Deferred** (read-only `.fig` inspection ships first; `.fig` Kiwi writer/patcher comes in a dedicated future milestone via ADR; interactive viewport/GUI mutations Drop-Bloat) |
| Components, Instances & Libraries | `list_components`, `convert_to_components`, `combine_as_variants`, `create_instance`, `expose_instance_swap`, `create_slot`, `list_libraries`, `insert_library_component` | 8 | **Core-Rust** (read `list_components` via `open-pencil-fig`); mutation/library-insert **Deferred** |
| Variables & Design Tokens | `list_variables`, `list_collections`, `get_variable`, `get_collection`, `get_variable_modes`, `set_variable`, `bind_variable`, `set_variable_mode`, `create_variable`, `delete_variable`, `create_collection`, `delete_collection`, `export_design_tokens`, `import_design_tokens` | 14 | **Core-Rust** (all 5 read tools via `open-pencil-scene-graph`) + **Lua-Plugin** (`export_design_tokens`); mutations **Deferred** |
| Analysis, Lint, Diff & Codegen | `analyze_colors`, `analyze_typography`, `analyze_spacing`, `analyze_clusters`, `analyze_overlaps`, `lint`, `lint_fix`, `diff_changes`, `diff_nodes`, `diff_pixels`, `diff_jsx`, `preview_patch`, `apply_patch`, `export_component_map`, `export_code`, `calc`, `eval` | 17 | **Core-Rust** (`diff_nodes` structural diff + Lua `eval`) + **Lua-Plugin** (5 `analyze_*`, `lint`, `export_code`, `export_component_map`); `diff_pixels` Deferred |
| Comments, Specs, Statuses & Behaviours | `list_comments`, `add_comment`, `reply_to_comment`, `resolve_comment`, `create_spec`, `get_spec`, `edit_spec`, `set_spec`, `list_statuses`, `set_status`, `get_behaviour`, `set_behaviour`, `set_listing_role` | 13 | **Core-Rust** (`get_spec`/`list_statuses` read) + **Drop-Bloat** (interactive editor comments/behaviours) |
| Slides (`documentKinds: ['slides']`) | `get_deck`, `create_slides`, `move_slides`, `set_slides`, `set_animations` | 5 | **Deferred** / **Drop-Bloat** |
| Fonts, Media, Network, Export & Import | `get_font_status`, `list_available_fonts`, `search_stock_photos`, `generate_image`, `generate_vector`, `search_web`, `search_icons`, `insert_icon`, `get_icons`, `import_svg`, `import_mermaid`, `export_svg`, `export_pdf`, `export_image` | 14 | **Lua-Plugin** (`export_svg` vector text); external AI/stock media & network scrapers **Drop-Bloat**; raster/PDF **Deferred** |

### 4.2 MCP-Only Tools (14), Transport, Auth, Consent & Discovery (`packages/mcp`)

| Category | `master` Inventory | `modootoday/main` Disposition |
| --- | --- | --- |
| App Session / Document Lifecycle (8) | `list_documents`, `save_document`, `close_document`, `activate_document`, `undo`, `redo`, `get_settings`, `update_settings` | **Drop-Bloat** (Tauri/browser RPC session controls; replaced by stateless `open-pencil-core` file access + `list_plugins`) |
| Root-Gated Filesystem Tools (3) | `open_document`, `list_recent_documents`, `create_document` | **Core-Rust** (`SafeRoot`-contained file inspection tools; `list_recent_documents`/`create_document` Deferred) |
| Embedded Prompts & Deferred Proxy (3) | `get_authoring_reference`, `get_codegen_prompt`, `call_mcp_tool` | **Lua-Plugin** (guide/prompt resources served cleanly; compact tool count avoids schema-budget proxy bloat) |
| Transport (`openpencil-mcp`, `openpencil-mcp-http`) | Stdio JSON-RPC + Hono HTTP (`GET /health`, `POST /rpc`, `GET\|PUT /files/*`, `/mcp` Streamable HTTP) + WS `/rpc` + Unix socket `mcp.sock` + `mcp.json` discovery | **Core-Rust** (`open-pencil-mcp`: stdio JSON-RPC 2.0 first; optional loopback HTTP + Unix socket later without Node/Hono/WS deps) |
| Security, Scope & Consent | `SafeRoot` symlink `realpath` containment, `createMCPAccess` timing-safe SHA-256 + `mcp\|rpc\|files\|app` scopes, `MCPToolScope` (`document\|selection`), `ToolPolicy` (`allowEval`, `disabledTools`), `stdioPathConsent` | **Core-Rust** (`SafeRoot` mandatory on day 1; stdio consent & scoped HTTP auth retained for daemon/HTTP modes) |

## §5. All 16 Format Families & All 6 Upstream Rust Crates

### 5.1 Format Inventory (`BUILTIN_IO_FORMATS` + Extensions)

| # | Format | Upstream Engine / Package | `modootoday/main` Disposition |
| --- | --- | --- | --- |
| 1 | `fig` (`.fig`, `.jam`, `.deck`) | `open-pencil-fig` + `@open-pencil/kiwi` + `RecordPatch` | **Adopt-Crate** (`open-pencil-fig 0.3.0`) + **Core-Rust** |
| 2 | `pen` (`.pen`) | `@open-pencil/pen` | **Lua-Plugin** / **Deferred** |
| 3 | `sketch` (`.sketch`) | `@open-pencil/sketch` + `desktop/swift/pasteboard` | **Deferred** |
| 4 | `drawio` (`.drawio`, `.dio`, `.drawio.png/.svg`) | `@open-pencil/drawio` | **Lua-Plugin** / **Deferred** |
| 5 | `mermaid` (`.mmd`, `.mermaid`) | `@open-pencil/mermaid` + `elkjs` | **Lua-Plugin** / **Deferred** |
| 6 | `md` (`.md`, `.markdown`) | Comark AST + `core/specs` | **Lua-Plugin** |
| 7 | `spec` (`.spec.json`) | Spec bundle + `@open-pencil/comark` | **Lua-Plugin** |
| 8-10 | `png`, `jpg`, `webp` | `@open-pencil/canvaskit` Skia WASM | **Deferred** (only if headless native Skia/resvg added via ADR) |
| 11 | `svg` | `core/io/formats/svg` + `@open-pencil/html-engine` | **Lua-Plugin** (export) / **Deferred** (`usvg` native Rust import) |
| 12 | `pdf` | CanvasKit Skia PDF backend | **Core-Rust** (`--features pdf`: pure-Rust `resvg` + `pdf-writer`) |
| 13 | `pptx` | `pptxgenjs` | **Lua-Plugin** (`plugins/pptx/plugin.lua` OOXML emitter via `openpencil.zip_bundle`) |
| 14 | `jsx` / `tailwind-jsx` | `@open-pencil/design-jsx` + `@open-pencil/dom-css` + `@open-pencil/emit` | **Lua-Plugin** (clean template emitters over `open-pencil-core` node IR) |
| 15 | `html` / `vue` / `react` / `storybook` | `@open-pencil/dom-css` + `@open-pencil/html-engine` | **Lua-Plugin** (code exporters) + **Core-Rust** (`--features html-import` headless `meari-dom`/`meari-html` HTML->`.fig` importer) |
| 16 | `design-tokens` (`css`, `tailwind`, `dtcg`) | `core/io/formats/design-tokens` + `@open-pencil/scene-graph` | **Core-Rust** (`Variables` resolution via `open-pencil-scene-graph`) + **Lua-Plugin** (CSS/Tailwind/DTCG emitters) |

### 5.2 Upstream Rust Crates (6 workspace crates + 2 Swift packages)

| Crate / Target | Version on `master` | Purpose | `modootoday/main` Disposition |
| --- | --- | --- | --- |
| `packages/fig/crate` (`open-pencil-fig`) | `0.3.0` (crates.io) | Zero-decode `.fig` zip/Kiwi indexer, cycle repair, instance expansion, overrides, WASM ABI | **Adopt-Crate** (direct crates.io dependency in `open-pencil-core`) |
| `packages/scene-graph/crate` (`open-pencil-scene-graph`) | `0.2.0` (crates.io) | Variable collections, modes, aliases, formulas, layer bindings | **Adopt-Crate** (direct crates.io dependency in `open-pencil-core`) |
| `crates/open-pencil` (`open-pencil`) | `0.3.0` (crates.io) | Umbrella re-export of `fig` + `scene-graph` | **Adopt-Crate** (reference/track via `upstream-sync.yml`) |
| `packages/fig/model-gen` (`open-pencil-fig-model-gen`) | private | Generates `model.rs` from `fig.kiwi` | Upstream-owned (pulled automatically when `open-pencil-fig` updates) |
| `packages/html-engine/crate` (`open-pencil-html-engine`) | private WASM | Blitz/Stylo/Parley/Taffy HTML->DOM WASM | **Core-Rust** (`--features html-import`: native `meari-dom`/`meari-html`, zero WASM) |
| `desktop/` (`open_pencil` + Swift `pasteboard`, `sf-symbols`) | `0.18.0` | Tauri v2 desktop binary, webview windows, keychain, updater, menu | **Drop-Bloat** (Tauri/Swift replaced by opt-in `--features studio` pure-Rust `meari` + `meari-native`) |

## Why

Recording every single directory, package, command, tool, format, and Rust crate from `master@16921e067` inside Specfold creates an unambiguous, auditable baseline so `modootoday/main` never re-imports upstream bloat by accident while retaining 100% visibility into parity targets.

## Verification

1. `specfold check` exits 0 with zero errors and zero warnings.
2. Every top-level entry from `git ls-tree master`, all 29 `packages/*` entries, all 24 CLI commands, all 123 Core tools + 14 MCP tools, all 16 formats, and all 6 upstream Rust crates are accounted for above.
