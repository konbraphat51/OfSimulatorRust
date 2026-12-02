#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Finds upstream builds that public games use but BuildClasses.toml does not know, and newer upstream release tags.

Samples the public API like Docs/Builds.md: per UTC day and window (default 06:00 and 18:00, 20 minutes), the
shortest Public game (and with --singleplayer the shortest Singleplayer game) is fetched into Cache/Records and
its gitCommit is read. Requests are 0.5 s apart; the hold-out day 2026-10-02 is never fetched.
Also lists upstream release tags newer than the newest known build (released, maybe not yet played).

Usage: Tools/DiscoverBuilds.py [--days 3] [--end YYYY-MM-DD] [--windows 06:00,18:00] [--singleplayer]
                               [--json FILE] [--markdown FILE] [--fail-on-new]
Exit code 3 with --fail-on-new when an unknown build or newer tag is found (CI watch job).
Next step for each unknown build: Tools/AddBuild.py <commit> (see the sync-upstream skill).
"""

import argparse
import gzip
import json
import subprocess
import sys
import tomllib
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "Tools"))

import FetchRecords  # noqa: E402

TOML = ROOT / "Crates/Engine/src/Builds/BuildClasses.toml"


def known_builds() -> dict[str, str]:
    """commit12 -> class id."""
    return dict(tomllib.loads(TOML.read_text(encoding="utf-8"))["builds"])


def duration(game: dict[str, Any]) -> float:
    """Game length in seconds from a listing entry (unknown lengths sort last)."""
    try:
        start = datetime.fromisoformat(str(game["start"]).replace("Z", "+00:00"))
        end = datetime.fromisoformat(str(game["end"]).replace("Z", "+00:00"))
        return (end - start).total_seconds()
    except (KeyError, ValueError):
        return float("inf")


def sample(fetcher: FetchRecords.Fetcher, days: list[str], windows: list[str], types: list[str], records: Path) -> dict[str, list[dict[str, Any]]]:
    """commit12 -> sightings (game id, day, type) of the sampled games."""
    seen: dict[str, list[dict[str, Any]]] = {}
    for day in days:
        if day in fetcher.exclude_days:
            continue
        for window in windows:
            start = datetime.fromisoformat(f"{day}T{window}:00+00:00")
            end = start + timedelta(minutes=20)
            iso = "%Y-%m-%dT%H:%M:%SZ"
            try:
                games = fetcher.list_games(start.strftime(iso), end.strftime(iso), 200, None, None)
            except (subprocess.CalledProcessError, ValueError) as error:
                print(f"listing {day} {window} failed: {error}", file=sys.stderr)
                continue
            for game_type in types:
                pool = sorted((g for g in games if g.get("type") == game_type and duration(g) > 60), key=duration)
                if not pool:
                    continue
                try:
                    path = FetchRecords.fetch_into(fetcher, pool[0]["game"], records)
                except (PermissionError, subprocess.CalledProcessError, ValueError, KeyError) as error:
                    print(f"fetch {pool[0]['game']} failed: {error}", file=sys.stderr)
                    continue
                commit = json.loads(gzip.decompress(path.read_bytes()))["gitCommit"][:12]
                seen.setdefault(commit, []).append({"game": pool[0]["game"], "day": day, "window": window, "type": game_type})
    return seen


def newer_tags(upstream: Path, known: dict[str, str]) -> list[tuple[str, str, str]]:
    """(tag, commit12, date) of upstream tags newer than the newest known build's commit date."""
    if not (upstream / ".git").exists():
        return []
    subprocess.run(["git", "-C", str(upstream), "fetch", "--quiet", "--tags", "origin"], check=False)
    out = subprocess.run(["git", "-C", str(upstream), "for-each-ref", "--sort=-creatordate",
                          "--format=%(refname:short) %(*objectname)%(objectname) %(creatordate:iso-strict)", "refs/tags"],
                         capture_output=True, text=True, check=True).stdout
    dates = subprocess.run(["git", "-C", str(upstream), "show", "-s", "--format=%cI", *known], capture_output=True, text=True).stdout.split()
    newest_known = max(datetime.fromisoformat(d) for d in dates)
    tags = []
    for line in out.splitlines():
        tag, sha, date = line.split(" ")
        # Annotated tags print the peeled commit before their own sha, lightweight tags only their sha.
        commit12 = sha[:12]
        if datetime.fromisoformat(date) <= newest_known:
            break
        if commit12 not in known:
            tags.append((tag, commit12, date[:10]))
    return tags


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--days", type=int, default=3, help="UTC days to sample, ending at --end (default 3)")
    parser.add_argument("--end", help="last day to sample, YYYY-MM-DD (default yesterday UTC)")
    parser.add_argument("--windows", default="06:00,18:00", help="comma-separated window starts (HH:MM UTC)")
    parser.add_argument("--singleplayer", action="store_true", help="also sample the shortest Singleplayer game per window")
    parser.add_argument("--records", type=Path, default=ROOT / "Cache" / "Records")
    parser.add_argument("--upstream", type=Path, default=ROOT / "Cache" / "OpenFrontIO")
    parser.add_argument("--json", type=Path, help="write the findings as JSON")
    parser.add_argument("--markdown", type=Path, help="append a Markdown report (for example $GITHUB_STEP_SUMMARY)")
    parser.add_argument("--fail-on-new", action="store_true", help="exit 3 when anything unknown is found")
    args = parser.parse_args(argv)
    end = datetime.strptime(args.end, "%Y-%m-%d").date() if args.end else (datetime.now(timezone.utc) - timedelta(days=1)).date()
    days = [(end - timedelta(days=i)).isoformat() for i in range(args.days)][::-1]
    known = known_builds()
    fetcher = FetchRecords.Fetcher(FetchRecords.http_get, FetchRecords.DEFAULT_EXCLUDE_DAYS)
    types = ["Public"] + (["Singleplayer"] if args.singleplayer else [])
    seen = sample(fetcher, days, args.windows.split(","), types, args.records)
    unknown = {c: s for c, s in seen.items() if c not in known}
    tags = newer_tags(args.upstream, known)
    lines = [f"## Upstream builds ({days[0]} to {days[-1]})", ""]
    for commit, sightings in sorted(seen.items(), key=lambda kv: kv[1][0]["day"]):
        status = f"class {known[commit]}" if commit in known else "**unknown**"
        lines.append(f"- `{commit}`: {status}, {len(sightings)} sampled games ({sightings[0]['day']} to {sightings[-1]['day']}), e.g. `{sightings[0]['game']}`")
    if tags:
        lines += ["", "Upstream release tags newer than every known build: " + ", ".join(f"{t} (`{c}`, {d})" for t, c, d in tags)]
    if unknown or tags:
        lines += ["", "Next: `Tools/AddBuild.py <commit>` for each, then port new classes (skill `sync-upstream`)."]
    else:
        lines += ["", "Every sampled build is known."]
    report = "\n".join(lines) + "\n"
    print(report)
    if args.markdown:
        with args.markdown.open("a", encoding="utf-8") as fh:
            fh.write(report)
    if args.json:
        args.json.write_text(json.dumps({"days": days, "seen": seen, "unknown": sorted(unknown), "tags": tags}, indent=1), encoding="utf-8")
    return 3 if args.fail_on_new and (unknown or tags) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
