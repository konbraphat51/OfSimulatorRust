#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Prepares the git-ignored Cache/ of a fresh checkout (any OS, stdlib only): upstream clone, baseline maps, CI records.

Steps (each skipped when already done):
  1. Cache/OpenFrontIO: blob-less partial clone of upstream (objects are fetched on demand; auto gc off).
  2. Cache/Worktrees/<baseline12>: worktree of the baseline build, the `--maps` directory of every tool.
     --sparse checks out only the map directories the CI manifest needs (CI; not usable by Reference/Setup.sh).
  3. Cache/Records/<commit12>/<id>.json.gz: the records of Crates/Engine/tests/Golden/CiRecords.json for --tier
     (fetched by game id, 0.5 s apart, never from the hold-out day; see Tools/FetchRecords.py).

Usage: Tools/Bootstrap.py [--tier pr|full|none] [--sparse] [--refresh] [--cache DIR]
Next steps are printed at the end (cargo build, Reference/Setup.sh for the upstream tracer).
"""

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "Tools"))

import CiRecords  # noqa: E402

UPSTREAM_URL = "https://github.com/openfrontio/OpenFrontIO.git"
BASELINE = "4e837520e886"


def run_git(*args: str, cwd: Path | None = None) -> str:
    """Runs git and returns stdout; raises with stderr on failure."""
    result = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if result.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result.stdout


def default_cache() -> Path:
    """Cache/ of the main checkout (a worktree under Cache/Wt/<name> shares it)."""
    if ROOT.parent.name == "Wt":
        return ROOT.parent.parent
    return ROOT / "Cache"


def ensure_upstream(upstream: Path, refresh: bool) -> None:
    """Clones upstream blob-less, or fetches new commits and tags with --refresh."""
    if not (upstream / ".git").exists():
        print(f"cloning {UPSTREAM_URL} into {upstream} (blob-less)", flush=True)
        upstream.parent.mkdir(parents=True, exist_ok=True)
        run_git("clone", "--quiet", "--filter=blob:none", "--no-checkout", UPSTREAM_URL, str(upstream))
    elif refresh:
        print("fetching upstream commits and tags", flush=True)
        run_git("-C", str(upstream), "fetch", "--quiet", "--tags", "origin")
    # Lazy blob fetches create many small packs; background gc on each one wastes minutes.
    run_git("-C", str(upstream), "config", "gc.auto", "0")
    run_git("-C", str(upstream), "config", "maintenance.auto", "false")


def ensure_baseline(upstream: Path, worktree: Path, sparse_maps: list[str] | None) -> None:
    """Creates the baseline worktree; with sparse_maps only those resources/maps/<key> directories."""
    full = run_git("-C", str(upstream), "rev-parse", f"{BASELINE}^{{commit}}").strip()
    if worktree.exists() and not (worktree / ".git").exists():
        shutil.rmtree(worktree)
    if not worktree.exists():
        print(f"creating baseline worktree {worktree}", flush=True)
        worktree.parent.mkdir(parents=True, exist_ok=True)
        run_git("-C", str(upstream), "worktree", "add", "--quiet", "--detach", "--no-checkout", str(worktree), full)
        if sparse_maps is None:
            run_git("-C", str(worktree), "checkout", "--quiet", full)
    if sparse_maps is not None:
        patterns = [f"/resources/maps/{key}/" for key in sorted(set(sparse_maps))]
        run_git("-C", str(worktree), "sparse-checkout", "set", "--no-cone", *patterns)
        run_git("-C", str(worktree), "checkout", "--quiet", full)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tier", choices=["pr", "full", "none"], default="pr", help="CI manifest records to fetch (default pr)")
    parser.add_argument("--sparse", action="store_true", help="baseline worktree with only the manifest's maps (CI)")
    parser.add_argument("--refresh", action="store_true", help="fetch new upstream commits and tags")
    parser.add_argument("--cache", type=Path, default=None, help="cache directory (default <repo>/Cache)")
    args = parser.parse_args(argv)
    cache = (args.cache or default_cache()).resolve()
    upstream = cache / "OpenFrontIO"
    manifest = CiRecords.load_manifest()
    ensure_upstream(upstream, args.refresh)
    sparse = [e["mapKey"] for e in manifest] if args.sparse else None
    ensure_baseline(upstream, cache / "Worktrees" / BASELINE, sparse)
    failed = 0
    if args.tier != "none":
        failed = CiRecords.fetch(CiRecords.select(manifest, args.tier), cache / "Records")
    print(f"cache ready: {cache}" + (f" ({failed} records failed)" if failed else ""))
    print("next: cargo build --release   (or --profile verify while porting)")
    print(f"      Tools/CiRecords.py run --tier {args.tier if args.tier != 'none' else 'pr'}   (hash check of the CI records)")
    print("      Reference/Setup.sh <commit>   (upstream tracer for Tools/Triage.sh --trace; needs Node and npm)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
