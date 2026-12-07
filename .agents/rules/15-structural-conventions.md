# Structural & Modularity Conventions

- Enforce Single Responsibility Principle (SRP): one bounded context per workspace crate and primary module; reject catch-all `util` or `common` modules.
- Enforce inner-to-outer dependency direction: pure domain logic (`open-pencil-core`) -> sandboxed Lua plugin host (`open-pencil-lua`) -> MCP transport (`open-pencil-mcp`) -> CLI binary (`open-pencil-cli`).
- Forbid flat dumps at repository root, inside `crates/*/src/`, or inside `verify/`; use grouped domain folders.
- Enforce the Lightweight 4-Crate Budget: maximum 4 workspace crates unless a superseding active ADR justifies an additional crate. Zero Node/Bun/JS/browser dependencies on the managed "modootoday/main" branch.
- Prefer Cargo workspace standards (`Cargo.toml`, `crates/<name>/src/`, standard `tests` and `testdata` dirs) and Lua 5.4 plugin standards (`plugins/<name>/plugin.lua`).
