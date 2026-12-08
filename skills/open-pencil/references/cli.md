# OpenPencil CLI Reference

All `openpencil` commands support global `--json`, `--root <dir>` (`SafeRoot` symlink-safe containment, default `.`), and `--plugins-dir <dir>` (default `plugins`).

## Document & Semantic Inspection

| Command | Arguments & Flags | Purpose |
| --- | --- | --- |
| `formats` | `--json` | List supported container formats |
| `info` | `<file>` | Show page counts, variable counts, and summary metadata |
| `pages` | `<file>` | List document pages and occurrence counts |
| `tree` | `<file> [--page 0] [--depth <n>]` | Print flattened layer hierarchy |
| `node` | `<file> <id> [--page 0] [--detail]` | Inspect node summary or full detail (`--detail`) |
| `find` | `<file> <query> [--page <n>]` | Case-insensitive substring layer search |
| `query` | `<file> <selector> [--page <n>]` | Selector query (`kind:`, `type:`, `name:`, `id:`, `#`, `*`) |
| `variables` | `<file> [--resolve] [--mode <id>] [--collection <name>] [--value-type <TYPE>]` | List variables or resolve mode values (`--resolve`) |
| `components` | `<file>` | List components and state groups with variant counts |
| `bindings` | `<file> [--page <n>]` | List layer-to-variable bindings |
| `fonts` | `<file>` | Aggregate font family and style usage counts |
| `specs` | `<file>` | Collect spec and annotation records |
| `sketch` | `<file.sketch>` | Pure-Rust `.sketch` ZIP+JSON inspection (pages, symbol masters, text styles, colors) |

Note: `.sketch` files passed to `info`, `pages`, or `tree` also route through the `.sketch` inspector automatically.

## Diffing & Incremental Patching

### `diff`

```sh
# Backwards-compatible positional comparison
openpencil diff <before> <after> [--page 0] [--nodes]

# Patch artifact creation, inspection, application, and JSX export comparison
openpencil diff create --before <A> --after <B> --output <patch.json> [--page 0]
openpencil diff show <patch.json>
openpencil diff apply <patch.json> <target.fig> [--write] [--output <out.fig>]
openpencil diff jsx --before <A> --after <B> [--page 0]
openpencil diff pixels <before> <after> [--page 0] [--scale 1.0] [--diff-png <out.png>] # requires --features render
```

### `create`, `mutate`, `undo`, `redo`, `history`, `layout`, `boolean` & `import`

```sh
openpencil create <file.fig> [--page-name "Page 1"]
openpencil mutate <file.fig> --ops-json <json-or-file> [--no-oplog]
openpencil undo <file.fig>
openpencil redo <file.fig>
openpencil history <file.fig>
openpencil layout <file.fig> [--page 0] [--width 1440] [--height 900]     # requires --features layout
openpencil boolean <union|subtract|intersect|exclude> <lhs> <rhs>        # requires --features vector
openpencil import html <in.html> <out.fig> [--page-name ...] [--width 1440] [--height 900] [--css <file.css>] # requires --features html-import
openpencil studio [file.fig]                                             # requires --features studio
```

### `patch`

Lossless Kiwi wire-level `.fig` patching. Defaults to dry-run; pass `--write` to write atomically (or `--output <out.fig>` for a copy).

- Core flags:
  - `--rename <id=new_name>`
  - `--set-text <id=characters>`
  - `--set-visible <id=true|false>`
  - `--set-opacity <id=0.0..1.0>`
  - `--set-fill <id=#RRGGBB|#RRGGBBAA>`
  - `--ops-json <json_array>`
- Extended flags:
  - `--set-bounds <id=x,y,w,h>` (or partial `x=...,y=...,width=...,height=...`)
  - `--set-radius <id=radius>`
  - `--set-stroke <id=#RRGGBB[:weight]>`
  - `--set-layout <id=gap[,pt,pr,pb,pl]>`
  - `--set-text-style <id=font_size[,line_height,letter_spacing]>`
  - `--set-var-bool <id=true|false>`

## Linting, Analysis, Tokens, Export & Preview

### `lint`

```sh
openpencil lint [file] [--page <n>] [--max-depth <n>] [--preset <name>] [--rule <id>] [--list-rules] [--fix] [--write] [--output <out.fig>]
```

- **Presets**: `minimal`, `recommended` (default), `strict`, `a11y`, `design-system`.
- **Rules (19 total)**:
  - Structure & naming: `empty-page`, `excessive-depth`, `unnamed-layer`, `duplicate-sibling-name`, `no-empty-frames`, `no-groups`, `no-hidden-layers`, `no-detached-instances`, `prefer-auto-layout`
  - Geometry & visibility: `zero-opacity-visible`, `non-integer-bounds`, `consistent-spacing`, `consistent-radius`
  - Tokens, styles & accessibility: `unbound-solid-fill`, `color-contrast`, `min-text-size`, `touch-target-size`, `text-style-required`, `effect-style-required`
- **`--fix`**: emits auto-fix `PatchOp` operations (`rename_node`, `set_visible`, and `set_bounds` integer pixel snapping); pair with `--write` to persist.

### `analyze`

```sh
openpencil analyze <file> [--kind <summary|colors|typography|spacing|clusters|overlaps>] [--page <n>]
```

### `tokens`

```sh
# Extract resolved tokens
openpencil tokens <file> [--format <dtcg|css|tailwind>] [--mode <id>] [--collection <name>] [--value-type <TYPE>]

# Plan and apply DTCG JSON token imports back into .fig variables (dry-run by default)
openpencil tokens import <tokens.json> <file.fig> [--write] [--output <out.fig>]
```

### `export` & `preview`

```sh
# Page export (via Lua export/pptx plugins, or pure-Rust PDF with --features pdf)
openpencil export <file> [--format <markdown|spec|svg|jsx|tailwind-jsx|html|vue|react|component-map|storybook|pdf|pptx>] [--page 0] [--output <out>]

# Interchange diagram exports (via drawio / mermaid plugins)
openpencil plugin run drawio export --input '{"file":"design.fig","page":0}'
openpencil plugin run mermaid export --input '{"file":"design.fig","page":0}'

# Pure-Rust resvg PNG preview (requires --features render)
openpencil preview <file> [--page 0] --output <out.png> [--scale 1.0]
```

## Tooling, Libraries, Plugins & MCP

| Command | Purpose |
| --- | --- |
| `tool list` | List all core + dynamic plugin MCP tool definitions |
| `tool describe <name>` | Print JSON schema and annotations for a single tool |
| `tool call <name> [--args '{}']` | Invoke an MCP tool directly from the CLI (`SafeRoot` enforced) |
| `libraries list [dir]` | List `.fig` component library catalog JSON files under `SafeRoot` |
| `libraries publish <file.fig> [--output <catalog.json>]` | Export component inventory catalog JSON for a `.fig` file |
| `plugin list` | List discovered plugins, capabilities, commands, tools, and prompts |
| `plugin run <plugin> <cmd> [--input '{}']` | Run a Lua plugin command (e.g. `pen inspect`, `drawio export`, `mermaid export`) |
| `plugin eval <code> [--input '{}']` | Evaluate an inline Lua 5.4 snippet inside the sandbox |
| `plugin verify [--lockfile plugins.lock]` | Verify SHA-256 digests of every `plugins/<name>/plugin.lua` |
| `plugin lock [--lockfile plugins.lock]` | Regenerate `plugins.lock` |
| `mcp [--disable-tool <NAME>]... [--no-eval]` | Start stdio MCP 2025 server (add `--http --bind ... --token ... --scopes ...` with `--features http`) |
| `mcp config [--http] [--bind 127.0.0.1:8787]` | Print client configuration JSON for stdio or HTTP MCP |
