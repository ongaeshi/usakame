---
title: "Step 2: ドット絵とアニメーションを描く"
description: __END__ セクションに @PALETTE と @SPRITE の複数フレームアニメーションを定義し、uk preview や uk edit で確認・編集するステップ。
---

# Step 2: ドット絵とアニメーションを描く

内蔵絵文字はプロトタイプに便利ですが、オリジナルの主人公や動きのあるアニメーションを付けたいときは、`game.rb` の末尾（`__END__` 以降）にテキスト形式でドット絵を定義します。

## 1. カスタムパレットと 2 コマアニメを追加する

`game.rb` を次のコードに書き換えて保存してください。`uk run` を起動したまま保存すると、ホットリロードで即座に反映されます。

```ruby
config(width: 256, height: 192, scale: 2.0, title: "Carrot Dash - Step 2")

class GameScene
  def initialize
    @x = 120.0
    @y = 88.0
    @flip = false
    @dash_timer = 0
    @tick = 0
    @moving = false
  end

  def update
    speed = @dash_timer > 0 ? 4.0 : 2.0
    @dash_timer -= 1 if @dash_timer > 0
    @moving = false

    if btn(:left)
      @x -= speed
      @flip = true
      @moving = true
    end
    if btn(:right)
      @x += speed
      @flip = false
      @moving = true
    end
    if btn(:up)
      @y -= speed
      @moving = true
    end
    if btn(:down)
      @y += speed
      @moving = true
    end

    @dash_timer = 10 if btnp(1)
    @tick += 1 if @moving

    @x = @x.clamp(0.0, 240.0)
    @y = @y.clamp(0.0, 176.0)
  end

  def draw
    cls(1)
    frame = @moving ? (@tick / 6) % 2 : 0
    spr(spr_id(:hero, frame), @x, @y, @flip)
    print_text("ARROWS: MOVE / Z: DASH", 8, 8, 7)
  end
end

run GameScene.new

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
```

![Step 2 の実行画面](/images/tutorial/step2.png)

## 2. コードの仕組み

### `@PALETTE 1` によるピンポイント配色

パレット `0` は標準の 16 色（PICO-8 準拠）として予約されています。`@PALETTE 1` のように 1 以上の番号を指定すると、変更したい色番号（`0`〜`F`）だけを `#RRGGBB` で上書きでき、指定しなかった番号は標準パレットの色が引き継がれます。

### `@SPRITE :hero pal:1` と `---` 区切りアニメーション

`@SPRITE` にシンボル名 `:hero` と `pal:1` を付けると、空きスロットへ自動配置されます。ドット絵の 1 文字が 1 ピクセルに対応し、`.` は透明、`0`〜`F` はパレットの色番号です。

フレームとフレームのあいだに `---` を挟むと複数フレームのアニメーションとして登録され、Ruby 側から `spr_id(:hero, frame)` で表示フレームを切り替えられます。

## 3. `uk preview` と `uk edit` で確認・編集する

テキストでドット絵を書き換えるときは、別ターミナルからライブプレビューを開いておくと保存と同時に結果を確認できます。

```bash
uk preview game.rb
```

![uk spr によるスプライト一覧プレビュー](/images/tutorial/step2_spr.png)

マウスで直接ドットを打ちたい場合は、内蔵スプライトエディタを起動します。

```bash
uk edit game.rb
```

`uk edit` は単一の `game.rb` を開いたまま、Ruby コードや他のセクションを壊さず `__END__` 内の該当 `@SPRITE` ブロックだけを書き換えて保存します。

次のステップでは、うさぎが走り回るステージをタイルマップと視差背景で組み立てます。

→ [Step 3: タイルマップと視差背景](/tutorial/step3-tilemap-and-camera)
