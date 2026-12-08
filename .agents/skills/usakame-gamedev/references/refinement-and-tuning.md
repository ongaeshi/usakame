# Phase 2: ファーストプレイアブル ＆ ボット・複数シード統計による調整

ファーストプレイアブル（最小限の見た目で最後まで遊べる状態）を作ったら、感覚だけに頼らず **人間風ボット・人間プレイ録画・複数シード統計** を使って難易度とペースをデータ駆動でチューニングします。

---

## 1. テスト用 CLI 引数フック（通常実行時はゼロ負荷）

スクリプト冒頭に `arg(...)` フックを入れておくと、コードを書き換えずに任意ステージ・ボット・無敵状態で検証できます。

```ruby
$scene = arg(:scene, :title)   # 例: uk check game.rb scene=play
$stage = arg(:stage, 1)        # 例: uk check game.rb stage=3
$bot_mode = arg(:bot, :none)   # :none | :idle | :mash | :human
$god_mode = arg(:god, false)   # 無敵デバッグ
```

`update` の末尾には `trace` / `trace_event` を仕込みます（`--trace` と `--stats` がどちらも無効の通常実行では no-op で負荷ゼロです）。

```ruby
trace({ scene: $scene, stage: $stage, px: $px.to_i, py: $py.to_i, hp: $hp, score: $score })
trace_event(:hit, { hp: $hp }) if took_damage
trace_event(:clear, { stage: $stage }) if cleared
trace_event(:dead, { frame: $frame }) if died
```

---

## 2. 人間風ボット（Human-like Bot）の設計パターン

完璧な超人 AI ボットは人間の難易度感を測れません。以下の「人間らしい制限」を入れたボットを実装します。

1. **反応遅延（Reaction Delay）**: 敵や弾が出現してから `10〜18` フレーム（約 0.17〜0.30 秒）は反応しない。
2. **判断間隔（Decision Cadence）**: 毎フレーム方向転換せず、`6〜12` フレーム単位で行動方針を維持する。
3. **見落とし率（Miss Rate）**: 一定確率（例: `rand(100) < 15`）で回避や攻撃タイミングを逃す。

### 入力ラッパーの実装例（mrubyedge 準拠）

```ruby
$bot_timer = 0
$bot_dir = :none
$bot_act1 = false

def update_bot_input
  return if $bot_mode == :none
  if $bot_mode == :idle
    $bot_dir = :none
    $bot_act1 = false
    return
  end
  if $bot_mode == :mash
    $bot_dir = ($frame / 20) % 2 == 0 ? :right : :left
    $bot_act1 = ($frame % 4 == 0)
    return
  end

  # :human ボット: 8フレームごとに状況判断し、15%で見落とす
  $bot_timer -= 1
  if $bot_timer <= 0
    $bot_timer = 6 + rand(6)
    if rand(100) < 15
      $bot_act1 = false
      return
    end
    # 最も近い脅威から離れる／目標へ向かう簡易ヒューリスティック
    $bot_dir = choose_human_dir
    $bot_act1 = should_human_attack?
  end
end

def input_down?(key)
  return btn(key) if $bot_mode == :none
  return $bot_act1 if key == 1
  $bot_dir == key
end
```

---

## 3. 人間プレイ録画（`--record`）によるボット較正

人間が実際にテストプレイできる場合は、操作ログを録画してボットと数値を比較します。

```powershell
# 1. 人間が通常プレイして操作を録画（ウィンドウを閉じるか F10 で保存）
uk run game.rb --record tmp/human_play.json

# 2. 録画ログをヘッドレス再生し、生存フレーム・イベント回数・スコアを計測
uk check game.rb --inputs tmp/human_play.json --frames 1800 --stats --trace tmp/human_trace.json

# 3. 同じシード・フレーム数で human ボットを実行して乖離を確認
uk check game.rb scene=play bot=human --seed 42 --frames 1800 --no-draw --stats
```

ボットの生存時間や被弾率が人間プレイと大きく乖離していれば、ボットの反応遅延や見落とし率を人間の実測値に近づけます。

---

## 4. 複数シード統計 ＆ アブレーション（要素の足し引き）調整

単一シードのテストは乱数の当たり外れに左右されるため、必ず複数シードで比較します。

```powershell
# 基準値（ベースライン）を 20 シード高速計測
uk check game.rb scene=play bot=human --seeds 1..20 --frames 1800 --no-draw --stats

# 比較対象1: 放置ボット（放置で生き残れてしまうなら難易度設計を見直す）
uk check game.rb scene=play bot=idle  --seeds 1..20 --frames 1800 --no-draw --stats

# 比較対象2: 連打ボット（連打が human ボットを上回るならリスク設計を見直す）
uk check game.rb scene=play bot=mash  --seeds 1..20 --frames 1800 --no-draw --stats
```

### 調整ループの進め方
1. 現在の `check_balance` 指標（`survived_frames`, `score`, `hits`, `clear` 率など）の `mean` / `min` / `max` / `median` をメモする。
2. **1 回の反復で変える要素は 1〜2 個に絞る**（例: 敵弾速度を `2.0 -> 2.4`、または特定の敵種別を一時的に無効化）。
3. 同じ `--seeds 1..20` で再計測し、以下の健全性基準を満たすまで調整する：
   - `bot=human` の成績が `bot=idle` / `bot=mash` を明確に上回っていること。
   - 極端な運ゲー（`min` と `max` の差が異常に大きい、序盤 3 秒で即死するシードがある等）がないこと。
   - ステージ間の難易度曲線が滑らかであること（`stage=1`, `stage=2`, `stage=3` をそれぞれ `--seeds 1..10` で比較）。
