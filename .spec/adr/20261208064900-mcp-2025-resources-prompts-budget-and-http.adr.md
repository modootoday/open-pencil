---
id: adr:open-pencil/20261208064900
title: MCP 2025 context budget, resources, prompts, annotations, and optional HTTP
status: active
decision_makers: ["@myso-kr"]
created: 2026-12-08T06:49:00Z
updated: 2026-12-08T06:49:00Z
rel:
  depends_on: [sot:open-pencil/rust-lua-architecture]
  governs: [.spec, crates/open-pencil-mcp, crates/open-pencil-cli]
---

# MCP 2025 context budget, resources, prompts, annotations, and optional HTTP

## Context

Phase 1 delivered baseline `open-pencil-mcp` stdio JSON-RPC (`ping`, `initialize`, `tools/list`, `tools/call`). Running MCP agents against real `.fig` documents requires preventing multi-megabyte JSON tree responses from overflowing LLM context windows, exposing first-class MCP 2025 Resources, Prompts, and Tool Annotations, wiring the lossless `fig_patch` tool, and optionally serving loopback HTTP without pulling Tokio into the default binary.

## Decision

1. **Result size budget & narrowing pagination (`MAX_RESULT_BYTES = 900_000`)**:
   - Mirror upstream `packages/mcp/src/result.ts` byte ceiling (`900_000` bytes). Responses exceeding the budget fail closed with structured narrowing guidance (`max_depth`, `root_id`, `node_types`, `cursor`, `limit`, `fig_node`, `fig_find`).
   - Support optional `root_id`, `node_types`, `cursor`, and `limit` pagination parameters on `fig_tree`, `fig_find`, and `fig_query`.
2. **MCP 2025 Resources & URI Templates (`resources/list`, `resources/templates/list`, `resources/read`)**:
   - Serve `fig://doc/{path}/tree`, `fig://doc/{path}/variables`, and `fig://doc/{path}/tokens/{format}` (`css`, `tailwind`, `dtcg`, `json`) under strict `SafeRoot` containment and `MAX_RESULT_BYTES` budgeting.
3. **Lua-backed Prompts (`prompts/list`, `prompts/get`)**:
   - Bridge `PluginHostApi::{list_prompts, get_prompt}` directly into MCP prompt discovery and rendering.
4. **Tool Annotations & `fig_patch`**:
   - Attach `readOnlyHint`, `destructiveHint`, `idempotentHint`, and `openWorldHint` on every core and plugin tool, and expose `fig_patch` (defaulting `dry_run = true`).
5. **Feature-gated Streamable HTTP (`--features http`)**:
   - Keep default builds 100% zero-Tokio stdio. Behind `feature = "http"`, integrate synchronous `tiny_http_dh` bound to loopback (`127.0.0.1`) with constant-time Bearer scoped token enforcement (`mcp`, `rpc`, `files`).

## Consequences

- Default `openpencil` binaries add zero networking dependencies while `--features http` delivers an authenticated loopback HTTP JSON-RPC endpoint for local IDEs and daemons.
- Every tool response, resource read, and prompt render preserves `SafeRoot` path isolation and bounded output size.
