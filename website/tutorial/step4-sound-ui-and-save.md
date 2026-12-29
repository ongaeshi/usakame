---
title: "Step 4: 音・BGM・UI・ハイスコア保存"
description: "プリセット効果音 sfx(:coin)、シンセレシピ @SFX、4ch MML の @MUSIC、タイトル画面、save_set / save_get によるハイスコア永続保存を組み込むステップ。"
---

# Step 4: 音・BGM・UI・ハイスコア保存

いよいよゲームとして仕上げます。効果音・4 チャンネルのチップチューン BGM・タイトル画面・クリアとゲームオーバーの判定・ハイスコアの永続保存を `game.rb` に組み込みます。

## 1. セーブ設定を初期化する

ハイスコアを保存する `save_set` / `save_get` を使うには、`config(...)` に `save_id` と `save_salt` の両方が必要です。既存スクリプトへ自動追記するコマンドも用意されています。

```bash
uk save-init game.rb
```

ここではチュートリアル用に `save_id: "carrot_dash", save_salt: "v1_0001"` を明示した完成版コードを使います。

## 2. 完成版コードを書く

`game.rb` を次のコードに更新してください。

```ruby
config(
  width: 256,
  height: 192,
  scale: 2.0,
  title: "Carrot Dash",
  save_id: "carrot_dash",
  save_salt: "v1_0001"
)

class TitleScene
  def initialize
    @best = save_get(:high_score, 0)
    @t = 0
  end

  def update
    @t += 1
    if btnp(1)
      sfx(:confirm)
      run GameScene.new
    end
  end

  def draw
    cls(1)
    bg(:mountain, dim: 0.45, scroll_x: @t * 0.3, mirror_x: true)
    spr(spr_id(:hero, (@t / 12) % 2), 120, 48)
    print_text("CARROT DASH", 128, 76, 10, 16, 1.0, :center, 0)
    print_text("BEST: #{@best}", 128, 104, 7, 8, 1.0, :center, 0)
    if (@t % 40) < 30
      print_text("PRESS Z TO START", 128, 132, 11, 8, 1.0, :center, 0)
    end
    print_text("ARROWS: MOVE / Z: JUMP / X: DASH", 128, 168, 6, 8, 1.0, :center, 0)
  end
end

class GameScene
  def initialize
    @x = 32.0
    @y = 144.0
    @vx = 0.0
    @vy = 0.0
    @flip = false
    @on_ground = false
    @dash_timer = 0
    @tick = 0
    @cam_x = 0.0
    @score = 0
    @best = save_get(:high_score, 0)
    @state = :play
    @coins = map_objects(:coin).map { |o| { x: o[:x].to_f, y: o[:y].to_f, got: false } }
    @enemies = map_objects(:enemy).map { |o| { x: o[:x].to_f, y: o[:y].to_f, vx: -1.0 } }
    music(:bgm_main, true, 0.5)
  end

  def solid_at?(px, py)
    !mget((px / 16).floor, (py / 16).floor).nil?
  end

  def solid_box?(x, y)
    solid_at?(x + 2, y + 2) || solid_at?(x + 13, y + 2) ||
      solid_at?(x + 2, y + 15) || solid_at?(x + 13, y + 15)
  end

  def update_score_best
    if @score > @best
      @best = @score
      save_set(:high_score, @best)
    end
  end

  def update
    if @state != :play
      if btnp(1)
        sfx(:confirm)
        run GameScene.new
      end
      return
    end

    @dash_timer -= 1 if @dash_timer > 0
    if btnp(2) && @dash_timer == 0
      @dash_timer = 10
      sfx(:dash)
    end

    spd = @dash_timer > 0 ? 3.8 : 2.2
    @vx = 0.0
    if btn(:left)
      @vx = -spd
      @flip = true
    elsif btn(:right)
      @vx = spd
      @flip = false
    end

    if btnp(1) && @on_ground
      @vy = -5.4
      @on_ground = false
      sfx(:jump)
    end

    @vy = (@vy + 0.28).clamp(-6.0, 6.0)

    nx = @x + @vx
    @x = nx unless solid_box?(nx, @y)

    ny = @y + @vy
    if solid_box?(@x, ny)
      if @vy > 0
        @y = (((ny + 15) / 16).floor * 16 - 16).to_f
        @on_ground = true
      end
      @vy = 0.0
    else
      @y = ny
      @on_ground = false
    end

    @tick += 1 if @vx != 0.0

    @coins.each do |c|
      next if c[:got]
      if (c[:x] - @x).abs < 12 && (c[:y] - @y).abs < 12
        c[:got] = true
        @score += 100
        sfx(:coin)
        update_score_best
      end
    end

    if @coins.all? { |c| c[:got] }
      @state = :clear
      stop_music
      sfx(:clear)
      return
    end

    @enemies.each do |e|
      enx = e[:x] + e[:vx]
      if solid_box?(enx, e[:y]) || !solid_at?(enx + (e[:vx] > 0 ? 14 : 1), e[:y] + 18)
        e[:vx] = -e[:vx]
      else
        e[:x] = enx
      end

      if (e[:x] - @x).abs < 11 && (e[:y] - @y).abs < 11
        @state = :over
        stop_music
        sfx(:gameover)
        return
      end
    end

    mw = map_size[0] * 16
    @cam_x = (@x - 120.0).clamp(0.0, [mw - 256, 0].max.to_f)
  end

  def draw
    cls(1)
    bg(:mountain, dim: 0.35, scroll_x: @cam_x * 0.25, mirror_x: true)

    camera(@cam_x.to_i, 0)
    map(0, 0, 0, 0)

    @coins.each { |c| spr(:coin, c[:x], c[:y]) unless c[:got] }
    @enemies.each { |e| spr(:enemy, e[:x], e[:y], e[:vx] > 0) }

    frame = @vx != 0.0 ? (@tick / 6) % 2 : 0
    spr(spr_id(:hero, frame), @x, @y, @flip)

    camera(0, 0)
    print_text("SCORE: #{@score}", 8, 8, 10, 8, 1.0, :left, 0)
    print_text("BEST: #{@best}", 248, 8, 7, 8, 1.0, :right, 0)

    if @state == :clear
      rectfill(44, 68, 168, 56, 0, 0.8)
      rect(44, 68, 168, 56, 10)
      print_text("STAGE CLEAR!", 128, 80, 10, 8, 1.0, :center)
      print_text("PRESS Z TO RETRY", 128, 104, 7, 8, 1.0, :center)
    elsif @state == :over
      rectfill(44, 68, 168, 56, 0, 0.8)
      rect(44, 68, 168, 56, 8)
      print_text("GAME OVER", 128, 80, 8, 8, 1.0, :center)
      print_text("PRESS Z TO RETRY", 128, 104, 7, 8, 1.0, :center)
    end
  end
end

run TitleScene.new

__END__
@PALETTE 1
0: #181425
7: #FFF8F0
E: #FF88B0
9: #FF9933
B: #38CC66

@SPRITE :hero pal:1
.....00..00.....
....070..070....
....07E..07E....
....07700770....
...0777777770...
...0707777070...
...0777EE7770...
....07777770....
...0999999990...
..0799B99B9970..
..00.099990.00..
.....077770.....
....07700770....
....070..070....
....000..000....
................
---
.....00..00.....
....070..070....
....07E..07E....
....07700770....
...0777777770...
...0707777070...
...0777EE7770...
....07777770....
...0999999990...
..0799B99B9970..
..00.099990.00..
.....077770.....
...0770..0770...
..070......070..
..000......000..
................

@SPRITE :wall 🧱
@SPRITE :grass 🟩
@SPRITE :coin 🥕
@SPRITE :enemy 🐢

@SFX :dash
wave:square freq:330->660 dur:0.10 env:decay vol:0.7

@MUSIC :bgm_main
ch0 wave=pulse12  vol=4 T136 L8 O5 c e g > c < g e d g
ch1 wave=square   vol=3 T136 L4 O4 c e d g
ch2 wave=triangle vol=5 T136 L4 O3 c g d g
ch3 wave=noise    vol=2 T136 L8 O4 c r c r c r c r

@MAP 0 0
W = :wall
G = :grass

W......................W
W......................W
W......................W
W......................W
W......................W
W......................W
W.........GGG..........W
W......................W
W....GGG.......GGG.....W
W......................W
GGGGGGGGGGGGGGGGGGGGGGGG
WWWWWWWWWWWWWWWWWWWWWWWW

@OBJECTS
coin 80 112
coin 160 80
coin 240 112
coin 320 144
enemy 192 144
enemy 288 144
```

![Step 4 のタイトル画面](/images/tutorial/step4_title.png)
![Step 4 のプレイ画面](/images/tutorial/step4_play.png)

## 3. コードの仕組み

### プリセット SE・シンセレシピ・4ch MML の使い分け

- **プリセット SE**: `sfx(:jump)`, `sfx(:coin)`, `sfx(:confirm)`, `sfx(:clear)`, `sfx(:gameover)` は定義なしでそのまま鳴ります。
- **シンセレシピ (`@SFX :dash`)**: `wave:square freq:330->660 dur:0.10 env:decay vol:0.7` のように波形・周波数スイープ・長さ・エンベロープを指定します。同名の内蔵プリセットがある場合、ユーザー定義 `@SFX` が優先されます。
- **4ch MML (`@MUSIC :bgm_main`)**: `ch0`〜`ch3` にメロディ・コード・ベース・ノイズドラムを並べて記述し、`music(:bgm_main, true, 0.5)` でループ再生します。

`uk sfx game.rb --check-only -q` を実行すると、無音・音割れ（クリッピング）・4 チャンネル間の拍数ずれを自動検証できます。`uk sfx game.rb :bgm_main -s` でピアノロール画像も出力できます。

![uk sfx で出力した @MUSIC :bgm_main の 4ch ピアノロール](/images/tutorial/step4_sfx.png)

### `print_text` は位置引数で渡す

`print_text` は毎フレーム描画する際の負荷を避けるため、キーワード引数ではなく**位置引数**のみを受け付けます。

```ruby
# (text, x, y, col, size, alpha, align, outline, shadow)
print_text("CARROT DASH", 128, 76, 10, 16, 1.0, :center, 0)
```

第 5 引数に `16` を渡すと 16px の東雲ゴシックで描画され、第 7 引数 `:center` で中央揃え、第 8 引数 `0` で黒のフチ取りが付きます。

### 配布前の自動チェック

次の 2 コマンドが警告ゼロで通れば、構文・実行時エラー・テキストはみ出し・未使用リソース・サウンド品質のチェックは完了です。

```bash
uk check game.rb --strict -g --frames 120
uk sfx game.rb --check-only -q
```

最後のステップでは、この `game.rb` をブラウザ向け静的サイトとデスクトップ実行ファイルとして配布します。

→ [Step 5: Web とデスクトップへ配布する](/tutorial/step5-export-and-publish)
