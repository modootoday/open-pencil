---
id: sot:open-pencil/delivery-and-ci
title: Delivery, CI/CD, and Supply-Chain Governance
status: active
verify: python3 verify/scripts/governance-check.py ci && specfold check
owners: ["@myso-kr"]
created: 2026-12-07T20:30:48Z
updated: 2026-12-07T20:30:48Z
rel:
  depends_on: [sot:open-pencil/agent-governance, sot:open-pencil/public-surface]
  governs: [.github, verify]
---

# Delivery, CI/CD, and Supply-Chain Governance

Version 0.1.0. Unified CI/CD, runner routing, branch protection rulesets, and supply-chain verification standard synthesizing `modootoday/arks`, `modootoday/x.ws.github`, and upstream `open-pencil` security controls.

## Rule

### 1. Runner Routing (`CI_RUNNER_LABEL`)

1. Single-runner Linux CI jobs (`specfold`, `supply-chain`, `gate`) MUST declare `runs-on: ${{ vars.CI_RUNNER_LABEL || 'ubuntu-24.04' }}` and explicit `timeout-minutes`; multi-OS test/release matrices target `windows-2025`, `macos-15`, and `${{ vars.CI_RUNNER_LABEL || 'ubuntu-24.04' }}`.
2. Because `modootoday/open-pencil` is a Public fork and ModooToday Org self-hosted runner groups (`Default`, `modootoday-browser-private`) enforce `allows_public_repositories = false`, repository variable `CI_RUNNER_LABEL = ubuntu-24.04` overrides the Org `datalab` default safely.
3. CI setup steps MUST check `command -v specfold` before downloading `specfold v0.7.2` (with mandatory SHA-256 verification) so workflows remain immediately portable to Org self-hosted runners if visibility or runner groups change.

### 2. Required Workflows & Security Hygiene

4. **Third-party action pinning**: Every external `uses:` action in `.github/workflows/` MUST be pinned to a full 40-hex commit SHA with its version in an inline comment.
5. **Minimal permissions**: Workflows default to `permissions: contents: read`, elevating only specific jobs that push releases or sync `master`.
6. **Active workflows on `modootoday/main`**:
   - `.github/workflows/ci.yml`: Runs on `pull_request` to `modootoday/main` and `workflow_dispatch`. Executes `Specfold & governance` (`specfold check`, `governance-check.py ci`, `generate-package-manifests.py --self-test`), cross-OS `Rust` matrix (`ubuntu-24.04`, `windows-2025`, `macos-15` covering `fmt`, `clippy --all-features -D warnings`, `--no-default-features`, `--all-features`), `Supply chain` (`cargo-deny`, `cargo-shear`, `osv-scanner`, `cargo-cyclonedx`), and fail-closed `CI gate`.
   - `.github/workflows/release.yml`: Runs on `modoo-v*` tags and `workflow_dispatch`. Builds `--all-features --locked` across Linux/Windows/macOS, attaches `SHA256SUMS.txt`, per-archive `.sha256`, CycloneDX 1.5 SBOM, `openpencil.rb`/`openpencil.json` manifests, and SLSA build provenance (`actions/attest-build-provenance`); optionally pushes tap/bucket updates when `HOMEBREW_TAP_TOKEN` / `SCOOP_BUCKET_TOKEN` secrets are configured.
   - `.github/workflows/pr-title.yml`: Enforces Conventional Commit syntax and zero Hangul on PR titles.
   - `.github/workflows/public-surface-drift.yml`: Runs `governance-check.py ci` on PRs and daily cron.
   - `.github/workflows/upstream-sync.yml`: Weekly + manual `merge-upstream` fast-forward sync of `master` mirror + upstream crate version summary.
7. **Disabled upstream workflows**: Upstream web/cloud/Tauri deploy/nightly/image workflows (13 workflow files + 2 stale deploy IDs on `origin`) remain disabled in repository Actions settings.

### 3. Branch & Tag Protection (GitHub Rulesets)

8. `.github/rulesets/master-upstream-mirror.json`: Protects `refs/heads/master` against direct pushes, deletion, and non-fast-forward rewrites.
9. `.github/rulesets/modootoday-main-protection.json`: Protects `refs/heads/modootoday/main` with required PRs, `required_linear_history`, conversation resolution, deletion/force-push protection, and required status checks `PR title` and `CI gate`.
10. `.github/rulesets/release-tags-protection.json`: Protects `refs/tags/v*` and `refs/tags/modoo-v*` against deletion, overwrite, and force updates.
11. Repository settings enforce `default_branch = modootoday/main`, `allow_squash_merge = true`, `allow_merge_commit = false`, `allow_auto_merge = true`, `delete_branch_on_merge = true`, `secret_scanning = enabled`, `secret_scanning_push_protection = enabled`, and `dependabot_security_updates = enabled`.

## Why

Combining `arks`'s fail-closed `CI gate`, `PR title`, `Public surface drift`, and Ruleset specs with `open-pencil`'s strict SHA-pinning and `x.ws.github`'s `CI_RUNNER_LABEL` abstraction delivers zero-cost governance and clean upgradeability.

## Verification

1. `python3 verify/scripts/governance-check.py ci` confirms valid Ruleset JSONs and SHA-pinned workflow actions.
2. Live GitHub PR checks `PR title`, `CI gate`, and `Public surface drift` pass green on `modootoday/main`.
