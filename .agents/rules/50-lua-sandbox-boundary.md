# Lua 5.4 Sandbox Boundary

- Rust core (`open-pencil-core`) MUST have zero dependency on `mlua`, Lua state, or plugin registries.
- `open-pencil-lua` MUST instantiate Lua 5.4 (`mlua`) with fail-closed sandboxing: allow only `TABLE | STRING | MATH | UTF8` standard libraries and block `io`, `os`, `package`, `debug`, and `ffi`.
- Enforce bounded execution: memory cap (`<= 32 MiB` default) and instruction-count fuel limits on every plugin invocation.
- Every filesystem path crossed from Lua host callbacks MUST pass through `SafeRoot` canonical symlink containment inside `open-pencil-core`.
- Fail-closed capability gating: plugin manifests MUST declare required capabilities (`doc:read`, `doc:patch`); undeclared host document API calls fail closed with a sandbox violation.
- Instruction fuel hooks MUST attach via an RAII drop guard (`remove_hook()`) so hooks never leak across returns, Lua errors, or Rust unwinds.
- Third-party and workspace plugins under `plugins` are integrity-pinned via `plugins.lock` SHA-256 verification.
- Keep `meta/openpencil.d.lua` synchronized with `open-pencil-lua` host bridge definitions (`cargo test` golden check).
- Keep all `unsafe` code out of plugin host bridges unless explicitly justified by a `// SAFETY:` invariant and approved in an active ADR.
