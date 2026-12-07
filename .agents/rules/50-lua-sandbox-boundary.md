# Lua 5.4 Sandbox Boundary

- Rust core (`op-core`) MUST have zero dependency on `mlua`, Lua state, or plugin registries.
- `op-lua` MUST instantiate Lua 5.4 (`mlua`) with fail-closed sandboxing: allow only `TABLE | STRING | MATH | UTF8` standard libraries and block `io`, `os`, `package`, `debug`, and `ffi`.
- Enforce bounded execution: memory cap (`<= 32 MiB` default) and instruction-count fuel limits on every plugin invocation.
- Every filesystem path crossed from Lua host callbacks MUST pass through `SafeRoot` canonical symlink containment inside `op-core`.
- Keep all `unsafe` code out of plugin host bridges unless explicitly justified by a `// SAFETY:` invariant and approved in an active ADR.
