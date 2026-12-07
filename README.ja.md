# OfSimRust

OpenFront のゲームレコード用の非公式リプレイシミュレーター。

**OpenFront Inc. とは無関係であり、承認も受けていない。** © OpenFront and Contributors (移植したゲームロジック)、Rust 移植部分 © OfSimRust contributors。

English version: [README.md](README.md)

[OpenFront](https://github.com/openfrontio/OpenFrontIO) のゲームシミュレーションを Rust で再実装した、高速かつ決定的なシミュレーター。公開 OpenFront API のゲームレコードを受け取り、ゲームを tick ごとに再生して、そのゲームを実行したアップストリームのエンジンビルドと同一のゲーム状態を再現する。再現性はレコードに保存された状態ハッシュで検証される。研究やツール用途で、任意の tick の領土、兵力、ユニット、攻撃、同盟を復元できる。

状態: C080 (`v0.34.0-test-release`、1 ビルド。意図的に対象外) を除くすべてのビルドクラスを移植済み。C080 のビルドは `build <commit> (class C080) not ported yet` で失敗する。既知の制限 (C025 から C027 の Doomsday Clock、C097 の Crowd Control の効果、C058 の水上経路探索の書き換え) は [Docs/Plan.ja.md](Docs/Plan.ja.md) に、クラス別の状況は [Docs/BuildPlan.ja.md](Docs/BuildPlan.ja.md) にある。

## セットアップ

```sh
git clone https://github.com/konbraphat51/OfSimRust
cd OfSimRust
cargo build --release
```

マップファイルは同梱しない。アップストリームのリポジトリを一度 clone すると、`ofsim` が各レコードのビルドのマップファイルをそこから読む。

```sh
git clone https://github.com/openfrontio/OpenFrontIO Cache/OpenFrontIO
```

開発用には `python3 Tools/Bootstrap.py` が OS を問わずこれ以上の準備をする: blob なしのアップストリーム clone、ベースラインのマップ worktree `Cache/Worktrees/4e837520e886`、CI 用レコード ([Docs/Ci.ja.md](Docs/Ci.ja.md) 参照)。

## 2 回目以降の実行

```sh
git pull && cargo build --release                      # 更新のたびに再ビルドする (古いバイナリは偽の不一致を生む)
python3 Tools/Bootstrap.py --tier none --refresh       # アップストリームの新しいコミットとタグを取得 (新ビルドのマップ用)
```

## 使い方

```sh
# レコードを保存されたハッシュに対して検証する。--maps はベースラインビルド (v0.34.22) のマップディレクトリ。
# マップファイルが異なるビルドでは、ofsim が --upstream (既定 Cache/OpenFrontIO) から git で読み、
# Cache/Maps/<commit12>/ にキャッシュする。
cargo run --release --bin ofsim -- verify --record game.json.gz --maps <OpenFrontIO>/resources/maps

# 再生して 100 tick ごとにスナップショットを書く
cargo run --release --bin ofsim -- replay --record game.json.gz --maps <OpenFrontIO>/resources/maps --out Out/game --every 100

# 多数のレコードを並列に処理 (レコードごとに JSON 1 行、再開可能。--verify-only は何も書かない)
cargo run --release --bin ofsim -- batch --records Records/ --maps <OpenFrontIO>/resources/maps --out Out --every 100 --jobs 4

# tick ごとの NDJSON トレース (形式は Reference/README.md)
cargo run --release --bin ofsim -- trace --record game.json.gz --maps <OpenFrontIO>/resources/maps --out trace.ndjson

# レコードのビルド、クラス、移植状況、マップ、ハッシュ数 (レコードごとに JSON 1 行)
cargo run --release --bin ofsim -- info game.json.gz
```

出力ファイルとアップストリームのダンパーとの比較: [Docs/Output.ja.md](Docs/Output.ja.md)。2 つの出力は `python3 Tools/CompareReplayOutput.py <dir A> <dir B>` で比較できます。

## 開発

- チェック: `cargo fmt --all && cargo clippy --all-targets && cargo test && Tools/CheckHeaders.sh`
- プルリクエストは CI が緑のときだけマージする: 静的チェックと、記録された状態ハッシュをすべて再現しなければならないゲームレコードの再生 (同じ判定をローカルで `python3 Tools/CiRecords.py run` で実行できる)。アップストリームの新リリースは毎日検出され、`Tools/DiscoverBuilds.py` と `Tools/AddBuild.py` で対応する: [Docs/Ci.ja.md](Docs/Ci.ja.md)
- 移植用ツール: [Docs/Tools.ja.md](Docs/Tools.ja.md)
- 依存クレートのライセンス: `cargo deny check licenses` (cargo-deny が必要。設定は `deny.toml`)
- 設計と移植ルール: [Docs/Architecture.ja.md](Docs/Architecture.ja.md)
- アップストリームエンジンとの差分デバッグ (`Reference/Setup.sh`、`TraceDumper.ts`、`TraceDiff.ts`) とレコード取得 (`Tools/FetchRecords.py`): [Reference/README.ja.md](Reference/README.ja.md)

## ライセンス

AGPL-3.0-only。エンジンが AGPL-3.0 の OpenFrontIO ソースの移植であるため。アップストリームの追加条項 (Section 7) が適用される: 「© OpenFront and Contributors」の表示を保持し、本プロジェクトは非公式の移植であり、「OpenFront」を名称に使わず、承認を示唆しない。マップファイルとゲームレコードは含まない。アップストリームのマップのコピーには、そのライセンスが適用される。

[LICENSE](LICENSE)、[NOTICE](NOTICE)、[Docs/Licensing.ja.md](Docs/Licensing.ja.md) を参照。法的助言ではない。
