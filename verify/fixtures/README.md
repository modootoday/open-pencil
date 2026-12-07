# Verification Fixtures

Design test fixtures for `.fig` parser, semantic inspector, lossless patcher, `.sketch` ZIP+JSON inspector, interchange plugin, and Lua sandbox verification.

All fixtures in this directory are stored directly in Git without Git LFS pointers (`.fig` and `.sketch` files as binary archives/blobs, `.pen` files as UTF-8 JSON).

## Upstream Fixture Manifest

| Fixture | Upstream Path (`master`) | Size (bytes) | SHA-256 |
| --- | --- | ---: | --- |
| `slots.fig` | `tests/fixtures/slots.fig` | 45710 | `5d3c0855b44db5552c8ac801225062b5f4d88bed08fc7e1a72b829cbb00b29a6` |
| `variable-override-precedence.fig` | `tests/fixtures/variable-override-precedence.fig` | 41243 | `636796f9c78161e084ebd972b5a7d78a7d7c5211e48047e576249946d3237e78` |
| `circle-text.fig` | `tests/fixtures/circle-text.fig` | 155324 | `23fd94a2593021ca996d96ebe33701aca0831936299f2b2da6819f3709f6136a` |
| `pencil_button.pen` | `tests/fixtures/pencil_button.pen` | 2433 | `db22a3589cd4a8dc1e1779c13c33d522ec8f2ab63aba80442a7302b1d7a7a6be` |
| `pen-variables.pen` | `tests/fixtures/pen-variables.pen` | 1769 | `117ac74b33b05ded0f0b3465fbff71d98292ac1a96b61a30c07182402f2cf21f` |

## Synthetic Interchange Fixtures

| Fixture | Format | Purpose |
| --- | --- | --- |
| `minimal.sketch` | `.sketch` (ZIP + JSON) | Synthetic minimal Sketch archive (`meta.json`, `document.json`, `pages/*.json`) covering symbol masters, shared text styles, named colors, and decompression-bomb safety checks |

## Fixture Coverage

- `.fig` fixtures (`slots.fig`, `variable-override-precedence.fig`, `circle-text.fig`): cover component/slot hierarchies, variable override and mode resolution, typography, paints, and lossless incremental patching.
- `.pen` fixtures (`pencil_button.pen`, `pen-variables.pen`): mirrored from `master:tests/fixtures/` for interchange inspection (`.pen` JSON theme variables, frames, and nodes).
- `.sketch` fixture (`minimal.sketch`): offline integration fixture for pure-Rust `SketchDocumentSummary` inspection via `openpencil sketch`, `openpencil.sketch_inspect`, and MCP `sketch_inspect`.

## Integrity Verification

Verify fixture integrity before running offline test suites:

```bash
sha256sum verify/fixtures/*.fig verify/fixtures/*.pen verify/fixtures/*.sketch
```

On Windows PowerShell:

```powershell
Get-FileHash verify/fixtures/*.fig, verify/fixtures/*.pen, verify/fixtures/*.sketch -Algorithm SHA256
```
