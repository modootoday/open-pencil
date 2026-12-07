## Summary

- Describe what changed and why.

## Parallel Lease

- Lane: `L-core | L-lua | L-mcp | L-cli | L-plugins | L-verify | L-docs | L-security | L-gov`
- Hot files touched: `none | Cargo.toml | Cargo.lock | spec.toml | AGENTS.md | .github/workflows/ci.yml`

## Specfold & Governance

- [ ] `specfold check` exits 0 with 0 warnings
- [ ] `python3 verify/scripts/governance-check.py gate` exits 0
- [ ] Cargo workspace (`cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`) passes if `Cargo.toml` is present

## Class

- `A0 | A1 | A2`
