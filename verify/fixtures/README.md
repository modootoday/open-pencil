# Verification Fixtures

Binary `.fig` test fixtures extracted from the upstream `master` mirror (`tests/fixtures/*.fig`) for parser, inspector, and Lua plugin verification.

All fixtures in this directory are stored directly in Git as standard binary blobs (zero Git LFS pointers).

## Upstream Fixture Manifest

| Fixture | Upstream Path (`master`) | Size (bytes) | SHA-256 |
| --- | --- | ---: | --- |
| `slots.fig` | `tests/fixtures/slots.fig` | 45710 | `5d3c0855b44db5552c8ac801225062b5f4d88bed08fc7e1a72b829cbb00b29a6` |
| `variable-override-precedence.fig` | `tests/fixtures/variable-override-precedence.fig` | 41243 | `636796f9c78161e084ebd972b5a7d78a7d7c5211e48047e576249946d3237e78` |
| `circle-text.fig` | `tests/fixtures/circle-text.fig` | 155324 | `23fd94a2593021ca996d96ebe33701aca0831936299f2b2da6819f3709f6136a` |

## Integrity Verification

Verify extracted fixture integrity before running offline test suites:

```bash
sha256sum verify/fixtures/*.fig
```

On Windows PowerShell:

```powershell
Get-FileHash verify/fixtures/*.fig -Algorithm SHA256
```