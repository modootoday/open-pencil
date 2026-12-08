---
id: sot:open-pencil/public-surface
title: Public Surface and Documentation Separation
status: active
verify: python3 verify/scripts/governance-check.py ci
owners: ["@myso-kr"]
created: 2026-12-07T20:30:47Z
updated: 2026-12-07T20:30:47Z
rel:
  depends_on: [sot:open-pencil/language-english-only]
  governs: [README.md, .github, skills]
---

# Public Surface and Documentation Separation

Version 0.1.0. Strict boundary separating public human-facing documentation from internal agent/governance artifacts.

## Rule

1. **Human vs Agent surfaces**: Human-facing docs (`README.md`, `LICENSE`, GitHub Releases for internal binary distribution, issue templates, `studio/` React/TSX UI shell sources, and `skills/` entrypoints) stay clear, concise, and free of internal agent notation. Root `LICENSE` preserves upstream MIT attribution alongside ModooToday contributors. Agent/governance surfaces live under `.spec/`, `.agents/`, `AGENTS.md`, and `verify/`.
2. **Zero raw Specfold syntax on human docs**: `README.md` MUST NOT contain raw `[[...]]` cross-link tokens.
3. **Zero local environment leakage**: No tracked file may contain user home paths, private tokens, credentials, or internal session URLs.
4. **Automated drift gate**: `.github/workflows/public-surface-drift.yml` runs `verify/scripts/governance-check.py ci` on every PR targeting `modootoday/main` and on daily schedule.

## Why

Borrowed from `modootoday/arks` (`public-surface.sot.md`), separating human docs from internal agent specifications prevents broken links, leaked local paths, and spec jargon from polluting user-facing documentation.

## Verification

1. `python3 verify/scripts/governance-check.py ci` passes with zero errors.
2. `Public surface drift` workflow passes on Pull Requests.
