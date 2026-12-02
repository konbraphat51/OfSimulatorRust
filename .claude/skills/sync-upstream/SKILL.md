---
name: sync-upstream
description: Supports new OpenFront upstream releases end to end - finds unknown builds, classifies them into BuildClasses.toml, fetches records, ports new classes, extends the CI record manifest and opens a pull request whose hash gate proves it. Use when asked to follow upstream, support a new OpenFront version, or act on the "Upstream builds to support" issue.
---

# Sync with upstream releases

Goal: every build that public games use replays with all recorded hashes matching, proven by the CI hash gate on a pull request. Works in any fresh environment; nothing depends on a previous session's `Cache/`.

## 0. Environment

Run the `setup-env` skill first unless `Cache/OpenFrontIO`, `Cache/Worktrees/4e837520e886` and a built `ofsim` exist. Refresh upstream: `python3 Tools/Bootstrap.py --tier none --refresh`.

## 1. Find what is new

```bash
python3 Tools/DiscoverBuilds.py --days 7
```

- Lists builds seen in sampled public games (shortest Public game of 06:00 and 18:00 UTC windows) that `BuildClasses.toml` lacks, and upstream release tags newer than every known build.
- Also read the open GitHub issue "Upstream builds to support" (written daily by `.github/workflows/UpstreamWatch.yml`).
- Released but unplayed tags matter too (Singleplayer records carry client builds); support them unless the user limits the scope.

## 2. Classify

```bash
python3 Tools/AddBuild.py --dry-run v0.36.3 v0.36.4      # decision only
python3 Tools/AddBuild.py v0.36.3 v0.36.4 ...            # oldest first, so a new class can be the parent of the next
```

- Same simulation code hash as an existing class: the build joins it. No porting; go to step 3 and verify.
- New hash: a new class `Cnnn` with the nearest class as parent and a change list (files, functions, PRs, risk). It stays unported until `Edges/Cnnn.toml` exists.
- Check the chosen parent: a child of the newest class is normal. A parent far back in history means a revert or a release branch; read `Tools/ClassDigest.py Cnnn --files-only` before accepting it.
- Add a row per build to `Docs/Builds.md` and `Docs/Builds.ja.md` (tag, first/last day seen, records, PRNG, DetMath).

## 3. Records

- Live days come from step 1 (or `git log -1 --format=%cI <tag>` for the release date). Fetch at least 5 long Public games per build where they exist:
  ```bash
  python3 Tools/FetchRecords.py --start 2026-11-27T06:00:00Z --end 2026-11-27T09:00:00Z --type Public --commit 5004a6420d1b --max 5
  ```
- Never fetch 2026-10-02 (hold-out; the tool refuses it). Keep the 0.5 s spacing. Never commit records.
- `target/release/ofsim info <record>` prints class, port status, map key, turns and recorded hash count.

## 4. Port new classes

- One class, low or medium risk: port it yourself following "Porting a class" in `CLAUDE.md` (Change flag per upstream PR, `Edges/Cnnn.toml`, variant modules for rewrites).
- Several classes or high risk: use the `port-class` skill (class-porter agents, one worktree each).
- Verify: `Tools/VerifyClass.sh Cnnn`, then `Tools/Triage.sh <record> --bisect-flags` / `--trace` on the first failure. A record that fails identically in the upstream engine (TraceDumper exit 2) is unusable, not a failure.
- Regression: `Tools/QuickRegression.sh`.

## 5. Extend the CI manifest

```bash
python3 Tools/CiRecords.py suggest --class Cnnn          # local candidates (Public, moderate length)
python3 Tools/CiRecords.py add <record> <record>         # verifies first; the first record of a class becomes tier pr
python3 Tools/CiRecords.py coverage                      # no ported class may show pr=0 without an `uncovered` reason
python3 Tools/CiRecords.py run --tier full --jobs 3      # what CI runs nightly; pr tier on every pull request
```

- Builds that joined an existing class also get one `full` record each, so CI covers the new build commit itself.
- A class whose records carry no hashes goes under `uncovered` in `CiRecords.json` with the reason.

## 6. Documents and checks

- Update `Docs/Plan.md`/`.ja.md` (status by class), `Docs/BuildStatus.json`, `Docs/BuildPlan.md`/`.ja.md` rows of new classes, `Crates/Engine/tests/Golden/VerifyMinimums.json` (long records), README status line if coverage changed, `.claude/Handoff.md`.
- Checks before each commit: `cargo fmt --all && cargo clippy --all-targets -q -- -D warnings && cargo test --lib --bins -q && Tools/CheckHeaders.sh`.
- Small Angular commits: `feat(builds): classify v0.36.3 to v0.36.9`, `feat(engine): port C091 (...)`, `test(ci): records for C091`.

## 7. Pull request

- Push the session's branch and open a pull request (template in `.github/pull_request_template.md`); add the label `full-verify` for porting PRs.
- The PR is done when `CI / Checks` and `CI / Hashes` are green. Never merge it yourself; report per-class pass counts, unusable records and open items to the user in their language.
