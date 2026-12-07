#!/usr/bin/env python3
"""Generate Homebrew formula and Scoop bucket manifest from SHA256SUMS.txt."""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path

REQUIRED_ARCHIVES = (
    "openpencil-x86_64-unknown-linux-gnu.tar.gz",
    "openpencil-x86_64-pc-windows-msvc.zip",
    "openpencil-aarch64-apple-darwin.tar.gz",
)


def normalize_version(raw_tag: str) -> str:
    ver = raw_tag.strip()
    for prefix in ("modoo-v", "v"):
        if ver.startswith(prefix):
            ver = ver[len(prefix) :]
            break
    if not ver:
        raise ValueError(f"Empty release version derived from {raw_tag!r}")
    return ver


def parse_sha256sums(text: str) -> dict[str, str]:
    sums: dict[str, str] = {}
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        parts = stripped.split()
        if len(parts) < 2:
            raise ValueError(f"Malformed SHA256SUMS line: {line!r}")
        digest = parts[0].lower()
        name = parts[-1].lstrip("*").split("/")[-1]
        if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
            raise ValueError(f"Invalid SHA-256 digest in line: {line!r}")
        sums[name] = digest
    for required in REQUIRED_ARCHIVES:
        if required not in sums:
            raise ValueError(f"Missing required archive checksum: {required}")
    return sums


def render_homebrew_formula(repo: str, tag: str, version: str, sums: dict[str, str]) -> str:
    mac_arm = sums["openpencil-aarch64-apple-darwin.tar.gz"]
    linux_x64 = sums["openpencil-x86_64-unknown-linux-gnu.tar.gz"]
    base = f"https://github.com/{repo}/releases/download/{tag}"

    return f'''class Openpencil < Formula
  desc "Lightweight pure-Rust core and sandboxed Lua 5.4 plugin CLI/MCP for .fig files"
  homepage "https://github.com/{repo}"
  version "{version}"
  license "MIT"

  on_macos do
    on_arm do
      url "{base}/openpencil-aarch64-apple-darwin.tar.gz"
      sha256 "{mac_arm}"
    end
  end

  on_linux do
    on_intel do
      url "{base}/openpencil-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "{linux_x64}"
    end
  end

  def install
    bin.install "openpencil"
  end

  test do
    assert_match version.to_s, shell_output("#{{bin}}/openpencil --version")
  end
end
'''


def render_scoop_manifest(repo: str, tag: str, version: str, sums: dict[str, str]) -> str:
    win_x64 = sums["openpencil-x86_64-pc-windows-msvc.zip"]
    base = f"https://github.com/{repo}/releases/download/{tag}"
    payload = {
        "version": version,
        "description": "Lightweight pure-Rust core and sandboxed Lua 5.4 plugin CLI/MCP for .fig files",
        "homepage": f"https://github.com/{repo}",
        "license": "MIT",
        "architecture": {
            "64bit": {
                "url": f"{base}/openpencil-x86_64-pc-windows-msvc.zip",
                "hash": win_x64,
            }
        },
        "bin": ["openpencil.exe"],
        "checkver": {
            "github": f"https://github.com/{repo}",
        },
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": f"https://github.com/{repo}/releases/download/modoo-v$version/openpencil-x86_64-pc-windows-msvc.zip",
                    "hash": {"url": "$url.sha256"},
                }
            }
        },
    }
    return json.dumps(payload, indent=2) + "\n"


def self_test() -> int:
    sample_sums = "\n".join(
        f"{str(idx) * 64}  {name}" for idx, name in enumerate(REQUIRED_ARCHIVES, start=1)
    )
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        sums_file = tmp_path / "SHA256SUMS.txt"
        sums_file.write_text(sample_sums + "\n", encoding="utf-8")
        sums = parse_sha256sums(sums_file.read_text(encoding="utf-8"))
        ver = normalize_version("modoo-v0.3.0")
        rb = render_homebrew_formula("modootoday/open-pencil", "modoo-v0.3.0", ver, sums)
        scoop = render_scoop_manifest("modootoday/open-pencil", "modoo-v0.3.0", ver, sums)
        assert 'version "0.3.0"' in rb
        assert "openpencil-aarch64-apple-darwin.tar.gz" in rb
        parsed_scoop = json.loads(scoop)
        assert parsed_scoop["version"] == "0.3.0"
        assert parsed_scoop["bin"] == ["openpencil.exe"]
    print("generate-package-manifests: self-test OK")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Generate Homebrew and Scoop manifests")
    parser.add_argument("--self-test", action="store_true", help="Run dry-run verification")
    parser.add_argument("--repo", default="modootoday/open-pencil", help="GitHub owner/repo")
    parser.add_argument("--tag", default="", help="Release tag (for example modoo-v0.3.0)")
    parser.add_argument("--checksums", type=Path, help="Path to SHA256SUMS.txt")
    parser.add_argument("--out-dir", type=Path, help="Directory to write openpencil.rb and openpencil.json")
    args = parser.parse_args(argv)

    if args.self_test:
        return self_test()

    if not args.tag or not args.checksums or not args.out_dir:
        parser.error("--tag, --checksums, and --out-dir are required unless --self-test is passed")

    version = normalize_version(args.tag)
    sums = parse_sha256sums(args.checksums.read_text(encoding="utf-8"))
    args.out_dir.mkdir(parents=True, exist_ok=True)
    (args.out_dir / "openpencil.rb").write_text(
        render_homebrew_formula(args.repo, args.tag, version, sums),
        encoding="utf-8",
    )
    (args.out_dir / "openpencil.json").write_text(
        render_scoop_manifest(args.repo, args.tag, version, sums),
        encoding="utf-8",
    )
    print(f"Generated openpencil.rb and openpencil.json for {args.tag} in {args.out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
