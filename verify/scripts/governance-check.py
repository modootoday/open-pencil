#!/usr/bin/env python3
"""Deterministic governance and public-surface checks for modootoday/open-pencil."""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HANGUL_RE = re.compile(r"[\uAC00-\uD7A3\u1100-\u11FF\u3130-\u318F]")
HOME_PATH_RE = re.compile(r"(?:C:\\Users\\|/Users/|/home/)[^\s`\"')>]+", re.IGNORECASE)
SPEC_LINK_RE = re.compile(r"\[\[(?:sot|adr|plan|runbook|research|change):[^\]]+\]\]")
UNPINNED_USES_RE = re.compile(r"uses:\s*([A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+)@([^\s#]+)")
SHA_REF_RE = re.compile(r"^[0-9a-f]{40}$")
CC_HEADER_RE = re.compile(
    r"^(feat|fix|refactor|perf|docs|test|build|ci|chore)(\([a-z0-9._/-]+\))?!?: .+"
)
FORBIDDEN_TRAILER_RE = re.compile(r"(?im)^Co-authored-by:.*(?:claude|anthropic|openai|gemini|copilot|gpt)")

WATCHED_PREFIXES = (
    ".spec/",
    ".agents/",
    ".github/",
    ".arks/profiles/",
    "crates/",
    "meta/",
    "plugins/",
    "skills/",
    "verify/",
)
WATCHED_EXACT = {"AGENTS.md", "README.md", "spec.toml", "plugins.lock"}
TEXT_SUFFIXES = {".md", ".yml", ".yaml", ".json", ".toml", ".py", ".rs", ".lua", ".txt", ".lock"}


def git_tracked_files() -> list[str]:
    out = subprocess.check_output(
        ["git", "ls-files"], cwd=ROOT, text=True, encoding="utf-8", errors="replace"
    )
    tracked = {line.strip() for line in out.splitlines() if line.strip()}
    # Also scan untracked non-ignored files under watched dirs for pre-commit `gate` checks.
    untracked_out = subprocess.check_output(
        ["git", "ls-files", "--others", "--exclude-standard"],
        cwd=ROOT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    for line in untracked_out.splitlines():
        if line.strip():
            tracked.add(line.strip())
    return sorted(tracked)


def is_watched(rel: str) -> bool:
    if rel in WATCHED_EXACT:
        return True
    return any(rel.startswith(prefix) for prefix in WATCHED_PREFIXES)


def check_text_hygiene(files: list[str]) -> list[str]:
    errors: list[str] = []
    for rel in files:
        if not is_watched(rel):
            continue
        path = ROOT / rel
        if not path.is_file() or path.suffix.lower() not in TEXT_SUFFIXES:
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        for idx, line in enumerate(text.splitlines(), start=1):
            if HANGUL_RE.search(line):
                errors.append(f"{rel}:{idx}: Hangul character forbidden in tracked files")
            if rel != "verify/scripts/governance-check.py" and HOME_PATH_RE.search(line):
                errors.append(f"{rel}:{idx}: local home directory path forbidden in tracked files")
        if rel == "README.md" and SPEC_LINK_RE.search(text):
            errors.append("README.md: raw [[...]] Specfold link syntax forbidden on human surface")
    return errors


def check_rulesets() -> list[str]:
    errors: list[str] = []
    rulesets_dir = ROOT / ".github" / "rulesets"
    if not rulesets_dir.is_dir():
        return errors
    for json_file in sorted(rulesets_dir.glob("*.json")):
        try:
            data = json.loads(json_file.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            errors.append(f"{json_file.relative_to(ROOT)}: invalid JSON ({exc})")
            continue
        if not isinstance(data, dict) or not data.get("name") or not data.get("rules"):
            errors.append(f"{json_file.relative_to(ROOT)}: missing required 'name' or 'rules'")
    return errors


def check_workflow_pins() -> list[str]:
    errors: list[str] = []
    wf_dir = ROOT / ".github" / "workflows"
    if not wf_dir.is_dir():
        return errors
    for wf in sorted(list(wf_dir.glob("*.yml")) + list(wf_dir.glob("*.yaml"))):
        rel = wf.relative_to(ROOT)
        for idx, line in enumerate(wf.read_text(encoding="utf-8").splitlines(), start=1):
            stripped = line.strip()
            if stripped.startswith("#"):
                continue
            m = UNPINNED_USES_RE.search(stripped)
            if not m:
                continue
            action, ref = m.group(1), m.group(2)
            if action.startswith("./"):
                continue
            if not SHA_REF_RE.match(ref):
                errors.append(f"{rel}:{idx}: third-party action {action}@{ref} must be SHA-pinned")
    return errors


def check_recent_commit() -> list[str]:
    errors: list[str] = []
    try:
        msg = subprocess.check_output(
            ["git", "log", "-1", "--pretty=%B"], cwd=ROOT, text=True, encoding="utf-8"
        ).strip()
    except subprocess.CalledProcessError:
        return errors
    if not msg:
        return errors
    header = msg.splitlines()[0].strip()
    if HANGUL_RE.search(msg):
        errors.append("HEAD commit message contains forbidden Hangul characters")
    if not CC_HEADER_RE.match(header):
        errors.append(f"HEAD commit header must follow Conventional Commits: {header!r}")
    if len(header) > 72:
        errors.append(f"HEAD commit header exceeds 72 chars ({len(header)}): {header!r}")
    if FORBIDDEN_TRAILER_RE.search(msg):
        errors.append("HEAD commit message contains forbidden AI Co-authored-by trailer")
    return errors


def main(argv: list[str]) -> int:
    mode = argv[1] if len(argv) > 1 else "ci"
    if mode not in {"ci", "gate"}:
        print(f"Usage: {argv[0]} [ci|gate]", file=sys.stderr)
        return 2

    files = git_tracked_files()
    errors: list[str] = []
    errors.extend(check_text_hygiene(files))
    errors.extend(check_rulesets())
    errors.extend(check_workflow_pins())
    if mode == "gate":
        errors.extend(check_recent_commit())

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    print(
        f"governance-check ({mode}): OK "
        f"({len([f for f in files if is_watched(f)])} watched files checked)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
