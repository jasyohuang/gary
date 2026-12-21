#!/usr/bin/env python3
"""Generate a Tauri v2 updater manifest (latest.json) from signed release assets."""

from __future__ import annotations

import argparse
import datetime as dt
import json
from pathlib import Path
from typing import Dict, List, Tuple


def read_sig(path: Path) -> str:
    return path.read_text(encoding="utf-8").strip()


def build_manifest(assets_dir: Path, tag: str, repo: str) -> Tuple[dict, int]:
    version = tag.lstrip("vV").strip()
    if not version:
        raise ValueError(f"invalid release tag: {tag!r}")

    repo = repo.strip().strip("/")
    base_url = f"https://github.com/{repo}/releases/download/{tag}"
    pub_date = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    sig_files = sorted(p for p in assets_dir.iterdir() if p.is_file() and p.name.endswith(".sig"))
    platforms: Dict[str, dict] = {}
    matched = 0

    def add_platform(key: str, artifact: Path, sig_path: Path, overwrite: bool = True) -> None:
        if not overwrite and key in platforms:
            return
        platforms[key] = {
            "signature": read_sig(sig_path),
            "url": f"{base_url}/{artifact.name}",
        }

    for sig_path in sig_files:
        artifact_name = sig_path.name[:-4]
        artifact = assets_dir / artifact_name
        if not artifact.is_file():
            continue

        lower = artifact_name.lower()
        if artifact_name == "gary_aarch64.app.tar.gz":
            add_platform("darwin-aarch64", artifact, sig_path)
            matched += 1
        elif artifact_name == "gary_x64.app.tar.gz":
            add_platform("darwin-x86_64", artifact, sig_path)
            matched += 1
        elif lower.endswith("_x64-setup.exe"):
            add_platform("windows-x86_64-nsis", artifact, sig_path)
            add_platform("windows-x86_64", artifact, sig_path, overwrite=True)
            matched += 1
        elif lower.endswith(".msi"):
            add_platform("windows-x86_64-msi", artifact, sig_path)
            add_platform("windows-x86_64", artifact, sig_path, overwrite=False)
            matched += 1
        elif lower.endswith("_amd64.appimage") or lower.endswith("_x86_64.appimage"):
            add_platform("linux-x86_64-appimage", artifact, sig_path)
            add_platform("linux-x86_64", artifact, sig_path, overwrite=True)
            matched += 1
        elif lower.endswith("_amd64.deb"):
            add_platform("linux-x86_64-deb", artifact, sig_path)
            add_platform("linux-x86_64", artifact, sig_path, overwrite=False)
            matched += 1
        elif lower.endswith("_arm64.deb"):
            add_platform("linux-aarch64-deb", artifact, sig_path)
            add_platform("linux-aarch64", artifact, sig_path, overwrite=True)
            matched += 1

    manifest = {
        "version": version,
        "notes": f"G.A.R.Y. v{version} — see https://github.com/{repo}/releases/tag/{tag}",
        "pub_date": pub_date,
        "platforms": dict(sorted(platforms.items())),
    }
    return manifest, matched


def main(argv: List[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets-dir", required=True, type=Path)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args(argv)

    manifest, matched = build_manifest(args.assets_dir, args.tag, args.repo)
    if matched == 0:
        print(
            f"warning: no signed updater artifacts (.sig) found in {args.assets_dir}; skipping {args.output}"
        )
        return 0

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    keys = ", ".join(manifest["platforms"].keys())
    print(f"wrote {args.output} with {matched} signed artifact(s) ({keys})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
