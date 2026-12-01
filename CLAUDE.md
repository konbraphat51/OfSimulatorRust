# CLAUDE.md v1.3.

Check the newest version in [Gist](https://gist.github.com/konbraphat51/af909a374c59d306c2d2b3fd7788507e) every Monday (Last checked: 2026/12/01). If newer, replace `## User Requests` with the newest document and update the version number, and be careful not to erace `## Claude Notes`. Even if not newer, update the "Last checked" date in this line so that you don't have to make a duplicated fetch. If you noticed it is not updated since last Monday, update.

## User Requests

- Write SOLID, readable, and maintainable code
- Put system documents in `/Docs/`, research notes (if user ordered you to research) in `/ResearchNotes/`
- Write comments in English
  - Comments should be concise. Should be only single line per topic.
    - There is NO need to leave comments for each code update.
      - ex: "This code is left because of..."
      - ex: "This code is deleted because of..."
    - Be aware if the code readers would prefer to read your comments, or it is just noise for them.
  - Write comments for the responsibility of the file itself at the top
  - Write comments for each public class/method/variable
    - If Python, write in docstring format
    - If C#, write in XML format
    - If TypeScript, write in TSDoc format

```python:sample.py
def transcribe(
    self,
    all_pages: list[Image],
    blocker_result: BlockerResult,
) -> TranscriptionResult:
    """Transcribes every TEXT block of blocker_result, cropped from all_pages.

    Args:
        all_pages: Every page image, indexed by Block.page_number.
        blocker_result: The blocks detected by a Blocker, to be transcribed.
    """
    transcriptions: list[TranscriptionBlock] = []

    # for each block...
    for block in blocker_result.blocks:
        # ...OCR the block

        # if the block is not text...
        if block.block_type != BlockType.TEXT:
            # ...skip
            continue

        # image extraction
        block_image = self._extract_block_image(all_pages[block.page_number], block)

        # transcribe the block image
        text = self._ocr_block_image(block_image)
        transcriptions.append(TranscriptionBlock(block, text))

    return TranscriptionResult(transcriptions)
```

- Prepare English and Japanese versions for all documents for humans to read.
  - Make English version as the primary version, and Japanese version as the secondary version.
    - ex: `README.md` (English) and `README.ja.md` (Japanese)
  - Documents only for AI agents does not require Japanese version.

- For research notes (if ordered), only either language is allowed. Match with the language of the user prompt.
  - Files in `/ResearchNotes` created by Claude must start from `YYYYMMDD_` prefix.
- all in-UI text should be in English by default, but support Japanese localization.
- Everytime updated the code, check all documents and update them if necessary.
- Debug the frontend by yourself
- Make granular commits for each unit of implementation. One commit per small, self-contained unit. Do not bundle a whole subsystem into one commit. Commit each unit as soon as its checks pass.
  - Set Angular Conventional commit message prefixes.
    - For update in `/ResearchNotes/`, set prefix as `resn:`
  - You are allowed to run `git commit` without user's permission. But do not `git push` without user's permission.
    - But if you are in cloud environment (ex: Claude Code Cloud), you are always allowed to push. In this case, you must also create a PR in the GitHub repository.
- If you use Python
  - Use `uv` for package management
  - Enable strict typing
  - Add appropriate package for better code/quality
- If you use JavaScript/TypeScript
  - Use `pnpm` for package management
  - Add appropriate package for better code/quality
  - Use Vue for frontend
    - Granular components are preferred.
  - Write in Single File Component style, such as

```vue
<template>HTML</template>
<script>
export default {
  name:...
}
</script>
<style scoped></style>
```

- Write documents to understand the code architecture. Such as: class diagram, sequence diagram...
- In `/README.md`, write:
  - System Name as H1
  - Easy description of what system does
  - How to setup from `git clone`
  - How to run for second time and later
  - Important CLIs

- If API keys or other enviroment variables, read from `.env`
  - git ignore `.env`
  - create `.env.example`

- Regarding your response in chat session, be aware with the language the user used as prompt. If the user prompted you in Japanese, make your final chat response in Japanese. If English, English.

- Formatter:
  - Do not set line legth limit.
  - Use below:
    - Prettier for all available languages (Especially for JavaScript/TypeScript, HTML, JSON, YAML, MD)
      - indent: 2 spaces
    - Black for Python
    - Csharpier for C#

### Naming Conventions

#### For All Languages

- Directory Names: UpperCamelCase
- File Names: UpperCamelCase
- Class Names: Must be Noun. Must be postpositive (ex: `AppleGreen`, not `GreenApple`)
- Function Names: Must be verb. Start from verb (ex: `EatApple()`, not `AppleEater()`)
- Variable Names: Basically noun, but follow general conventions (ex: `is` for booleans). Make it postpositive when noun.

#### For Python

- Class Names: UpperCamelCase
- Function Names: snake*case. Privates starts from `*`
- Variable Names: snake*case. Privates starts from `*`

#### For C#

- Class Names: UpperCamelCase
- Function Names: UpperCamelCase
- Variable Names: lowerCamelCase
- Property Names: lowerCamelCase
- Enum Names: UpperCamelCase

#### For Rust

- File Name: snake_case

## Claude Notes

=Claude can freely edit below this line. Use this area to share project knowledge throught different chat sessions. Capture conventions, structure, commands, and gotchas so that agents joining later stay consistent with existing decisions.=

### Project

OfSimRust: hash-exact Rust replay of the OpenFront engine (upstream `openfrontio/OpenFrontIO`, `src/core`), AGPL-3.0-only. Correct means every state hash in a game record matches. Baseline build v0.34.22 (`4e837520e886`); other builds are selected by the record's `gitCommit` through `Crates/Engine/src/Builds/`.

### How this project applies the User Requests

- Naming: existing UpperCamelCase directory and file names stay, Rust included (the whole code base and `Docs/Architecture.md` use them); the "For Rust: snake_case file names" rule is not applied until the user decides on a rename.
- Python tools (`Tools/*.py`) are stdlib-only scripts run with `python3` (3.11+), so there is no uv project; new scripts carry full type hints.
- Formatting: `cargo fmt` (rustfmt) for Rust; no line length limit is configured.
- Pushing: sub-agents (class-porter and friends) never push. The main session pushes only its designated branch and, in a cloud session, opens a pull request; the CI hash gate must pass before anyone merges.
- Documents: user-facing files in `Docs/` and the README have a `.ja.md` twin; agent-only files (this file, `.claude/`) are English only.

### Read when needed

- `Docs/Architecture.md`: binding porting rules (JS number semantics, iteration order, PRNG).
- `Docs/Plan.md`, section "P6 status by class": what each class changed and how well it is verified.
- `Docs/BuildPlan.md`: class rows (builds, parent, changed files, PRs, risk).
- `Docs/Tools.md`: the helper tools below. `Docs/Ci.md`: CI, the record manifest and the upstream watch.
- `.claude/Handoff.md`: state of the remaining classes and lessons from earlier sessions.

### Skills

- `setup-env`: fresh checkout to a working cache and build on any OS (`Tools/Bootstrap.py`).
- `sync-upstream`: new upstream releases end to end (discover, classify, records, port, CI manifest, PR).
- `port-class`: parallel porting of classes with class-porter agents.
- `ci-triage`: a red `CI / Hashes` or `CI / Checks` run.

### Commands

- Fresh environment: `python3 Tools/Bootstrap.py --tier pr` (upstream clone, baseline maps, CI records; idempotent).
- Checks before each commit: `cargo fmt --all && cargo clippy --all-targets -q -- -D warnings && cargo test --lib --bins -q && Tools/CheckHeaders.sh`. The full `cargo test` adds `VerifyRecordsTest` (about 17 min in debug); use release `ofsim batch` for records instead.
- Build for porting and verification: `CARGO_BUILD_JOBS=2 cargo build --profile verify -q` (incremental, about 12 s after an edit; `--release` is for distribution). Read build output with `tail`, never `head` (a pipe closing early can hide failures).
- CI hash gate locally: `python3 Tools/CiRecords.py run --tier pr|full` (exactly what pull requests and the nightly run do).
- New upstream builds: `Tools/DiscoverBuilds.py` (unknown builds in public games, newer tags), `Tools/AddBuild.py <tag>` (classify into `BuildClasses.toml`).
- Record metadata: `target/release/ofsim info <record>...` (class, ported, map key, turns, hashes).
- Upstream diff of a class: `Tools/ClassDigest.py C064` (`--files-only` first).
- Verify a class: `Tools/VerifyClass.sh C064` (summary of every record; rebuild first). Fast regression over all ported classes: `Tools/QuickRegression.sh`.
- First divergence of a record: `Tools/Triage.sh <record> [--trace] [--bisect-flags]`.
- Summarise batch output: `Tools/BatchSummary.py <ndjson>`.
- Throughput: `Tools/Bench.py` (fixed records of seven eras, ticks/s and peak RSS); compare changes by callgrind instruction counts (`Docs/Performance.md`). Optimisations must keep iteration order and float operation order; never swap a hasher on a map that is iterated.

### CI

- `.github/workflows/Ci.yml`: `Checks` (fmt, clippy, unit tests, headers, Python compile) and `Hashes` (`HashVerify.yml`) on every pull request (`pr` tier) and on main, nightly and manual runs (`full` tier). Label `full-verify` runs the full tier on a pull request.
- The manifest `Crates/Engine/tests/Golden/CiRecords.json` holds game ids and recorded hash counts, never records. Every ported class needs a `pr` record or an `uncovered` reason, or the gate fails.
- `.github/workflows/UpstreamWatch.yml` samples public games daily and keeps the issue "Upstream builds to support" current.

### Porting a class

1. Read `Tools/ClassDigest.py <class>`; open only the upstream files and Rust ports it lists.
2. One `Change` variant per upstream behaviour change in `Builds/Rules.rs`, named after the upstream PR (`WaterHpaSharedFinder4979`); `game.has(X)` is true for the newer behaviour. Branch exactly where upstream diverged.
3. Large rewrites become side-by-side variant modules (`PlayerExecutionV36.rs`, `FakeHumanExecutionV28.rs`; naming rule in `Docs/Architecture.md`, "Variant module naming": `<Name>V<NN>.rs` with the minor version of the variant's build nearest the baseline, `Legacy<NN>/` for whole subsystems), not many flags threaded through one function.
4. Add the class edge as `Builds/Edges/<class>.toml`, run `Tools/VerifyClass.sh`, then `Tools/Triage.sh` on the first failing record.
5. Run `Tools/QuickRegression.sh`, add CI records (`Tools/CiRecords.py add`), and update `Docs/Plan.md`/`.ja.md`, `Docs/BuildStatus.json` and long records in `Crates/Engine/tests/Golden/VerifyMinimums.json`.

### Rules

- Never fetch games from 2026-10-02 UTC (hold-out of the parent research project). Never commit records, traces or map files; they live in git-ignored `Cache/`. Game ids (manifests, golden counts) may be committed.
- Space API requests at least 0.5 s apart (`Tools/FetchRecords.py` does).
- File header: line 1 `// SPDX-License-Identifier: AGPL-3.0-only`; line 2 `//! Port of src/core/<path>.ts: <responsibility>.` (or `//! <responsibility>`); line 3 for ports `//! Upstream: OpenFrontIO (© OpenFront and Contributors), translated to Rust.` UpperCamelCase file names, `///` on public items, short English comments.
- Small commits with Angular prefixes.
- Upstream worktrees: `Reference/Setup.sh <commit>` (shared `node_modules` pool); remove them when done.
- Shared machine: at most 2 to 3 agents, one extra upstream worktree each, delete traces after use, never `pkill -f` broad patterns.
- `BuildClasses.toml`: `Tools/BuildPlanGen.py` regenerates it from the full record index (`Cache/Records/Index.csv`, not reproducible elsewhere); `Tools/AddBuild.py` appends single builds and is the normal path.
