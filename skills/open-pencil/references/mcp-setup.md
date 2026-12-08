# MCP 2025 Server Setup & Reference

`openpencil mcp` implements Model Context Protocol (`protocolVersion`: `"2025-03-26"`) over stdio JSON-RPC 2.0 by default, with optional loopback Streamable HTTP (`--features http`).

## Stdio Setup

```sh
# Start stdio MCP server rooted at the current workspace
openpencil mcp

# Restrict file access to a specific workspace directory and plugin folder
openpencil mcp --root /path/to/workspace --plugins-dir /path/to/workspace/plugins
```

### Generate Client Configuration (`openpencil mcp config`)

Print a ready-to-paste MCP client JSON configuration snippet:

```sh
# Stdio client snippet
openpencil mcp config

# Loopback HTTP client snippet
openpencil mcp config --http --bind 127.0.0.1:8787
```

## ToolPolicy (`--disable-tool` & `--no-eval`)

Restrict the exposed tool surface at startup via CLI flags or `McpServer::with_tool_policy(ToolPolicy)`:

- `--disable-tool <NAME>` (repeatable): removes the named tool from `tools/list` and rejects `tools/call` requests for it.
- `--no-eval`: disables and hides inline Lua evaluation tools for untrusted MCP sessions.

Example restricting mutating and eval tools:

```sh
openpencil mcp --no-eval --disable-tool fig_patch --disable-tool fig_import_tokens
```

## Streamable HTTP Mode (`--features http`)

```sh
openpencil mcp --http --bind 127.0.0.1:8787 --token "<secret>" --scopes mcp,rpc,files
```

- **Loopback-only by default**: non-loopback addresses are rejected unless explicitly opted in (`HttpServerConfig::allow_non_loopback`).
- **Authenticated `POST /mcp`**: when `--token` is provided, requests must send `Authorization: Bearer <secret>` (verified with constant-time comparison). Scopes (`mcp`, `rpc`, `files`): `mcp` or `rpc` is required for JSON-RPC requests, and `files` or `mcp` is required for `resources/read`.
- **Unauthenticated `GET /health`**: returns `200 OK` with `{ "status": "ok", "version": "<crate-version>" }` for local readiness checks without requiring a Bearer token.
- **Request size cap**: HTTP request bodies are capped at `4 MiB`.

## Response Budget & Pagination

- **900 KB budget**: `MAX_RESULT_BYTES = 900_000`. Oversized tool or resource responses fail with `isError: true` and structured narrowing hints (`max_depth`, `root_id`, `node_types`, `cursor`, `limit`, `fig_node`, `fig_find`).
- **Cursor pagination**: tools like `fig_tree`, `fig_page_details`, `fig_find`, and `fig_query` accept decimal offset `cursor` and `limit`, returning `{ "items": [...], "total": <n>, "nextCursor": "<offset>|null" }`.

## MCP Surface

### Core Tools

All tools declare MCP `ToolAnnotations` (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) and enforce `SafeRoot` path containment on file arguments.

| Category | Tools | Annotations |
| --- | --- | --- |
| Inspection | `fig_formats`, `fig_info`, `fig_pages`, `fig_tree`, `fig_node`, `fig_node_detail`, `fig_page_details`, `fig_find`, `fig_query`, `fig_ancestors`, `fig_bounds`, `fig_describe` | `read_only` |
| Variables & Design | `fig_variables`, `fig_resolved_variables`, `fig_components`, `fig_bindings`, `fig_fonts`, `fig_specs` | `read_only` |
| Diffing & Math | `fig_diff`, `fig_diff_nodes`, `fig_calc` (`contrast_ratio`, `spacing_check`, `px_to_rem`, `rem_to_px`, `aspect_ratio`) | `read_only` |
| Sketch & Preview | `sketch_inspect`, `fig_preview` (PNG `image/png`, `--features render`), `fig_diff_pixels` (`--features render`) | `read_only` |
| Layout, Vector & Export | `fig_layout` (`--features layout`), `fig_boolean` (`--features vector`), `fig_export_pdf` (`--features pdf`) | `read_only` |
| Creation, Mutation & History | `fig_create`, `fig_mutate`, `fig_undo`, `fig_redo`, `fig_history`, `fig_import_html` (`--features html-import`) | `mutating` |
| Patching & Import | `fig_patch`, `fig_preview_patch`, `fig_import_tokens` (`dry_run` defaults to `true`) | `mutating` |

### Dynamic Plugin Tools

Every Lua plugin entry under `tools.<tool>` is registered automatically as `plugin:<name>:<tool>`:

- `plugin:hello:summary`
- `plugin:lint:check`
- `plugin:analyze:summary`, `plugin:analyze:colors`, `plugin:analyze:typography`, `plugin:analyze:spacing`, `plugin:analyze:clusters`, `plugin:analyze:overlaps`
- `plugin:tokens:extract`, `plugin:tokens:plan_import`
- `plugin:export:outline`
- `plugin:pen:inspect`
- `plugin:drawio:inspect`, `plugin:drawio:export`
- `plugin:mermaid:inspect`, `plugin:mermaid:export`
- `plugin:pptx:export_pptx`

### Resources & Resource Templates

- `resources/list` discovers up to 50 `.fig`/`.jam`/`.deck` files under `SafeRoot` (up to depth 4) as `fig://doc/{path}/tree`.
- `resources/templates/list` exposes:
  - `fig://doc/{path}/tree` (`application/json`)
  - `fig://doc/{path}/variables` (`application/json`)
  - `fig://doc/{path}/tokens/{format}` (`text/plain` — `dtcg`, `css`, `tailwind`, `json`)
  - `fig://doc/{path}/components` (`application/json`)
  - `fig://doc/{path}/fonts` (`application/json`)
  - `fig://doc/{path}/bindings` (`application/json`)

### Prompts

- `plugin:lint:audit_layers`
- `plugin:analyze:design_review`
