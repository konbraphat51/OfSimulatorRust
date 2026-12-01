#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Adds new upstream builds to Crates/Engine/src/Builds/BuildClasses.toml without the full record index.

For each commit: the simulation code hash of Tools/BuildClassify.py decides.
  - Hash of an existing class: the build joins that class (no porting; verify a record of it).
  - New hash: a new class Cnnn (next free id) whose parent is the class with the fewest changed lines among
    the nearest candidates by changed file count; its section lists files, functions, PRs and risk exactly as
    Tools/BuildPlanGen.py writes them. The class stays unported until Edges/Cnnn.toml exists.
Builds with identical code passed together share one new class. Weight is 0 (unknown play time).

Usage: Tools/AddBuild.py <commit> [<commit>...] [--upstream Cache/OpenFrontIO] [--dry-run] [--candidates 6]
Afterwards: add the build rows to Docs/Builds.md (+ .ja.md), then port with the port-class skill.
"""

import argparse
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "Tools"))

import BuildClassify  # noqa: E402
import BuildPlanGen  # noqa: E402

TOML = ROOT / "Crates/Engine/src/Builds/BuildClasses.toml"
BASELINE = "4e837520e886"


def git(upstream: Path, *args: str) -> str:
    """git -C upstream <args> stdout; raises on failure."""
    return subprocess.run(["git", "-C", str(upstream), *args], capture_output=True, text=True, check=True).stdout


def resolve(upstream: Path, commit: str) -> str:
    """Full sha of a commit or tag, fetching upstream once when it is unknown."""
    try:
        return git(upstream, "rev-parse", f"{commit}^{{commit}}").strip()
    except subprocess.CalledProcessError:
        git(upstream, "fetch", "--quiet", "--tags", "origin")
        return git(upstream, "rev-parse", f"{commit}^{{commit}}").strip()


def representative(cls: str, body: dict) -> str:
    """Commit whose tree stands for a class (the baseline for C000, else its first build)."""
    return BASELINE if cls == "C000" else str(body["builds"][0])


def class_section(cls: str, h: str, parent: str, parent_rep: str, rep: str, files_parent: dict, files: dict,
                  maps_parent: dict, maps: dict, builds: list[str]) -> str:
    """TOML text of a new class section in the format of BuildPlanGen.py."""
    changes = BuildPlanGen.edge_detail(parent_rep, rep, files_parent, files)
    prs, _ = BuildPlanGen.prs_between(parent_rep, rep)
    added = sum(c["added"] for c in changes)
    deleted = sum(c["deleted"] for c in changes)
    categories = {c["category"] for c in changes}
    rewrites = sum(1 for c in changes if c["rewrite"])
    lines = added + deleted
    risk = "low"
    if lines > 300 or categories & {"AI behaviour change", "pathfinding change"}:
        risk = "medium"
    if lines > 2000 or rewrites or categories & {"PRNG switch", "DetMath / math"}:
        risk = "high"
    map_changes = [f"{m}:{f}" for m in sorted(set(maps_parent) | set(maps))
                   for f in sorted(set(maps_parent.get(m, {})) | set(maps.get(m, {})))
                   if maps_parent.get(m, {}).get(f) != maps.get(m, {}).get(f)]
    out = [f"\n[class.{cls}]", f'hash = "{h}"', f'parent = "{parent}"', "weight = 0.0", f"lines_changed = {lines}",
           f"size_est_rust_lines = {round(added + 0.25 * deleted)}", f'risk = "{risk}"',
           "builds = [" + ", ".join(f'"{b}"' for b in builds) + "]",
           "maps_changed = [" + ", ".join(json.dumps(x) for x in map_changes) + "]",
           "prs = [" + ", ".join(str(p) for p in prs) + "]"]
    for ch in changes:
        out += ["", f"[[class.{cls}.change]]", f'name = "{ch["file"]}"', f'kind = "{ch["category"]}"',
                f'lines = {ch["added"] + ch["deleted"]}', f"rewrite = {str(ch['rewrite']).lower()}",
                "functions = [" + ", ".join(json.dumps(x) for x in ch["functions"]) + "]"]
    print(f"  {cls}: parent {parent}, {lines} lines, risk {risk}, {len(changes)} files, PRs {prs[:12]}{' ...' if len(prs) > 12 else ''}")
    return "\n".join(out) + "\n"


def insert_build(text: str, commit12: str, cls: str) -> str:
    """Adds `commit12 = "cls"` at the end of [builds] and the commit to the class's builds list."""
    head, sep, rest = text.partition("\n[class.")
    text = head.rstrip("\n") + f'\n{commit12} = "{cls}"\n' + sep + rest
    pattern = re.compile(rf'(\[class\.{cls}\]\n(?:[^\[\n].*\n)*?builds = \[)([^\]]*)\]')
    return pattern.sub(lambda m: f'{m.group(1)}{m.group(2)}{", " if m.group(2) else ""}"{commit12}"]', text, count=1)


def add_build(upstream: Path, commit: str, candidates: int, dry_run: bool) -> str:
    """Adds one build; returns its class id."""
    text = TOML.read_text(encoding="utf-8")
    table = tomllib.loads(text)
    full = resolve(upstream, commit)
    commit12 = full[:12]
    if commit12 in table["builds"]:
        print(f"{commit12}: already class {table['builds'][commit12]}")
        return str(table["builds"][commit12])
    files, maps = BuildClassify.tree_files(str(upstream), full)
    h = BuildClassify.code_hash(files)
    same = [cls for cls, body in table["class"].items() if body.get("hash") == h]
    if same:
        print(f"{commit12}: same simulation code as {same[0]} (no porting; verify one of its records)")
        if not dry_run:
            TOML.write_text(insert_build(text, commit12, same[0]), encoding="utf-8")
        return same[0]
    BuildPlanGen.UP = str(upstream)
    trees = {cls: BuildClassify.tree_files(str(upstream), representative(cls, body)) for cls, body in table["class"].items()}
    by_files = sorted(trees, key=lambda c: sum(1 for k in set(trees[c][0]) | set(files) if trees[c][0].get(k) != files.get(k)))
    nearest = by_files[:candidates]
    distances = {c: BuildPlanGen.class_distance(trees[c][0], files) for c in nearest}
    parent = min(nearest, key=lambda c: (distances[c], c))
    new_id = f"C{max(int(c[1:]) for c in table['class']) + 1:03d}"
    print(f"{commit12}: new class {new_id}; changed lines to nearest classes: " + ", ".join(f"{c}={distances[c]}" for c in sorted(distances, key=distances.get)))
    section = class_section(new_id, h, parent, representative(parent, table["class"][parent]), full,
                            trees[parent][0], files, trees[parent][1], maps, [commit12])
    if not dry_run:
        head, sep, rest = text.partition("\n[class.")
        text = head.rstrip("\n") + f'\n{commit12} = "{new_id}"\n' + sep + rest
        TOML.write_text(text.rstrip("\n") + "\n" + section, encoding="utf-8")
    return new_id


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("commits", nargs="+", help="upstream commits or tags (for example v0.36.3)")
    parser.add_argument("--upstream", type=Path, default=ROOT / "Cache" / "OpenFrontIO")
    parser.add_argument("--candidates", type=int, default=6, help="nearest classes by changed file count to diff fully")
    parser.add_argument("--dry-run", action="store_true", help="print the decision, write nothing")
    args = parser.parse_args(argv)
    for commit in args.commits:
        add_build(args.upstream.resolve(), commit, args.candidates, args.dry_run)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
