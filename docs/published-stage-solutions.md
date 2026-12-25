# 公開中の 12 面の解き方と検証記録

**59/60 件クリア。dig-01 の seed 1 は未解決。**
岩に重なる苔の衝突判定が採掘を妨げる。dig-01 を seed 1〜100 に広げると 26 件で掘れず、未クリアだった。
一方、F4 の接触待ちが演算上限で停止するのは headless だけの制約で、通常プレイの説明は修正不要。

## 読み方

- 対象は main `4324cc34` の製品マップ。面別の正解集はないため、調査メモ
  `e963a17:design/main-stage-intent-and-code-candidates.md`、各面の本文と F4 ヘルプをもとに選んだ検証例。
  [#110](https://github.com/Meowtaverse-Games/keystone-call-of-cats/pull/110) の `a29f5498` も説明文の比較に使った。
- [シナリオと実行方法](../examples/headless/published-stages/README.md)。
  同じ面の Rhai は全 seed 共通。石の番号は 0 始まり。操作は左右矢印と Space のみ。
  地形や水の消える時刻が異なるため、操作の目安は画面上の位置で示す。
- 表の数値は `cleared: true` になったゴールフレーム（60 更新/秒、0 始まり）。
  `blocked` は個々の命令の結果で、途中まで動いた場合も含む。座標はレポートの左下原点のセル。
  LTO 無効・codegen units 16 の release で検証した。既存 2 面の軌跡ハッシュは基準と一致。
  製品と同じ fat LTO 設定、ウィンドウでの操作、各面の記載範囲外の seed は未検証。

## ゴール到達結果

| stage | cleared | seed 1 | seed 2 | seed 3 | seed 4 | seed 5 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| move-01 | 5/5 | 997 | 875 | 875 | 997 | 993 |
| move-02 | 5/5 | 1116 | 1113 | 946 | 1117 | 1037 |
| move-03 | 5/5 | 1685 | 1680 | 1683 | 1694 | 1694 |
| move-04 | 5/5 | 1770 | 1757 | 1757 | 1757 | 1770 |
| move-05 | 5/5 | 1111 | 1111 | 1111 | 1111 | 1111 |
| move-06 | 5/5 | 2074 | 2074 | 2074 | 2074 | 2074 |
| sense-01 | 5/5 | 1872 | 1915 | 1969 | 1915 | 1872 |
| sense-02 | 5/5 | 2913 | 2914 | 2913 | 2914 | 2913 |
| dig-01 | 4/5 | max_frames（未解決として記録済み） | 1485 | 1639 | 1485 | 1485 |
| dig-02 | 5/5 | 2025 | 2155 | 1965 | 2115 | 2167 |
| dig-03 | 5/5 | 2175 | 2175 | 2175 | 2175 | 2176 |
| dig-04 | 5/5 | 946 | 946 | 946 | 946 | 946 |

## コードなしの参考探索

各面で `programs: []`、入力指定なし、seed 1〜5、`max_frames: 2400`、
`--headless-agent`（最大 8 試行/seed）を実行した。
`unsolved` は探索範囲で解が見つからなかったことだけを表す。
人の操作や別の入力でも解けないことの証明にはならない。以下の「短縮解」は実際に確認できたものに限る。

- move-01　seed 1 で 839 フレーム、seed 2 で 815 フレーム、seed 3 で 829 フレーム、seed 4 で 839 フレーム、seed 5 で 876 フレーム。

上記以外の面・seed はすべて `unsolved`。別途、**dig-04 は手で組んだ入力でコードなしでも全 5 件クリア**（後述）。
再探索するときはシナリオのコピーで `programs` を空配列にし、`inputs` と `seed_inputs` を削除して
上記のフレーム上限に合わせる。[エージェントの使い方と探索の限界](../examples/headless/AGENT.md)も参照。

## 面別のコードと操作

### move-01

Type1 × 1、`dig_limit` は石ごとに 0。本文の課題は段差と崩れた足場の通過。石のエディタは空のまま実行する。

```rhai

```

右に進み、穴の手前と段差でジャンプする。最後の一段を越えたら右端へ。

main の説明欄は「・・・」。#110 は命令不要と操作キーを明記している。コードなしが想定どおり。

### move-02

Type1 × 1、`dig_limit` は石ごとに 0。「道を塞ぐ石を下へ」に合わせて 1 回だけ動かす。

```rhai
move("down");
```

石が沈んだら右へ。狭い通路を抜け、段差や穴を跳び越える。

下向きの命令を「上に動きます」と説明していた。main では不一致、#110 で修正済み。全件で移動結果は `blocked` だが、石の中心は y=10.50 から約 9.73 まで下がり通れる。

### move-03

Type1 × 1、`dig_limit` は石ごとに 0。「右へ進む命令を続けて書く」に合わせ、右 5 回、上 2 回、右 11 回。上移動もこの面の F4 にある。

```rhai
move("right");
move("right");
move("right");
move("right");
move("right");
move("up");
move("up");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
```

開始直後に右へ進んで石に乗り、中央に立つ。途中で少し右へ寄り、対岸の上で右へ跳ぶ。その先の切れ目でも跳ぶ。

最初の右 2 回は全件で `blocked`。F4 の 2 回は書き方の例。右 9 回だけの試行では seed 1 の対岸の 2 段壁（x=16）で止まったため、途中で高さを取った。右だけで全件通れるかは未確認。

### move-04

Type1 × 1、`dig_limit` は石ごとに 0。「動かし方を組み合わせて崖を越える」ため、上 7 回で壁より高くしてから右 9 回。

```rhai
move("up");
move("up");
move("up");
move("up");
move("up");
move("up");
move("up");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
```

開始位置で石の上に落ち、壁の上まで運んでもらう。右へ降りて、短い足場の端から次の足場へ跳ぶ。

F4 の上・右・下・左は順序の例。この経路では上と右で足りる。

### move-05

Type1 × 1、`dig_limit` は石ごとに 0。離れた石に待ってもらうため `sleep(9)` の後に右 4 回。

```rhai
sleep(9);
move("right");
move("right");
move("right");
move("right");
```

右に跳びながら上の足場を越え、石の中央に落ちて待つ。動き出したら対岸手前で右へ跳び、最後の段差も跳ぶ。

F4 の 1 秒は書式例。9 秒はこの操作で全件共通に使えた値で、最短時間ではない。

### move-06

Type1 × 1、`dig_limit` は石ごとに 0。「長い移動」を右向きの `loop` にする。先に右 3 回で入口の張り出しから出て、上 4 回で途中の足場より高くする。

```rhai
move("right");
move("right");
move("right");
move("up");
move("up");
move("up");
move("up");
loop {
    move("right");
}
```

開始と同時に右へ進み、端から石に降りる。移動中に少しだけ左に戻して中央を保ち、出口の足場へ跳ぶ。

2 番目の例はコードが上、説明が右。main では不一致、#110 で修正済み。ループを使わず右 20 回を直書きしても全件 2074 フレーム。

### sense-01

Type2 × 1、`dig_limit` は石ごとに 0。「乗ったら動き出す」に合わせ、接触を合図に上昇を始める。接触前の下移動は headless で時間を進めるための追加で、床で止まる。

```rhai
loop {
    if is_touched() {
        move("up");
    } else {
        move("down");
    }
}
```

右下へ降り、段を跳んで越え、石の上に着地する。横に触れるだけでも動くので注意。右岸より高くなったら右へ跳ぶ。

移動のたびに接触を判定し、触れている間は上へ、離れた後は次の命令から下へ動く。

### sense-02

Type2 × 1、`dig_limit` は石ごとに 0。水が止まる時刻にかかわらず、接触を合図に上 13 回、右 3 回。高い壁の上に届く位置まで運ぶ。

```rhai
loop {
    if is_touched() {
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("up");
        move("right");
        move("right");
        move("right");
    }
    move("down");
}
```

右端の穴から下り、左に戻って下段へ。右の水際で待ち、水が消えたら石に跳び乗る。上昇後、石が右へ進んだら右の岩の上へ跳び、右端から降りる。

英中の本文が迷路と `is_empty` を案内する点は main では不一致、#110 で修正済み。接触前の下移動は headless 用で、一連の移動後にも下に戻る。
独立レビューでは sense-01 と同じ上移動 1 回と `else` の形で 0/5 件だったため、接触を合図に上と右へ続けて動かす。

### dig-01

Type3 × 1、`dig_limit` は石ごとに 5。埋まった石の下にある通路を開ける。F4 の下掘り 1 回をそのまま使う。

```rhai
dig("down");
```

右下へ降り、掘った所で一段跳び上がって低い天井の下を通る。水がある地形では、出口側の水が引くのを待つ。右端の段差を跳ぶ。

**seed 1 は未解決**。岩に重なった苔にレイが当たり、下掘りが `blocked` になる。seed 2〜5 は石そのものを動かさずに通れる。
同じコードと入力で seed 1〜100 を再生すると 74 件がクリアし、残る 26 件はすべて採掘に失敗した。

### dig-02

Type3 × 1、`dig_limit` は石ごとに 5。複数箇所で `dig` と `move` を組み合わせる。石の上の床を x=8、10、12 で掘り、右へ退避して上げる。

```rhai
dig("up");
move("right");
move("right");
dig("up");
move("right");
move("right");
move("right");
dig("up");
move("right");
move("right");
move("right");
move("right");
move("right");
move("up");
move("up");
```

上から右・左・右・左・右と折り返し、開いた穴に落ちる。狭い通路で段を跳び、出口手前の切れ目を端から跳ぶ。

掘れた数は seed 順に 2、2、1、1、3。少なくとも 1 箇所は開いた。下掘りと左掘りでは seed 5 が詰まり、同じ移動だけで掘らない比較では全件未到達。

### dig-03

Type3 × 2、`dig_limit` は石ごとに 5。離れた石の採掘時刻を調整する。上の石は水待ちの間に掘り始めるよう 9 秒待ち、真下の連続岩に対して採掘と移動を 3 組試す。下の石は右 15 回、上 5 回で着地点を作る。

上の石（`stone_index: 0`）

```rhai
sleep(9);
dig("down");
move("down");
dig("down");
move("down");
dig("down");
move("down");
```

下の石（`stone_index: 1`）

```rhai
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("right");
move("up");
move("up");
move("up");
move("up");
move("up");
```

水が消え、下の石が中央の縦穴の下まで来たら右へ。上の石の右側を降り、下の石に着地したらすぐ右へ跳ぶ。右端の段を跳び上がる。

上の石が掘れた数は 1、3、0、3、2。seed 3 は採掘が全て `blocked`。
上の石を空欄にして下の石だけ動かし、全件で seed 3 の入力（1785 フレームに踏み切る）を使ってもクリアできた。
この経路では採掘のタイミングよりも、下の石で踏み切るタイミングが重要だった。

### dig-04

Type3 × 1、`dig_limit` は石ごとに 5。空洞で無駄に掘らず、下が空いていれば移動する。main の F4 は「・・・」のため、#110 の条件分岐例をそのまま使用。

```rhai
loop {
    if is_empty("down") {
        move("down");
    } else {
        dig("down");
    }
}
```

右の階段を跳び上がる。石が上に残る seed 3、5 では石も跳び越える。石の右隣（x=15）の縦穴に落ち、右に寄って中段の突起（x=16）に着地。低い天井の下の段を跳び、右端から降りる。

真下の岩は y=15、14、12、10、9 で連続する箇所もある。掘れた数は 1、4、0、5、0。
seed 4 だけが 5 個とも掘れた。他は途中で `dig` が `blocked` を繰り返す。
シナリオのコピーで `programs` を空にし、`seed_inputs["3"]` を `inputs` に移して
`seed_inputs` を削除すると、**コードなしで全件 946 フレーム**。石の真下を開通させずに通れる。

## 説明と実際の動作を照合するときの注意

### sense-01 / sense-02 の接触待ち

両面で F4 の `...` を `move("up");` にしただけの
`loop { if is_touched() { move("up"); } }` は、全 seed のフレーム 0 で
`script_error`（`Headless script step exceeded 100000 operations`）。
これは **headless の制約**。未接触だと命令を発行せず、次のフレームに進む前に演算上限に達する。
[rhai_executor.rs](../src/resources/script_engine/rhai_executor.rs) が 1 ステップ 10 万演算の制限を登録するのは
`blocking_steps` が true のときだけ。通常実行の `streaming_engine` にこの上限はなく、未接触でもフレームは進む。
既存テスト `touched_loop_waits_then_moves_right_until_contact_ends` は同じ形のループで、接触を待ち、
触れたら右に動き、離れたら次の移動命令を出さないことを確認している。

F4 の例は通常プレイで有効な書き方で、説明文の修正は不要。両面の接触前の `move("down");` は
headless で時間を進めるために加えた。F4 の例のままで両面をクリアできるかは画面では未確認。

### dig-01 の seed 1 と採掘のばらつき

左端の壁から x=12 までを抜粋（`S` が石、`*` が岩、`@` が開始地点）。

```text
  0123456789012
3 #@..**S******
2 #**.*.*......
1 #.....****...
0 #############
```

石 [6,3] の下 [6,2] が残り、プレイヤーは [5,1] で止まった。
`cleared: false`、`goal_frame: null`、`max_frames`（1750 更新）。
同じ位置での下掘り 4 回、1 秒待機を挟んだ再試行も `blocked`。
上下左右を試すと右 [7,3] だけは掘れたが、右移動後の上下右も塞がった。
固定マップの回帰検証が通っても、この製品 seed の通過は確認できていない。

原因は岩に重なる苔の衝突判定。[tiles.rs](../src/scenes/stage/systems/tiles.rs#L258) の
`spawn_tiles` は `Solid` の岩に 30% の確率で苔を別エンティティとして重ねる。
苔の `Collider` は岩と同じ位置・同じ形で、苔には `TileKind` がない。
[stone.rs](../src/scenes/stage/systems/stone.rs#L380) の `Dig` はレイが当たった相手に
`TileKind` がないと `blocked` を返す。採掘上限は岩を除去したときに減り、`blocked` では減らない。

独立レビューでは dig-01 の開始位置から seed 1〜200 で上下左右を掘り、乱数の抽選を再現して苔の有無と照合した。
苔なしの岩は 584 件すべて掘れた。`blocked` の 205 件はすべて苔ありで、苔があっても掘れた例が 11 件あった。

今回、`dig-01.json` のコピーで `seed_count` だけを 100 にして再検証した。
74 件は岩を 1 個掘ってクリアし、26 件は `blocked` で岩が残り未クリアだった。
dig-02〜04 の採掘数が seed により変わるのも同じ仕組みによる。
通常プレイも同じ `spawn_tiles` を通るため製品でも起きる見込みだが、画面では未確認。
ゲーム側の修正はこの PR の範囲外で、別 PR で対応するかは本人の判断待ち。
