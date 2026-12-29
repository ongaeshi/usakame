---
title: "Step 1: 最小のゲームループと入力"
description: config、クラスベースシーン run、内蔵絵文字 spr、btn / btnp を使ってキャラクターを動かす最初のステップ。
---

# Step 1: 最小のゲームループと入力

最初のステップでは、画面の解像度を設定し、内蔵ドット絵文字のうさぎ（`🐰`）を方向キーとダッシュボタンで動かせるようにします。

## 1. コードを書く

作業フォルダに `game.rb` を作成し、次のコードを記述してください。

```ruby
config(width: 256, height: 192, scale: 2.0, title: "Carrot Dash - Step 1")

class GameScene
  def initialize
    @x = 120.0
    @y = 88.0
    @flip = false
    @dash_timer = 0
  end

  def update
    speed = @dash_timer > 0 ? 4.0 : 2.0
    @dash_timer -= 1 if @dash_timer > 0

    if btn(:left)
      @x -= speed
      @flip = true
    end
    if btn(:right)
      @x += speed
      @flip = false
    end
    @y -= speed if btn(:up)
    @y += speed if btn(:down)

    @dash_timer = 10 if btnp(1)

    @x = @x.clamp(0.0, 240.0)
    @y = @y.clamp(0.0, 176.0)
  end

  def draw
    cls(1)
    spr("🐰", @x, @y, @flip)
    print_text("ARROWS: MOVE / Z: DASH", 8, 8, 7)
  end
end

run GameScene.new
```

## 2. 実行して動かす

ターミナルで次のコマンドを実行します。

```bash
uk run game.rb
```

濃紺の画面にうさぎが表示され、矢印キーで上下左右に移動、`Z` キーで一瞬ダッシュできます。

![Step 1 の実行画面](/images/tutorial/step1.png)

## 3. コードの仕組み

### `config(...)` とクラスベースシーン（`run`）

冒頭の `config` は仮想画面の解像度（`256 × 192`）とウィンドウ倍率（`2.0` 倍 = `512 × 384` ピクセル）を決めます。

`run GameScene.new` を呼ぶと、エンジンは毎秒 60 回、渡されたオブジェクトの `update`（状態の更新）と `draw`（画面の描画）を順に呼び出します。基底クラスを継承する必要はなく、`update` と `draw` を持つ任意のクラスをそのままシーンとして扱えます。

### `btn` と `btnp` の使い分け

Usakame の入力 API には押し続けを判定する `btn` と、押した瞬間だけ `true` を返す `btnp` の 2 つがあります。

- 方向ボタンはシンボル `:left`, `:right`, `:up`, `:down` で指定します。移動は押し続けに反応させたいため `btn` を使います。
- アクションボタンは整数 `1`（キーボード `Z` / ゲームパッド下ボタン）と `2`（キーボード `X` / ゲームパッド右ボタン）で指定します。ダッシュの開始は 1 回の押下で 1 回だけ発動させたいため `btnp(1)` を使います。

### 内蔵絵文字によるプロトタイピング

`spr("🐰", @x, @y, @flip)` のように絵文字をそのまま渡すと、エンジンに内蔵されている 1,400 種の `16 × 16` ドット絵文字アトラスから該当する絵柄が描画されます。第 4 引数 `@flip` に `true` を渡すと左右反転します。

次のステップでは、この絵文字を自作のドット絵と歩行アニメーションに置き換えます。

→ [Step 2: ドット絵とアニメーションを描く](/tutorial/step2-sprites-and-animation)
