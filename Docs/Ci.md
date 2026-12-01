# Continuous integration and upstream releases

Japanese version: [Ci.ja.md](Ci.ja.md)

Responsibility: how pull requests are verified (static checks and record hash replay), how the record manifest works, and how new upstream OpenFront releases are found and supported.

## Overview

```mermaid
flowchart LR
  PR[Pull request] --> Checks["CI / Checks<br/>fmt, clippy, unit tests, headers"]
  PR --> Hashes["CI / Hashes (pr tier)<br/>1 record per class"]
  Label["label full-verify"] --> Full["Full verify (label)<br/>all manifest records"]
  Main[push to main / nightly / manual] --> FullMain["CI / Hashes (full tier)"]
  Watch["Upstream watch (daily)"] --> Issue["Issue: Upstream builds to support"]
  Issue --> Skill["sync-upstream skill"] --> PR
```

| Workflow | Trigger | What fails it |
| --- | --- | --- |
| `CI` (`.github/workflows/Ci.yml`) | every pull request; push to `main`; nightly 19:23 UTC; manual | fmt, clippy (`-D warnings`), `cargo test --lib --bins`, SPDX headers, Python syntax; any manifest record that does not reproduce every recorded hash; a ported class without a `pr` record |
| `Full verify (label)` (`FullVerifyLabel.yml`) | pull request labelled `full-verify` | the same hash gate over the `full` tier |
| `Upstream watch` (`UpstreamWatch.yml`) | daily 20:41 UTC; manual | nothing (it opens or refreshes the issue "Upstream builds to support") |

`HashVerify.yml` is the shared hash job. It restores `Cache/Records` from the Actions cache, runs `Tools/Bootstrap.py --tier <tier> --sparse` (blob-less upstream clone, baseline maps of the manifest's maps only, missing records fetched by id), builds `ofsim` with the `verify` profile (release float semantics, no LTO) and runs `Tools/CiRecords.py run`. The step summary lists failing records with their first mismatching tick; the NDJSON is uploaded as artifact `verify-<tier>`.

The Rust toolchain is pinned in the workflows (`RUST_TOOLCHAIN`), so a new stable clippy lint cannot turn unrelated pull requests red. Raise it in one pull request of its own.

## Merge protection

Make the gate binding in the repository settings (an owner has to do this once): Settings, Branches (or Rules), a rule for `main` that requires a pull request and the status checks `Checks` and `Hashes / Record hashes (pr)`, and requires branches to be up to date. With that rule, a pull request cannot be merged while any recorded hash differs.

## Record manifest

`Crates/Engine/tests/Golden/CiRecords.json` lists game ids, never records (records contain usernames and stay in the git-ignored `Cache/`). Each entry:

| Field | Meaning |
| --- | --- |
| `id`, `commit12`, `class` | game id, build and class (class must still match `BuildClasses.toml`) |
| `hashes` | recorded state hashes; the gate requires status `ok` with exactly this many checked |
| `turns`, `mapKey`, `type`, `mode` | size and content, used for budgeting and the sparse map checkout |
| `tier` | `pr` (one per class, about 8,000 turns, runs on every pull request) or `full` (the rest) |

`uncovered` maps a ported class to the reason it has no `pr` record (records without hashes, or short-lived beta builds whose games the sampler did not find). `unusable` lists game ids that the upstream engine itself cannot replay (for example Public games of v0.33.0, which upstream mismatches at tick 10); `add` and `suggest` skip them.

At the start (2026-12-01) the manifest holds 203 records: 74 `pr` records (one per class, about 650,000 turns, 3 minutes of replay on 4 local cores) and 129 `full` records (about 2.2 million turns in total), with 16 classes under `uncovered`.

```bash
python3 Tools/CiRecords.py coverage                     # pr and total records per ported class
python3 Tools/CiRecords.py run --tier pr --jobs 3       # the pull request gate, locally
python3 Tools/CiRecords.py suggest --class C091         # local candidate records
python3 Tools/CiRecords.py add <record.json.gz>...      # verified first; first record of a class becomes pr
python3 Tools/CiRecords.py check verify-pr.ndjson       # gate an existing batch output
```

Records are fetched by id 0.5 s apart; a record whose game starts on the hold-out day 2026-10-02 is refused and never stored.

## Supporting a new upstream release

The `sync-upstream` skill (`.claude/skills/sync-upstream/SKILL.md`) runs these steps in Claude Code; they also work by hand on any machine:

1. `python3 Tools/Bootstrap.py --tier pr --refresh`: fresh or refreshed cache (see the `setup-env` skill; Windows: Python tools run natively, `.sh` tools in Git Bash).
2. `python3 Tools/DiscoverBuilds.py --days 7`: builds used by public games but unknown to `BuildClasses.toml`, and newer release tags.
3. `python3 Tools/AddBuild.py <tag>...` (oldest first): a build with the code hash of an existing class joins it; otherwise a new class `Cnnn` is appended with the nearest class as parent and its change list (files, functions, upstream PRs, risk).
4. `python3 Tools/FetchClassRecords.py Cnnn --count 5`: records from the build's live days (Public first, Singleplayer as fallback).
5. Port new classes (CLAUDE.md "Porting a class", or the `port-class` skill), verify with `Tools/VerifyClass.sh`.
6. `python3 Tools/CiRecords.py add ...` for each new class and build, update the docs, open a pull request with label `full-verify`. Merge when `CI` and `Full verify (label)` are green.

`Tools/BuildPlanGen.py` can still regenerate the whole class table, but it needs the full record index (`Cache/Records/Index.csv`) of the original survey; `AddBuild.py` needs only the upstream clone.

## Limits

- The gate proves the manifest records, not every record of every build. Classes with few or short records (see `Docs/Plan.md`) stay weakly verified; add records when they turn up.
- Public game records may disappear from the API. A `missing` record is replaced by another of its class.
- GitHub disables scheduled workflows after 60 days without repository activity; re-enable them in the Actions tab.
