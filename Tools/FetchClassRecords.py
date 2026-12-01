#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Fetches public game records of given classes until each has --count records with state hashes.

For each build of a class (BuildClasses.toml) the live days come from Docs/Builds.md, or for builds missing
there from the upstream commit date up to --days-after days later. Per day and window (default every 3 hours,
20 minutes) the games whose length is nearest --target-seconds are fetched (Public
first; Singleplayer games when Public ones do not reach --count, unless --public-only). Records of other builds that turn up are kept in their own commit
directory. Requests are 0.5 s apart; the hold-out day 2026-10-02 is never fetched.

Usage: Tools/FetchClassRecords.py C091 [C092 ...] [--count 5] [--target-seconds 900] [--max-fetches 30]
Then: Tools/VerifyClass.sh <class>, Tools/CiRecords.py suggest/add.
"""

import argparse
import gzip
import json
import re
import subprocess
import sys
import tomllib
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "Tools"))

import FetchRecords  # noqa: E402
from DiscoverBuilds import duration  # noqa: E402

TOML = ROOT / "Crates/Engine/src/Builds/BuildClasses.toml"
BUILDS_DOC = ROOT / "Docs/Builds.md"
ROW_RE = re.compile(r"^\| `([0-9a-f]{12})` \| [^|]* \| (\d{4}-\d{2}-\d{2}) \| (\d{4}-\d{2}-\d{2}) \|", re.M)


def live_days(commit12: str, upstream: Path, days_after: int) -> list[str]:
    """UTC days a build was seen (Docs/Builds.md), else its commit day plus days_after days."""
    rows = {m.group(1): (m.group(2), m.group(3)) for m in ROW_RE.finditer(BUILDS_DOC.read_text(encoding="utf-8"))}
    if commit12 in rows:
        first, last = (date.fromisoformat(d) for d in rows[commit12])
    else:
        stamp = subprocess.run(["git", "-C", str(upstream), "log", "-1", "--format=%cI", commit12], capture_output=True, text=True).stdout.strip()
        if not stamp:
            return []
        first = datetime.fromisoformat(stamp).astimezone(timezone.utc).date()
        last = min(first + timedelta(days=days_after), datetime.now(timezone.utc).date() - timedelta(days=1))
    return [(first + timedelta(days=i)).isoformat() for i in range((last - first).days + 1)]


def local_records(records: Path, builds: list[str]) -> int:
    """Number of local records of these builds."""
    return sum(len(list((records / b).glob("*.json.gz"))) for b in builds)


def fetch_class(fetcher: FetchRecords.Fetcher, cls: str, builds: list[str], args: argparse.Namespace) -> int:
    """Fetches records of one class (Public games first, then Singleplayer); returns how many it has afterwards."""
    budget = [args.max_fetches]
    for types in (["Public"], [] if args.public_only else ["Singleplayer"]):
        if types and local_records(args.records, builds) < args.count:
            fetch_pass(fetcher, cls, builds, types, budget, args)
    return local_records(args.records, builds)


def fetch_pass(fetcher: FetchRecords.Fetcher, cls: str, builds: list[str], types: list[str], budget: list[int], args: argparse.Namespace) -> None:
    """One pass over the live days of every build of a class with one game type."""
    windows = args.windows.split(",")
    for build in builds:
        span = live_days(build, args.upstream, args.days_after)
        # Middle days first: there the build is most likely the only live one.
        days = sorted(span, key=lambda d: abs(span.index(d) - len(span) // 2))
        for day in days:
            for window in windows:
                if local_records(args.records, builds) >= args.count or budget[0] <= 0:
                    return
                if day in fetcher.exclude_days:
                    continue
                start = datetime.fromisoformat(f"{day}T{window}:00+00:00")
                iso = "%Y-%m-%dT%H:%M:%SZ"
                try:
                    games = fetcher.list_games(start.strftime(iso), (start + timedelta(minutes=20)).strftime(iso), 200, None, None)
                except (subprocess.CalledProcessError, ValueError) as error:
                    print(f"{cls}: listing {day} {window} failed: {error}", file=sys.stderr)
                    continue
                pool: list[dict[str, Any]] = sorted(
                    (g for g in games if g.get("type") in types and duration(g) >= args.min_seconds),
                    key=lambda g: abs(duration(g) - args.target_seconds))
                for game in pool[: args.per_window]:
                    try:
                        path = FetchRecords.fetch_into(fetcher, game["game"], args.records)
                    except (PermissionError, subprocess.CalledProcessError, ValueError, KeyError) as error:
                        print(f"{cls}: fetch {game['game']} failed: {error}", file=sys.stderr)
                        continue
                    budget[0] -= 1
                    commit = json.loads(gzip.decompress(path.read_bytes()))["gitCommit"][:12]
                    print(f"{cls}: {game['game']} {day} {window} -> {commit}{' (match)' if commit in builds else ''}", flush=True)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("classes", nargs="+")
    parser.add_argument("--count", type=int, default=5, help="records wanted per class (default 5)")
    parser.add_argument("--target-seconds", type=float, default=900, help="preferred game length (default 900 s)")
    parser.add_argument("--min-seconds", type=float, default=240, help="shortest game considered (default 240 s)")
    parser.add_argument("--per-window", type=int, default=2, help="games fetched per window (default 2)")
    parser.add_argument("--max-fetches", type=int, default=30, help="download budget per class (default 30)")
    parser.add_argument("--windows", default="06:00,18:00,12:00,00:00,09:00,21:00,03:00,15:00", help="window starts, HH:MM UTC, in order of use")
    parser.add_argument("--public-only", action="store_true", help="never fall back to Singleplayer games")
    parser.add_argument("--days-after", type=int, default=7, help="live days assumed after the commit date of builds missing from Docs/Builds.md")
    parser.add_argument("--records", type=Path, default=ROOT / "Cache" / "Records")
    parser.add_argument("--upstream", type=Path, default=ROOT / "Cache" / "OpenFrontIO")
    args = parser.parse_args(argv)
    table = tomllib.loads(TOML.read_text(encoding="utf-8"))
    fetcher = FetchRecords.Fetcher(FetchRecords.http_get, FetchRecords.DEFAULT_EXCLUDE_DAYS)
    short = 0
    for cls in args.classes:
        builds = [str(b) for b in table["class"][cls]["builds"]]
        have = fetch_class(fetcher, cls, builds, args)
        print(f"{cls}: {have} records ({', '.join(builds)})", flush=True)
        short += have < args.count
    return 1 if short else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
