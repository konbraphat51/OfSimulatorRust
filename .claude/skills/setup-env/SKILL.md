---
name: setup-env
description: Prepares a fresh checkout of OfSimRust on any machine (Linux, macOS, Windows) - upstream clone, baseline maps, CI records, build and a first hash check. Use at the start of a session whose Cache/ is empty, or when tools fail for missing records, maps or the upstream clone.
---

# Set up the environment

Everything under `Cache/` is git-ignored and rebuilt by these steps; they are idempotent.

## Prerequisites

- Rust 1.90 or newer (CI pins 1.97.0), git, curl, tar, Python 3.11 or newer (stdlib only).
- Only for the upstream tracer (`Tools/Triage.sh --trace`, `Reference/`): Node 22+ and npm.
- Windows: run the `.sh` tools from Git Bash; Python tools work in PowerShell too (`py -3 Tools/...`); `Reference/Setup.ps1` replaces `Reference/Setup.sh`. Map extraction calls `tar`, which Windows 10+ ships.

## Steps

```bash
python3 Tools/Bootstrap.py --tier pr                    # upstream clone (blob-less), baseline worktree, CI pr records
CARGO_BUILD_JOBS=2 cargo build --profile verify -q 2>&1 | tail -3
python3 Tools/CiRecords.py run --tier pr --jobs 3       # same gate as pull request CI; expect PASSED
```

- `--tier full` fetches every manifest record (about 300; 0.5 s apart). `--tier none` skips records.
- Shared machines: `--jobs 2` to 3, `CARGO_BUILD_JOBS=2`.
- Upstream tracer for one build: `Reference/Setup.sh <commit>` (creates `Cache/Worktrees/<commit12>` with `node_modules`); remove it with `git -C Cache/OpenFrontIO worktree remove --force Cache/Worktrees/<commit12>` when done.
- More records of a build: `Tools/FetchRecords.py` (live days in `Docs/Builds.md`; never 2026-10-02).

## When something fails

- `ofsim binary not found`: build first, or set `OFSIM_BIN`.
- `needs the upstream clone to resolve maps`: pass an absolute `--upstream`, or rerun Bootstrap.
- `build <commit> ... not ported yet` or `unknown build`: the record's build is not supported; see the `sync-upstream` skill.
- Fetch failures: the API may be down or the game id expired; rerun later. A record the hold-out guard refuses must never be fetched another way.
