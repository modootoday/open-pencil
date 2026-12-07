# Safety Guardrails

- Never commit directly to, amend, or force-push `master` (upstream mirror) or the protected integration branch ("modootoday/main").
- Never bypass hooks or verification (`--no-verify` is strictly forbidden).
- Never commit secrets, tokens, `.env` files, or local `.spec.local` scratch data.
- Never alter GitHub repository rulesets or CI protections to silence a failing check; fix the underlying defect instead.
