# 公開中の 12 面を再生する

リポジトリのルートで実行する。

```sh
cargo build --release
python3 examples/headless/published-stages/verify.py
```

メモリの少ないマシンでは、上のビルドを次のコマンドに置き換えられる。
製品設定の fat LTO をこのビルドだけ無効にする。

```sh
CARGO_BUILD_JOBS=4 CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release
```

既定の実行ファイルは `target/release/keystone-cc`。別の実行ファイルを使う場合は
`--binary PATH` を付ける。検証時に `assets/stages/<id>.ron` を読み込む。

各 JSON は製品の `stage` を指定し、同じ石のプログラムと記録済みのキー操作で
seed 1〜5 を `--headless-verify` する。表の各セルは 0 始まりのゴールフレーム、
未クリアなら終了理由。全 60 件クリアでのみ終了コード 0 を返す。
`dig-01` の採掘を seed 1〜100 で再検証するには、`dig-01.json` を `target/` にコピーし、
`seed_count` だけを 100 に変更して次を実行する。レポートの `cleared` が 100 であることを確認する。

```sh
target/release/keystone-cc --headless-verify target/dig-01-100.json --jobs 4 --report target/dig-01-100-report.json
```

詳細は `target/published-<id>.json` と
[面ごとのコード・操作・検証記録](../../../docs/published-stage-solutions.md) を参照。
