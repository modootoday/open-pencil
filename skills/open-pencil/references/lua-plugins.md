# Lua 5.4 Plugin & Sandbox Reference

Plugins live under `plugins/<name>/plugin.lua`, execute inside a fail-closed Lua 5.4 VM hosted by `open-pencil-lua`, and declare explicit capabilities for host document access.

## Manifest Contract (`plugins/<name>/plugin.lua`)

Each `plugin.lua` returns a Lua table conforming to `PluginManifest` in `meta/openpencil.d.lua`:

```lua
return {
  name = "example",
  version = "0.2.0",
  description = "Short summary of what the plugin provides",
  capabilities = { "doc:read" }, -- optional: "doc:read", "doc:patch"
  hooks = {
    lint_rules = {},
    analyzers = {},
    exporters = {},
    transforms = {},
    prompts = {},
  },
  commands = {
    run_check = {
      description = "Run CLI command via `openpencil plugin run example run_check`",
      run = function(input)
        return openpencil.info(input.file)
      end,
    },
  },
  tools = {
    run_check = {
      description = "Exposed in MCP as `plugin:example:run_check`",
      input_schema = {
        type = "object",
        properties = { file = { type = "string" } },
        required = { "file" },
      },
      run = function(args)
        return openpencil.info(args.file)
      end,
    },
  },
  prompts = {
    review = {
      description = "Exposed in MCP as `plugin:example:review`",
      arguments = {
        { name = "file", description = "Target .fig file", required = true },
      },
      render = function(args)
        return "Inspect " .. tostring(args.file)
      end,
    },
  },
}
```

### Capabilities

- `"doc:read"`: grants read-only access to document inspection and interchange text reading APIs inside `SafeRoot`.
- `"doc:patch"`: grants access to `openpencil.patch` / `openpencil.doc.patch`.
- Missing a required capability fails closed with `PluginError::SandboxViolation`.

## Host Bridge (`openpencil.*` & `openpencil.doc.*`)

Both `openpencil` and `openpencil.doc` are read-only `UserData` namespaces (`__newindex` raises a runtime mutation error). All `target` parameters accept either a path string or `{ path = "..." }` and are resolved through `SafeRoot`.

### Ungated Format Discovery

- `openpencil.formats()` -> `FormatInfo[]`

### Read APIs (`"doc:read"`)

All shared document helpers are exposed identically on both `openpencil.*` and `openpencil.doc.*` (note: `openpencil.info(target)` maps to `openpencil.doc.open(target)`):

| Function | Return Type | Purpose |
| --- | --- | --- |
| `openpencil.info(target)` / `openpencil.doc.open(target)` | `DocumentInfo` | Page summaries and variable counts |
| `openpencil.pages(target)` / `openpencil.doc.pages(target)` | `PageSummary[]` | Pages and occurrence counts |
| `openpencil.tree(target, page?, max_depth?)` | `PageTree` | Flattened layer hierarchy |
| `openpencil.node(target, page?, node_id)` | `NodeSummary` | Single layer summary |
| `openpencil.node_detail(target, page?, node_id)` | `NodeDetail` | Bounds, paints, text, layout, bindings |
| `openpencil.page_details(target, page?, max_depth?)` | `NodeDetail[]` | Detailed layers for a page |
| `openpencil.find(target, query, page?)` | `LayerMatch[]` | Case-insensitive substring search |
| `openpencil.query(target, selector, page?)` | `LayerMatch[]` | Selector query (`kind:`, `type:`, `name:`, `id:`, `#`, `*`) |
| `openpencil.variables(target)` | `VariablesSummary` | Collections and variable definitions |
| `openpencil.resolved_variables(target, mode?)` | `ResolvedVariablesReport` | Mode-resolved variable values and aliases |
| `openpencil.components(target)` | `ComponentSummary[]` | Components and state groups |
| `openpencil.bindings(target, page?)` | `LayerBindingSummary[]` | Layer-to-variable bindings |
| `openpencil.fonts(target)` | `FontSummary[]` | Font family and style usage counts |
| `openpencil.specs(target)` | `SpecSummary[]` | Spec and annotation nodes |
| `openpencil.diff_nodes(before, after, page?)` | `NodeDiffReport` | Added, removed, and property-level diffs |
| `openpencil.ancestors(target, page?, node_id)` | `NodeSummary[]` | Ancestor chain from root to parent |
| `openpencil.describe(target, page?, node_id)` | `NodeDescribe` | Combined node detail, ancestors, and children |
| `openpencil.sketch_inspect(target)` | `SketchDocumentSummary` | Pure-Rust `.sketch` ZIP+JSON inspection |
| `openpencil.read_text(target)` | `string` | UTF-8 text up to 4 MiB for allowlisted extensions |
| `openpencil.zip_bundle(entries)` | `string` | Build bounded in-memory Deflate ZIP (`ZipBundleEntry[]`) returned as base64 |

`openpencil.read_text` allows only `.pen`, `.drawio`, `.dio`, `.mmd`, `.mermaid`, `.svg`, `.json`, `.md`, and `.txt` inside `SafeRoot`.

### Patch API (`"doc:patch"`)

- `openpencil.patch(target, ops, opts?)` / `openpencil.doc.patch(target, ops, opts?)` -> `PatchReport`
- `opts`: `{ output?: string, dry_run?: boolean }` (`dry_run` defaults to `true`).
- Supported `PatchOp` `op` values:
  - Core: `rename_node`, `set_text`, `set_visible`, `set_opacity`, `set_solid_fill`, `set_variable_string`, `set_variable_float`, `set_variable_color`
  - Extended: `set_bounds`, `set_corner_radius`, `set_stroke`, `set_auto_layout`, `set_text_style`, `set_variable_boolean`

## LuaCATS Stubs (`meta/openpencil.d.lua`)

`meta/openpencil.d.lua` provides `---@meta` LuaCATS annotations for editors and LSPs. It is generated from the Rust host definitions in `crates/open-pencil-lua/src/lua_meta.rs` and verified against drift in unit tests and CI.

## Integrity Workflow (`plugins.lock`)

`plugins.lock` pins the SHA-256 digest of every `plugins/<name>/plugin.lua`:

```sh
# Regenerate plugins.lock after modifying or adding a plugin
openpencil plugin lock --lockfile plugins.lock

# Verify all plugin manifests match plugins.lock (fails closed on mismatch)
openpencil plugin verify --lockfile plugins.lock
```

## Sandbox Guarantees

- **Restricted standard library**: only `TABLE`, `STRING`, `MATH`, and `UTF8` are loaded (`StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8`).
- **Blocked globals (`nil`)**: `io`, `os`, `package`, `debug`, `ffi`, `require`, `dofile`, `loadfile`, `load`, `collectgarbage`, `print`, and `warn` are absent.
- **Memory ceiling**: `32 MiB` (`32 * 1024 * 1024` bytes) enforced via `lua.set_memory_limit`.
- **Instruction fuel & RAII hook cleanup**: default `1_000_000` instructions (`INSTRUCTION_STEP = 256`) enforced by a Lua debug hook managed with an RAII `HookGuard` (`lua.remove_hook()` on `Drop`, covering normal returns, Lua errors, and Rust unwinds).
- **Hardened `pcall`**: nested `pcall` depth is capped at `64` and cannot catch or suppress `SandboxViolation` instruction/capability aborts.

## Built-in Official Plugins

| Plugin | Capabilities | Commands / Tools | Purpose |
| --- | --- | --- | --- |
| `hello` | `doc:read` | `summary` | Report supported container formats |
| `lint` | `doc:read` | `check` (`audit_layers` prompt) | Lint layers, presets, and emit `fix_ops` |
| `analyze` | `doc:read` | `summary`, `colors`, `typography`, `spacing`, `clusters`, `overlaps` (`design_review` prompt) | Compute structural metrics and layout diagnostics |
| `tokens` | `doc:read` | `extract`, `plan_import` | Emit DTCG/CSS/Tailwind tokens and plan `PatchOp` imports |
| `export` | `doc:read` | `outline` | Export Markdown, spec, SVG, JSX, Tailwind JSX, HTML, Vue, React, component maps, and Storybook stories |
| `pen` | `doc:read` | `inspect` | Inspect `.pen` JSON themes, variables, frames, and nodes |
| `drawio` | `doc:read` | `inspect`, `export` | Inspect `.drawio`/`.dio` XML and export `.fig` trees to `<mxfile>` XML |
| `mermaid` | `doc:read` | `inspect`, `export` | Inspect `.mmd`/`.mermaid` graphs and export `.fig` trees to `flowchart TD` |
| `pptx` | `doc:read` | `export`, `export_pptx` | Export multi-slide OOXML `.pptx` archives via `openpencil.zip_bundle` |
