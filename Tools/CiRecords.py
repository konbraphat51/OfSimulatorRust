#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""CI hash gate: the committed manifest of game ids per class, and a verify run that must reproduce every hash.

The manifest (Crates/Engine/tests/Golden/CiRecords.json) lists game ids, never records: records stay in the
git-ignored Cache/Records and are fetched by id. Each entry pins the number of recorded hashes, and the gate
passes only when every selected record ends `ok` with exactly that many hashes checked, and every ported class
has a `pr` record (or an `uncovered` reason). `unusable` lists game ids that upstream itself cannot replay.

Subcommands:
  fetch    [--tier pr|full] [--class C..]       download missing manifest records
  run      [--tier pr|full] [--class C..] [--jobs N] [--ndjson FILE]   verify and gate (exit 1 on failure)
  check    NDJSON.. [--tier pr|full] [--class C..]   gate an existing `ofsim batch --verify-only` output
  add      RECORD.. [--tier pr|full] [--no-verify]   add local records (verified first) to the manifest
  suggest  [--class C..] [--per-class N]       candidate local records for classes with few manifest entries
  coverage                                     ported classes and their manifest record counts

Tiers: `pr` runs on every pull request; `full` (nightly, pushes to main, label `full-verify`) adds the rest.
Env: OFSIM_BIN, OFSIM_CACHE, OFSIM_MAPS, OFSIM_UPSTREAM (defaults as in Tools/VerifyClass.sh).
"""

import argparse
import json
import os
import tomllib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "Crates/Engine/tests/Golden/CiRecords.json"
CLASSES_TOML = ROOT / "Crates/Engine/src/Builds/BuildClasses.toml"
EDGES = ROOT / "Crates/Engine/src/Builds/Edges"
BASELINE = "4e837520e886"
TIERS = ("pr", "full")

Entry = dict[str, Any]


def cache_dir() -> Path:
    """Cache/ of the main checkout (OFSIM_CACHE overrides; a worktree under Cache/Wt/<name> shares it)."""
    if os.environ.get("OFSIM_CACHE"):
        return Path(os.environ["OFSIM_CACHE"])
    if ROOT.parent.name == "Wt":
        return ROOT.parent.parent
    return ROOT / "Cache"


def ofsim_bin() -> Path:
    """The ofsim binary: OFSIM_BIN, else target/verify, else target/release."""
    if os.environ.get("OFSIM_BIN"):
        return Path(os.environ["OFSIM_BIN"])
    suffix = ".exe" if os.name == "nt" else ""
    for profile in ("verify", "release"):
        candidate = ROOT / "target" / profile / f"ofsim{suffix}"
        if candidate.exists():
            return candidate
    raise SystemExit("ofsim binary not found: cargo build --release (or set OFSIM_BIN)")


def load_document() -> dict[str, Any]:
    """The whole manifest document."""
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


def load_manifest() -> list[Entry]:
    """Manifest entries in file order."""
    return list(load_document()["records"])


def save_document(document: dict[str, Any]) -> None:
    """Writes the manifest sorted by class, tier and id (stable diffs)."""
    document["records"].sort(key=lambda e: (e["class"], TIERS.index(e["tier"]), e["id"]))
    MANIFEST.write_text(json.dumps(document, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


def class_table() -> tuple[dict[str, str], dict[str, str]]:
    """(commit12 -> class, class -> parent) from BuildClasses.toml."""
    table = tomllib.loads(CLASSES_TOML.read_text(encoding="utf-8"))
    parents = {cls: str(body.get("parent", "")) for cls, body in table["class"].items()}
    return dict(table["builds"]), parents


def ported_classes() -> list[str]:
    """Classes whose edge file and all ancestors' edge files exist (mirrors Rules::for_class)."""
    _, parents = class_table()
    ported = []
    for cls in sorted(parents):
        chain, node = [cls], cls
        while parents.get(node):
            node = parents[node]
            chain.append(node)
        if chain[-1] == "C000" and all((EDGES / f"{c}.toml").exists() for c in chain):
            ported.append(cls)
    return ported


def select(entries: list[Entry], tier: str, classes: list[str] | None = None) -> list[Entry]:
    """Entries of a tier (`full` includes `pr`), optionally restricted to classes."""
    wanted = {"pr"} if tier == "pr" else set(TIERS)
    return [e for e in entries if e["tier"] in wanted and (not classes or e["class"] in classes)]


def record_path(records: Path, entry: Entry) -> Path:
    """Local path of a manifest record."""
    return records / entry["commit12"] / f"{entry['id']}.json.gz"


def fetch(entries: list[Entry], records: Path) -> int:
    """Downloads missing records by id (0.5 s apart, hold-out guarded); returns the failure count."""
    sys.path.insert(0, str(ROOT / "Tools"))
    import FetchRecords

    missing = [e for e in entries if not record_path(records, e).exists()]
    if not missing:
        return 0
    print(f"fetching {len(missing)} records", flush=True)
    fetcher = FetchRecords.Fetcher(FetchRecords.http_get, FetchRecords.DEFAULT_EXCLUDE_DAYS)
    failed = 0
    for entry in missing:
        try:
            path = FetchRecords.fetch_into(fetcher, entry["id"], records)
            if path.parent.name != entry["commit12"]:
                raise ValueError(f"commit {path.parent.name} differs from manifest {entry['commit12']}")
        except (PermissionError, subprocess.CalledProcessError, ValueError, KeyError) as error:
            print(f"failed {entry['id']}: {error}", file=sys.stderr, flush=True)
            failed += 1
    return failed


def stage(entries: list[Entry], records: Path, target: Path) -> None:
    """Links (or copies, where links are not allowed) the selected records into one directory for ofsim batch."""
    target.mkdir(parents=True, exist_ok=True)
    for entry in entries:
        source = record_path(records, entry)
        if not source.exists():
            continue
        link = target / source.name
        try:
            link.symlink_to(source.resolve())
        except OSError:
            shutil.copyfile(source, link)


def read_ndjson(files: list[Path]) -> dict[str, dict[str, Any]]:
    """record id -> batch result line."""
    results: dict[str, dict[str, Any]] = {}
    for file in files:
        for line in file.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if line:
                row = json.loads(line)
                results[row["record"]] = row
    return results


def gate(entries: list[Entry], results: dict[str, dict[str, Any]], require_coverage: bool) -> tuple[bool, list[str]]:
    """Compares results with the manifest; returns (passed, Markdown report lines)."""
    builds, _ = class_table()
    document = load_document()
    uncovered = document.get("uncovered", {})
    failures, rows = [], []
    passed_records = 0
    ticks = seconds = 0.0
    for entry in entries:
        row = results.get(entry["id"])
        cls = builds.get(entry["commit12"], "?")
        if row is None:
            failures.append(f"| {cls} | `{entry['id']}` | missing | record not fetched or not run |")
            continue
        ticks += row.get("ticks", 0)
        seconds += row.get("seconds", 0.0)
        checked = row.get("hashesChecked", 0)
        rows.append(cls)
        if row["status"] != "ok" or checked != entry["hashes"]:
            where = row.get("error") or (f"first mismatch at tick {row['firstMismatchTick']}" if "firstMismatchTick" in row else "")
            failures.append(f"| {cls} | `{entry['id']}` | {row['status']} | {checked}/{entry['hashes']} hashes{'; ' + where if where else ''} |")
            continue
        passed_records += 1
    gaps = []
    if require_coverage:
        covered = {e["class"] for e in load_manifest() if e["tier"] == "pr"}
        gaps = [c for c in ported_classes() if c not in covered and c not in uncovered]
        stale = [e["id"] for e in entries if builds.get(e["commit12"]) != e["class"]]
        if stale:
            failures.append(f"| - | {', '.join(stale)} | class changed | rerun `Tools/CiRecords.py add` for these records |")
    passed = not failures and not gaps
    report = [
        "## Record hash verification",
        "",
        f"{'PASSED' if passed else 'FAILED'}: {passed_records} of {len(entries)} records reproduce every hash "
        f"({len(set(rows))} classes, {int(ticks):,} ticks in {seconds:,.0f} CPU s).",
    ]
    if failures:
        report += ["", "| class | record | status | detail |", "| --- | --- | --- | --- |", *failures]
    if gaps:
        report += ["", f"Ported classes without a `pr` manifest record: {', '.join(gaps)}. Add records with `Tools/CiRecords.py add` or give a reason under `uncovered`."]
    return passed, report


def emit(report: list[str]) -> None:
    """Prints the report and appends it to the GitHub step summary when present."""
    text = "\n".join(report) + "\n"
    print(text)
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as fh:
            fh.write(text)


def batch(staged: Path, out_ndjson: Path, jobs: int) -> None:
    """Runs `ofsim batch --verify-only` over a staged directory."""
    cache = cache_dir()
    maps = Path(os.environ.get("OFSIM_MAPS", cache / "Worktrees" / BASELINE / "resources" / "maps"))
    upstream = Path(os.environ.get("OFSIM_UPSTREAM", cache / "OpenFrontIO")).resolve()
    with out_ndjson.open("w", encoding="utf-8") as out:
        subprocess.run(
            [str(ofsim_bin()), "batch", "--records", str(staged), "--maps", str(maps), "--upstream", str(upstream),
             "--out", str(staged.parent / "work"), "--verify-only", "--jobs", str(jobs)],
            stdout=out, check=False,
        )


def command_run(args: argparse.Namespace) -> int:
    entries = select(load_manifest(), args.tier, args.cls)
    records = cache_dir() / "Records"
    if fetch(entries, records):
        print("some records could not be fetched; they are reported as missing", file=sys.stderr)
    with tempfile.TemporaryDirectory(prefix="cirecords.") as tmp:
        staged = Path(tmp) / "records"
        stage(entries, records, staged)
        ndjson = args.ndjson or Path(tmp) / "batch.ndjson"
        batch(staged, ndjson, args.jobs)
        passed, report = gate(entries, read_ndjson([ndjson]), require_coverage=not args.cls)
    emit(report)
    return 0 if passed else 1


def command_check(args: argparse.Namespace) -> int:
    entries = select(load_manifest(), args.tier, args.cls)
    passed, report = gate(entries, read_ndjson(args.ndjson), require_coverage=not args.cls)
    emit(report)
    return 0 if passed else 1


def command_fetch(args: argparse.Namespace) -> int:
    return 1 if fetch(select(load_manifest(), args.tier, args.cls), cache_dir() / "Records") else 0


def record_info(paths: list[Path]) -> list[dict[str, Any]]:
    """`ofsim info` lines of local records."""
    out = subprocess.run([str(ofsim_bin()), "info", *map(str, paths)], capture_output=True, text=True, check=False)
    return [json.loads(line) for line in out.stdout.splitlines() if line.strip()]


def command_add(args: argparse.Namespace) -> int:
    document = load_document()
    by_id = {e["id"]: e for e in document["records"]}
    infos = record_info(args.records)
    added = 0
    with tempfile.TemporaryDirectory(prefix="cirecords.") as tmp:
        verdicts: dict[str, dict[str, Any]] = {}
        if not args.no_verify:
            staged = Path(tmp) / "records"
            staged.mkdir()
            for path in args.records:
                shutil.copyfile(path, staged / Path(path).name)
            batch(staged, Path(tmp) / "add.ndjson", args.jobs)
            verdicts = read_ndjson([Path(tmp) / "add.ndjson"])
        unusable = document.get("unusable", {})
        for info in infos:
            if info.get("record") in unusable:
                print(f"skip {info['record']}: listed as unusable ({unusable[info['record']]})")
                continue
            if "error" in info:
                print(f"skip {info.get('path')}: {info['error']}")
                continue
            if not info["class"] or info["hashes"] == 0:
                print(f"skip {info['record']}: unknown class or no recorded hashes")
                continue
            row = verdicts.get(info["record"])
            if row is not None and (row["status"] != "ok" or row.get("hashesChecked") != info["hashes"]):
                print(f"skip {info['record']}: {row['status']} ({row.get('hashesChecked')}/{info['hashes']} hashes)")
                continue
            tier = args.tier or ("full" if any(e["class"] == info["class"] and e["tier"] == "pr" for e in by_id.values()) else "pr")
            by_id[info["record"]] = {
                "id": info["record"], "class": info["class"], "commit12": info["commit12"], "mapKey": info["mapKey"],
                "type": info["type"], "mode": info["mode"], "turns": info["turns"], "hashes": info["hashes"], "tier": tier,
            }
            added += 1
            print(f"added {info['record']} ({info['class']}, {tier}, {info['hashes']} hashes)")
    document["records"] = list(by_id.values())
    save_document(document)
    return 0 if added else 1


def command_suggest(args: argparse.Namespace) -> int:
    entries = load_manifest()
    have: dict[str, int] = {}
    for e in entries:
        have[e["class"]] = have.get(e["class"], 0) + 1
    builds, _ = class_table()
    records = cache_dir() / "Records"
    classes = args.cls or [c for c in ported_classes() if have.get(c, 0) < args.per_class]
    known = {e["id"] for e in entries} | set(load_document().get("unusable", {}))
    for cls in classes:
        paths = [p for b, c in builds.items() if c == cls for p in sorted((records / b).glob("*.json.gz")) if p.name.split(".")[0] not in known]
        infos = [i for i in record_info(paths) if "error" not in i and i["hashes"] > 0] if paths else []
        # Prefer Public games of moderate length: long enough to exercise the class, short enough for CI.
        infos.sort(key=lambda i: (i["type"] != "Public", abs(i["turns"] - args.target_turns)))
        picks = infos[: max(args.per_class - have.get(cls, 0), 0)]
        print(f"{cls}: have {have.get(cls, 0)}; " + (" ".join(f"{records / i['commit12'] / (i['record'] + '.json.gz')}" for i in picks) or "no local candidates"))
    return 0


def command_coverage(_: argparse.Namespace) -> int:
    entries = load_manifest()
    uncovered = load_document().get("uncovered", {})
    for cls in ported_classes():
        pr = sum(1 for e in entries if e["class"] == cls and e["tier"] == "pr")
        full = sum(1 for e in entries if e["class"] == cls)
        note = f"  ({uncovered[cls]})" if cls in uncovered else ""
        print(f"{cls}: pr={pr} all={full}{note}")
    print(f"total: {len(entries)} records, {sum(e['turns'] for e in entries):,} turns")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("fetch", "run", "check"):
        p = sub.add_parser(name)
        p.add_argument("--tier", choices=TIERS, default="pr")
        p.add_argument("--class", dest="cls", action="append", help="restrict to a class; repeatable")
        if name == "run":
            p.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
            p.add_argument("--ndjson", type=Path, help="keep the batch output here")
        if name == "check":
            p.add_argument("ndjson", type=Path, nargs="+")
    p = sub.add_parser("add")
    p.add_argument("records", type=Path, nargs="+")
    p.add_argument("--tier", choices=TIERS, help="default: pr for the first record of a class, else full")
    p.add_argument("--no-verify", action="store_true", help="skip the verify run (only for records verified just before)")
    p.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    p = sub.add_parser("suggest")
    p.add_argument("--class", dest="cls", action="append")
    p.add_argument("--per-class", type=int, default=2)
    p.add_argument("--target-turns", type=int, default=12000, help="preferred record length in turns")
    sub.add_parser("coverage")
    args = parser.parse_args(argv)
    handlers = {"fetch": command_fetch, "run": command_run, "check": command_check, "add": command_add,
                "suggest": command_suggest, "coverage": command_coverage}
    return handlers[args.command](args)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
