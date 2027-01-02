# Phase 2: ファーストプレイアブル ＆ ボット・複数シード統計による調整

ファーストプレイアブル（最小限の見た目で最後まで遊べる状態）を作ったら、感覚だけに頼らず **人間風ボット・人間プレイ録画・複数シード統計** を使って難易度とペースをデータ駆動でチューニングします。

---

## 1. テスト用 CLI 引数フックとクラスベースシーン構成

スクリプト冒頭で `$cfg` ハッシュに `arg(...)` をまとめておくと、コードを書き換えずに任意シーン・ステージ・ボット・無敵状態で検証でき、クラスベースシーン（`TitleScene` / `GameScene` / `EffectSystem`）とも綺麗に分離できます。

```ruby
$cfg = {
  scene: arg(:scene, :title),         # 例: uk check game.rb scene=play
  stage: arg(:stage, 1),              # 例: uk check game.rb stage=3
  phase: arg(:phase, :start),         # 例: :start | :shop | :boss（特定区間への直行検証）
  time_scale: arg(:time_scale, 1.0),  # 例: 0.25（レア遭遇や長待機イベントの時間短縮検証）
  bot: arg(:bot, :none),              # :none | :idle | :mash | :hold | :camp | :human
  god: arg(:god, false)               # 無敵デバッグ
}

class GameScene
  # 注意: mrubyedge では attr_reader を複数行にまたがらせず1行ごとに記述する
  attr_reader :px, :py, :hp, :max_hp, :score, :frame
  attr_reader :survived_frames, :hit_count, :kill_count, :total_spawned

  def initialize(stage = $cfg[:stage])
    @stage = stage
    @px = 128.0
    @py = 200.0
    @hp = 3
    @max_hp = 3
    @score = 0
    @frame = 0
    @survived_frames = 0
    @hit_count = 0
    @kill_count = 0
    @total_spawned = 0
    @fx = EffectSystem.new
    @bot = BotInput.new($cfg[:bot])
  end

  def update
    @frame += 1
    @bot.update(self)
    # ... ゲーム更新 ...

    # --trace / --stats 無効時は no-op で負荷ゼロ
    trace({ stage: @stage, px: @px.to_i, py: @py.to_i, hp: @hp, score: @score })
    trace_event(:hit, { hp: @hp }) if took_damage
    trace_event(:clear, { stage: @stage }) if cleared
    trace_event(:dead, { frame: @frame }) if died
  end
end

class TitleScene
  def update
    run GameScene.new($cfg[:stage]) if btnp(1)
  end

  def draw
    cls(1)
    print_text("PRESS Z TO START", 64, 120, 7)
  end
end

run($cfg[:scene] == :play ? GameScene.new($cfg[:stage]) : TitleScene.new)
```

> **Tip**: `--trace-vars @px,@py,@hp` を指定すると、`current_scene` のインスタンス変数（`@px`, `@py`, `@hp`）を自動で毎フレームサンプリングできるため、計測用のグローバル変数同期は不要です。

---

## 2. 人間風ボット（Human-like Bot）の設計パターン

完璧な超人 AI ボットは人間の難易度感を測れません。以下の「人間らしい制限」を入れたボットを実装します。

1. **反応遅延（Reaction Delay）**: 敵や弾が出現してから `10〜18` フレーム（約 0.17〜0.30 秒）は反応しない。
2. **判断間隔（Decision Cadence）**: 毎フレーム方向転換せず、`6〜12` フレーム単位で行動方針を維持する。
3. **見落とし率（Miss Rate）**: 一定確率（例: `rand(100) < 15`）で回避や攻撃タイミングを逃す。

### 入力ラッパーの軽量テンプレート（`@cur` / `@prev` エッジ検出込み・再利用向け）

`down?(key)`（押しっぱなし）と `pressed?(key)`（押した瞬間）の両方を備えた共通パターンです。`:none` 時は `btn` / `btnp` へ素通しするため、ゲームロジック側は常に `@bot.down?(...)` / `@bot.pressed?(...)` だけを参照すれば済みます。

```ruby
class BotInput
  KEYS = [:left, :right, :up, :down, 1, 2]

  def initialize(mode)
    @mode = mode
    @timer = 0
    @cur = {}
    @prev = {}
    @hold = {}
  end

  def update(scene)
    return if @mode == :none
    KEYS.each { |k| @prev[k] = @cur[k] ? true : false }
    @cur = {}

    if @mode == :idle
      return
    elsif @mode == :mash
      @cur[(scene.frame / 20) % 2 == 0 ? :right : :left] = true
      @cur[1] = true if scene.frame % 4 == 0
      return
    elsif @mode == :hold
      @cur[1] = true
      return
    elsif @mode == :camp
      # 定位置（例: 画面端や特定列）で同じ操作だけを繰り返す反証ボット
      @cur[1] = true if scene.frame % 8 == 0
      return
    end

    # :human ボット: 6〜11フレームごとに状況判断し、15%で見落とす
    @timer -= 1
    if @timer <= 0
      @timer = 6 + rand(6)
      @hold = {}
      unless rand(100) < 15
        dir = scene.choose_human_dir
        @hold[dir] = true if dir && dir != :none
        @hold[1] = true if scene.should_human_attack?
      end
    end
    @hold.each { |k, v| @cur[k] = v }
  end

  def down?(key)
    return btn(key) if @mode == :none
    @cur[key] ? true : false
  end

  def pressed?(key)
    return btnp(key) if @mode == :none
    (@cur[key] ? true : false) && !(@prev[key] ? true : false)
  end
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

ボットの生存時間や被弾率が人間プレイと大きく乖離していれば、ボットの反応遅延や見落とし率を人間の実測値に近づけます。あわせて、**Phase 1 で書いた「① 遊んでいる最中の感覚（1文）」どおりに感じたか**を人間プレイヤーに確認し、ズレがあれば数値ではなくルールや手触りへフィードバックします。

---

## 4. 複数シード統計 ＆ アブレーション（要素の足し引き）調整

単一シードのテストは乱数の当たり外れに左右されるため、必ず複数シードで比較します。Phase 1 で言語化した「② 単純プレイが負ける理由」に対応する反証ボット（`:idle` / `:mash` / `:hold` / `:camp` のうち該当するもの）を必ず走らせます。

```powershell
# 基準値（ベースライン）を 20 シード高速計測（--jobs auto で並列化、決着イベントで即打ち切り）
uk check game.rb scene=play bot=human --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead

# 比較対象1: 放置ボット（放置で生き残れてしまうなら難易度設計を見直す）
uk check game.rb scene=play bot=idle  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead

# 比較対象2: 連打ボット（連打が human ボットを上回るならリスク設計を見直す）
uk check game.rb scene=play bot=mash  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead

# 比較対象3（必要に応じ）: 押しっぱなし / 定位置固定操作ボット
uk check game.rb scene=play bot=hold  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
uk check game.rb scene=play bot=camp  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
```

> **並列実行時の注意**: `--jobs auto` を使う 20 シード検証は、CPU スレッド競合による極端な遅延を避けるため **1 コマンドずつ直列に実行**してください。複数パターン（例: `human` / `idle` / `mash`）を別プロセスで同時並列実行する場合は `--jobs 2`〜`4` に抑えます。実行中は `stderr` に進捗（`[uk check --seeds] 4/20 seeds done (1.2s)`）が出力されます（抑制する場合は `-q` / `--quiet` を付与）。

### 調整ループの進め方
1. 現在の `check_balance` 指標（`survived_frames`, `score`, `hits`, `clear` 率など）の `mean` / `min` / `max` / `median` をメモする。
2. **1 回の反復で変える要素は 1〜2 個に絞る**（例: 敵弾速度を `2.0 -> 2.4`、または特定の敵種別を一時的に無効化）。
3. 同じ `--seeds 1..20` で再計測し、以下の健全性基準を満たすまで調整する：
   - `bot=human` の成績が反証ボット（`idle` / `mash` / `hold` / `camp`）を明確に上回っていること（Phase 1 の②の実証）。
   - 得点や進行を生むイベント（Phase 1 の③）が `trace_event` / `check_balance` で意図どおり発生し、特定行動だけに偏っていないこと。
   - 時間経過に伴う難化（Phase 1 の④）が機能しており、後半で頭打ちや序盤 3 秒での理不尽な即死が起きていないこと。
   - 極端な運ゲー（`min` と `max` の差が異常に大きい）がなく、ステージ間の難易度曲線が滑らかであること（`stage=1`, `stage=2`, `stage=3` をそれぞれ `--seeds 1..10` で比較）。
