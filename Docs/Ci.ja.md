# 継続的インテグレーションと上流リリースへの追従

英語版: [Ci.md](Ci.md)

このファイルの責務: プルリクエストの検証方法 (静的チェックと記録ハッシュの再生)、記録マニフェストの仕組み、OpenFront 上流の新リリースの発見と対応手順。

## 概要

```mermaid
flowchart LR
  PR[プルリクエスト] --> Checks["CI / Checks<br/>fmt, clippy, 単体テスト, ヘッダ"]
  PR --> Hashes["CI / Hashes (pr 階層)<br/>クラスごとに1記録"]
  Label["ラベル full-verify"] --> Full["Full verify (label)<br/>マニフェスト全記録"]
  Main[main への push / 毎夜 / 手動] --> FullMain["CI / Hashes (full 階層)"]
  Watch["Upstream watch (毎日)"] --> Issue["Issue: Upstream builds to support"]
  Issue --> Skill["sync-upstream スキル"] --> PR
```

| ワークフロー | 起動条件 | 失敗する条件 |
| --- | --- | --- |
| `CI` (`.github/workflows/Ci.yml`) | 全プルリクエスト、`main` への push、毎夜 19:23 UTC、手動 | fmt、clippy (`-D warnings`)、`cargo test --lib --bins`、SPDX ヘッダ、Python 構文; 記録されたハッシュを1つでも再現できないマニフェスト記録; `pr` 記録を持たない移植済みクラス |
| `Full verify (label)` (`FullVerifyLabel.yml`) | ラベル `full-verify` 付きのプルリクエスト | `full` 階層に対する同じハッシュ判定 |
| `Upstream watch` (`UpstreamWatch.yml`) | 毎日 20:41 UTC、手動 | 失敗しない (Issue「Upstream builds to support」を作成または更新) |

`HashVerify.yml` は共通のハッシュ検証ジョブ。`Cache/Records` を Actions キャッシュから復元し、`Tools/Bootstrap.py --tier <tier> --sparse` (blob なしの上流 clone、マニフェストが使う地図だけのベースライン地図、足りない記録を ID で取得) を実行し、`verify` プロファイル (release と同じ浮動小数点の意味論、LTO なし) で `ofsim` をビルドして `Tools/CiRecords.py run` を走らせる。ステップサマリに失敗記録と最初の不一致 tick が出る。NDJSON はアーティファクト `verify-<tier>` に保存される。

Rust ツールチェーンはワークフロー内で固定 (`RUST_TOOLCHAIN`) しており、安定版 clippy の新しい lint が無関係なプルリクエストを赤くすることはない。上げるときは専用のプルリクエストで行う。

## マージ保護

判定を拘束力のあるものにするには、リポジトリ設定で一度だけ (オーナー権限で) 設定する: Settings → Branches (または Rules) で `main` 用のルールを作り、プルリクエスト必須、ステータスチェック `Checks` と `Hashes / Record hashes (pr)` を必須、ブランチの最新化を必須にする。これで記録ハッシュが1つでも異なるプルリクエストはマージできない。

## 記録マニフェスト

`Crates/Engine/tests/Golden/CiRecords.json` はゲーム ID だけを持ち、記録そのものは持たない (記録にはユーザー名が含まれるため、git 管理外の `Cache/` に置く)。各エントリ:

| フィールド | 意味 |
| --- | --- |
| `id`, `commit12`, `class` | ゲーム ID、ビルド、クラス (クラスは `BuildClasses.toml` と一致し続ける必要がある) |
| `hashes` | 記録された状態ハッシュ数。判定はステータス `ok` かつちょうどこの数の照合を要求する |
| `turns`, `mapKey`, `type`, `mode` | 規模と内容。時間見積りと地図の sparse checkout に使う |
| `tier` | `pr` (クラスごとに1件、約8,000ターン、全プルリクエストで実行) または `full` (残り) |

`uncovered` は `pr` 記録を持たない移植済みクラスとその理由 (ハッシュの無い記録しかない、またはサンプラーがゲームを見つけられなかった短命なベータビルド) の対応表。`unusable` は上流エンジン自身も再現できないゲーム ID の一覧 (例: v0.33.0 の Public ゲームは上流でも tick 10 で不一致)。`add` と `suggest` はこれらを飛ばす。

初版 (2026-12-01) のマニフェストは203記録: `pr` 74件 (クラスごとに1件、約65万ターン、ローカル4コアで再生約3分) と `full` 129件 (合計約220万ターン)。16クラスが `uncovered`。

```bash
python3 Tools/CiRecords.py coverage                     # 移植済みクラスごとの pr 記録数と総数
python3 Tools/CiRecords.py run --tier pr --jobs 3       # プルリクエストの判定をローカルで
python3 Tools/CiRecords.py suggest --class C091         # ローカルにある候補記録
python3 Tools/CiRecords.py add <record.json.gz>...      # 先に検証する。クラス最初の記録が pr になる
python3 Tools/CiRecords.py check verify-pr.ndjson       # 既存の batch 出力を判定
```

記録は ID 指定で 0.5 秒以上の間隔を空けて取得する。開始日がホールドアウト日 2026-10-02 のゲームは拒否され、保存されない。

## 上流の新リリースへの対応

Claude Code では `sync-upstream` スキル (`.claude/skills/sync-upstream/SKILL.md`) がこの手順を実行する。手作業でもどの環境でも同じ手順で行える:

1. `python3 Tools/Bootstrap.py --tier pr --refresh`: キャッシュの新規作成または更新 (`setup-env` スキル参照。Windows では Python ツールはそのまま、`.sh` ツールは Git Bash で動かす)。
2. `python3 Tools/DiscoverBuilds.py --days 7`: 公開ゲームで使われているのに `BuildClasses.toml` に無いビルドと、より新しいリリースタグを列挙。
3. `python3 Tools/AddBuild.py <tag>...` (古い順): 既存クラスとコードハッシュが同じビルドはそのクラスに入る。違えば最も近いクラスを親とする新クラス `Cnnn` を変更一覧 (ファイル、関数、上流 PR、リスク) 付きで追記する。
4. `python3 Tools/FetchClassRecords.py Cnnn --count 5`: そのビルドの稼働日から記録を取得 (Public 優先、足りなければ Singleplayer)。
5. 新クラスを移植 (CLAUDE.md の "Porting a class" または `port-class` スキル) し、`Tools/VerifyClass.sh` で検証。
6. 新クラスと新ビルドごとに `python3 Tools/CiRecords.py add ...`、ドキュメントを更新し、ラベル `full-verify` 付きでプルリクエストを作成。`CI` と `Full verify (label)` が緑ならマージする。

`Tools/BuildPlanGen.py` でクラス表全体を再生成することもできるが、元の調査の完全な記録索引 (`Cache/Records/Index.csv`) が必要になる。`AddBuild.py` は上流 clone だけで動く。

## 限界

- 判定が保証するのはマニフェストの記録であり、全ビルドの全記録ではない。記録が少ない、または短いクラス (`Docs/Plan.md` 参照) の検証は弱いままなので、見つかり次第記録を追加する。
- 公開ゲームの記録が API から消えることがある。`missing` になった記録は同じクラスの別記録に差し替える。
- GitHub はリポジトリに60日間動きが無いとスケジュール実行のワークフローを無効化する。Actions タブで再度有効にする。
