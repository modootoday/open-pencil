---
id: sot:open-pencil/language-english-only
title: English-Only Tracked Surface
status: active
verify: python3 verify/scripts/governance-check.py ci
owners: ["@myso-kr"]
created: 2026-12-07T20:30:47Z
updated: 2026-12-07T20:30:47Z
rel:
  governs: [.spec, .agents, AGENTS.md, README.md, .github]
---

# English-Only Tracked Surface

Version 0.1.0. Normative language boundary between tracked repository artifacts and owner chat.

## Rule

1. **100% English in tracked files**: All `.spec/` specifications, `.agents/` rules, `AGENTS.md`, `README.md`, `.github/` templates/workflows, source code, comments, commit messages, and PR titles/descriptions MUST be written exclusively in English.
2. **Hangul ban on tracked surfaces**: No Hangul code points (`[\uAC00-\uD7A3\u1100-\u11FF\u3130-\u318F]`) may appear in tracked documentation, specs, governance configs, commit messages, or PR titles.
3. **Owner chat exception**: Interactive replies directly to the repository owner in agent conversations are delivered in natural Korean.

## Why

English-only technical artifacts ensure unambiguous cross-tooling parsing, upstream PR portability, and consistent automated CI regex enforcement (`governance-check.py`, `pr-title.yml`), matching `modootoday/arks` governance.

## Verification

1. `python3 verify/scripts/governance-check.py ci` scans all watched tracked files and rejects any Hangul match.
2. `.github/workflows/pr-title.yml` rejects Hangul in Pull Request titles on GitHub Actions.
