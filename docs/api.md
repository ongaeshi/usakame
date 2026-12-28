# Usakame Engine API & グラフィックス・サウンド仕様書

このドキュメントでは、ゲームエンジン **Usakame** の現在のAPI一覧、グラフィックス描画仕様、およびサウンド機能の現状と設計方針をまとめています。

---

### 1. エンジン基本仕様

| 項目 | 仕様 |
| :--- | :--- |
| **仮想画面解像度** | デフォルト `256 × 256` ピクセル（`config(width:, height:)` で任意解像度に変更可能） |
| **初期ウィンドウサイズ** | デフォルト `512 × 512` ピクセル（`config(scale:)` で表示倍率変更可能、リサイズ可能・アスペクト比維持） |
| **カラーパレット** | 標準16色パレット（PICO-8 準拠）＋カスタムパレット（`@PALETTE` / `pal_bank`）＋フルカラーRGBA / 15-bit RGB555（PNG・絵文字・`@BG` 背景用） |
| **スプライトサイズ** | 基本 `16 × 16` ピクセル（`8x8`〜`48x48` 等の可変サイズ、`@PALETTE` カスタムパレット、`config(sprite_scale:)`、標準内蔵絵文字 1,400種・テキスト・Base64 PNG 対応） |
| **内蔵フォント** | 8px 美咲ゴシック（デフォルト） / 16px 東雲ゴシック（`config(text_size: 16)` または `print_text` 第5引数で指定可能）＋ Twemoji 絵文字 |
| **フレームレート** | 約 60 FPS |
| **スクリプト言語** | Ruby（mrubyedge / mruby-compiler2 によるバイトコード実行） |

---

## 2. 現在のAPIリスト

すべてのエンジンAPIはRubyのトップレベル（`Object`クラスのメソッド）として定義されており、どこからでも直接呼び出すことができます。

### 2.1 ライフサイクルコールバックとシーン管理（`run` / `scene`）

Usakame では、シンプルなトップレベル関数によるループのほか、オブジェクト指向（ダックタイピング）によるクリーンな**シーン管理 API（`run` / `scene`）**をサポートしています。

#### ① クラスベースのシーン定義（推奨）

`update` および `draw` メソッドを実装した任意の Ruby オブジェクトを `run(scene_obj)`（またはエイリアス `scene(scene_obj)`）に渡すことで、ゲームループをオブジェクト指向で構築できます。

* **ダックタイピング**:
  * 渡されるオブジェクトは特定の基底クラスを継承する必要はありません。`update` や `draw` を持っていれば自動的に毎フレーム呼び出されます。
  * `update` または `draw` のどちらか片方しか定義されていない場合でもエラーにならず、存在するメソッドのみが呼び出されます。
* **遅延切り替え（フレーム境界での安全な遷移）**:
  * `run(new_scene)` を呼ぶと即座に切り替わるのではなく、次のフレームの先頭（`update` 呼び出し直前）に安全に切り替わります。
* **描画ステートの自動リセット（`reset_state: true`）**:
  * デフォルト（`reset_state: true`）では、シーン遷移時にエンジン側の描画ステート（`camera()`, `clip()`, `pal()`）が初期状態にリセットされます。
  * 前のシーンの描画設定（カメラ位置やカラーパレット置換）を引き継ぎたい場合は、`run(new_scene, reset_state: false)` と指定します。
* **アクティブシーンの参照（`current_scene`）**:
  * `current_scene` を呼ぶと現在アクティブなシーンオブジェクトを返します（シーン未設定時やトップレベル実行時は `nil`）。検証フックや共通ヘルパーからシーン状態を参照したい場合に便利です。

```ruby
class TitleScene
  def update
    if btnp(1) # Z キー（ボタン1）でゲーム開始
      run GameScene.new
    end
  end

  def draw
    cls(1)
    print_text("TITLE SCREEN", 88, 100, 7)
    print_text("PRESS Z TO START", 76, 130, 10)
  end
end

class GameScene
  def initialize
    @x = 120
    @y = 120
  end

  def update
    @x -= 1 if btn(:left)
    @x += 1 if btn(:right)
    @y -= 1 if btn(:up)
    @y += 1 if btn(:down)

    if btnp(2) # X キー（ボタン2）でポーズ画面へ
      run PauseScene.new(self)
    end
  end

  def draw
    cls(3)
    rectfill(@x, @y, 16, 16, 11)
    print_text("GAME SCENE - PRESS X TO PAUSE", 36, 16, 7)
  end
end

# ポーズ画面（ラッパーシーン方式: 前のシーンを保持して背後に描画し、復帰時にそのまま戻す）
class PauseScene
  def initialize(prev_scene)
    @prev_scene = prev_scene
  end

  def update
    if btnp(2) # 再度 X を押したらゲームシーンへ復帰
      run @prev_scene, reset_state: false
    end
  end

  def draw
    @prev_scene.draw # 背面に元のゲーム画面を描画
    rectfill(64, 80, 128, 64, 0)
    rect(64, 80, 128, 64, 7)
    print_text("PAUSED", 110, 96, 10)
    print_text("PRESS X TO RESUME", 78, 120, 7)
  end
end

# 初回シーンの起動
run TitleScene.new
```

#### ② トップレベル関数による定義（従来方式・後方互換）

スクリプト初回評価終了時点で `run`（または `scene`）が一度も呼び出されなかった場合、従来通りトップレベルの `update` / `draw` メソッドが自動的に呼び出されます。

```ruby
def update
  # 毎フレームのロジック更新
end

def draw
  # 毎フレームの描画処理
end
```

### 2.2 描画API

> **⚠️ 引数の渡し方（位置引数のみ対応・キーワード引数非対応）**
>
> 描画API（`pset`, `line`, `polyline`, `rect`, `rectfill`, `circ`, `circfill`, `oval`, `ovalfill`, `tri`, `trifill`, `quad`, `quadfill`, `poly`, `polyfill`, `spr`, `spr_ext`, `spr_clip`, `blt`, `print_text` 等）は毎フレーム高頻度で呼び出されるため、実行時の Hash 確保・GC オーバーヘッドを避ける目的で**キーワード引数には対応していません**（`bg()` や `run()` など一部 API のみキーワード引数に対応）。
> `width` や `alpha`、`size` などの省略可能な引数も含め、下表の順序通りに**位置引数**で指定してください。
>
> ```ruby
> # ❌ キーワード引数は無視され、デフォルト値（1px・不透明など）で描画される
> line(x0, y0, x1, y1, col, width: 6, alpha: 0.42)
>
> # ⭕ 位置引数で指定する
> line(x0, y0, x1, y1, col, 6, 0.42)
> rect(x, y, w, h, col, 2, 0.8)
> print_text("HP", 4, 4, 7, 8, 0.8)
> ```

| メソッド | 引数とデフォルト値 | 戻り値 | 説明 |
| :--- | :--- | :--- | :--- |
| **`cls`** | `(col = 0, alpha = 1.0)` | `nil` | 仮想画面全体またはアクティブなサーフェス（`clip` 指定中はクリッピング領域内）を指定したパレット色 `col`・不透明度 `alpha` でクリアします。`cls(nil)` または `alpha = 0.0` で完全透明 `(0, 0, 0, 0)` にクリアできます（`render_to` 内のライトマップや破壊可能地形の初期化に最適）。 |
| **`camera`** | `(x = 0, y = 0)` | `nil` | カメラオフセットを `(x, y)` に設定し、以降のすべての描画座標から `(x, y)` を減算します。引数なしで `camera()` と呼ぶと `(0, 0)` にリセットします。 |
| **`clip`** | `(x = nil, y = nil, w = nil, h = nil)` | `nil` | 画面座標系の矩形 `(x, y, w, h)` の内側のみに描画を制限（クリッピング）します。引数なしで `clip()` と呼ぶとクリッピングを解除します。 |
| **`blend`** | `(mode = :normal)` | `nil` | 以降の描画のブレンドモードを切り替えます。`:normal`（通常、デフォルト）、`:add`（加算合成：光・炎・花火など）、`:mul` / `:multiply`（乗算合成：影・暗闇・環境光など）、`:erase`（消しゴム・くり抜き合成：`:gpu` サーフェスでは `Dst * (1 - SrcAlpha)` で穴を開け、`:pixel` サーフェスでは `alpha >= 0.5` のピクセルを透明化）を指定できます。引数なしまたは `nil` で `:normal` に戻ります。 |
| **`pal`** | `(c0 = nil, c1 = nil)` | `nil` | パレット色 `c0` を `c1` に置き換えて以降の図形・テキスト・スプライトを描画します。16要素の配列 `pal([c0, c1, ...])` で一括設定も可能。`pal(c0, "#RRGGBB")` や `pal(c0, r, g, b)` で指定色番号のRGB値を動的に変更することもできます。引数なしで `pal()` と呼ぶとパレット置換、`palt`、および動的RGB変更をリセットします。 |
| **`pal_bank`** | `(id = 0)` | `nil` | 以降の図形描画やテキスト描画で使用するパレットバンクを `id` に切り替えます（`@PALETTE <id>` で定義されたRGBテーブルを適用）。引数なしで `pal_bank()` または `pal_bank(0)` と呼ぶとシステム標準パレット（PICO-8 16色）に戻します。なお、`spr_bank(id)` を呼び出した際も、同番号の `@PALETTE id` が定義されていれば自動的にパレットが連動します。 |
| **`spr_bank`** | `(id = 0)` | `nil` | `spr` / `spr_ext` / `spr_clip` が参照するスプライトバンクを `id` に切り替えます（省略時 `0`）。同番号の `@PALETTE <id>` が定義されている場合は、描画パレットバンクも自動的に連動して切り替わります。 |
| **`map_bank`** | `(id = 0)` | `nil` | `map` 描画時にタイルIDの参照先として使用するスプライトバンクを `id` に切り替えます（省略時 `0`）。 |
| **`palt`** | `(col = nil, t = true)` | `nil` | スプライト描画時にパレット色 `col` を透明（`t = true`）または不透明（`t = false`）として扱うか設定します。引数なしで `palt()` と呼ぶとリセットします（元から透明な `.` ピクセルは常に透明）。 |
| **`pset`** | `(x = 0, y = 0, col = 7, alpha = 1.0)` | `nil` | 座標 `(x, y)` に色 `col` で `1 × 1` ピクセルの点を描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`line`** | `(x0 = 0, y0 = 0, x1 = 0, y1 = 0, col = 7, width = 1, alpha = 1.0)` | `nil` | 始点 `(x0, y0)` から終点 `(x1, y1)` まで直線を色 `col` で描画します。`width <= 1` はブレゼンハム `1px`、`width >= 2` は丸端点カプセル形状の太線として重複ピクセルなしで描画されます。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`polyline`** | `(points, col = 7, width = 1, alpha = 1.0)` | `nil` | 頂点配列 `points`（`[[x0, y0], [x1, y1], ...]` またはフラット配列 `[x0, y0, x1, y1, ...]`）を結ぶ連続線分を太さ `width`・色 `col` で重複ピクセルなしに描画します。 |
| **`rect`** | `(x = 0, y = 0, w = 16, h = 16, col = 7, width = 1, alpha = 1.0)` | `nil` | 左上座標 `(x, y)` から幅 `w`、高さ `h` の枠線のみの矩形を太さ `width`（内側基準・直角・重複なし）・色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`rectfill`** | `(x = 0, y = 0, w = 16, h = 16, col = 7, alpha = 1.0)` | `nil` | 左上座標 `(x, y)` から幅 `w`、高さ `h` の塗りつぶし矩形を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`circ`** / **`circle`** | `(x = 0, y = 0, r = 4, col = 7, alpha = 1.0)` | `nil` | 中心 `(x, y)`、半径 `r` の枠線のみの円（太さ `1px`、ドット対称）を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`circfill`** / **`circlefill`** | `(x = 0, y = 0, r = 4, col = 7, alpha = 1.0)` | `nil` | 中心 `(x, y)`、半径 `r` の塗りつぶし円を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`oval`** / **`ellipse`** | `(x = 0, y = 0, rx = 6, ry = 4, col = 7, alpha = 1.0)` | `nil` | 中心 `(x, y)`、水平半径 `rx`、垂直半径 `ry` の枠線のみの楕円（太さ `1px`、ドット対称）を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`ovalfill`** / **`ellipsefill`** | `(x = 0, y = 0, rx = 6, ry = 4, col = 7, alpha = 1.0)` | `nil` | 中心 `(x, y)`、水平半径 `rx`、垂直半径 `ry` の塗りつぶし楕円を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`tri`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 4, y2 = 8, col = 7, width = 1, alpha = 1.0)` | `nil` | 3頂点 `(x0, y0)`, `(x1, y1)`, `(x2, y2)` を結ぶ枠線のみの三角形を太さ `width`・色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`trifill`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 4, y2 = 8, col = 7, alpha = 1.0)` | `nil` | 3頂点 `(x0, y0)`, `(x1, y1)`, `(x2, y2)` で囲まれた塗りつぶし三角形を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`quad`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 8, y2 = 8, x3 = 0, y3 = 8, col = 7, width = 1, alpha = 1.0)` | `nil` | 4頂点を結ぶ枠線のみの四角形を太さ `width`・色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`quadfill`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 8, y2 = 8, x3 = 0, y3 = 8, col = 7, alpha = 1.0)` | `nil` | 4頂点で囲まれた塗りつぶし四角形（凸・凹対応、シーム・重複なし）を色 `col` で描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`poly`** / **`polygon`** | `(points, col = 7, width = 1, alpha = 1.0)` | `nil` | 頂点配列 `points`（`[[x0, y0], ...]` または `[x0, y0, ...]`）を結ぶ閉じた多角形の枠線を太さ `width`・色 `col` で描画します。 |
| **`polyfill`** / **`polygonfill`** | `(points, col = 7, alpha = 1.0)` | `nil` | 頂点配列 `points`（`[[x0, y0], ...]` または `[x0, y0, ...]`）で囲まれた塗りつぶし多角形（凸・凹対応、重複なし）を色 `col` で描画します。 |
| **`spr_id`** | `(name, frame = 0, loop = true)` | `Integer` | スプライト名（`Symbol` または `String`、あるいは整数ID）とフレーム番号から、割り当てられたスロットIDを高速に解決します。`frame` は整数または小数。`loop = true`（デフォルト）時はループ再生、`loop = false` 時は最終フレームでクランプ（停止）します。 |
| **`spr`** | `(id, x = 0, y = 0, flip_x = false, pal = nil, rotate = 0.0, scale = 1.0, alpha = 1.0)` | `nil` | スプライト番号 `id`（整数、`spr_id` の戻り値）、スプライト名（`Symbol`）、または絵文字・スプライト名（`String`）を座標 `(x, y)` に描画します。`flip_x` で左右反転、`pal`（整数または `nil`）で一時パレットスワップ、`rotate`（度数法）で回転、`scale` で拡大縮小、`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。上下反転（`flip_y`）が必要な場合は `spr_ex` を使用してください。 |
| **`spr_ext`** / **`spr_ex`** / **`spr_rot`** | `(id, x = 0, y = 0, rot = 0, scale_x = 1.0, scale_y = nil, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)` | `nil` | 回転・拡大縮小・上下反転・パレットスワップ・不透明度を指定して描画します。`scale_y` を省略（`nil`）した場合は等倍スケーリング、別々に指定した場合は縦横独立スケーリング（Squash & Stretch）が行われます。回転・スケーリングはスプライトの中心ピボット基準です。 |
| **`spr_clip`** | `(id, x, y, u, v, w, h, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)` | `nil` | 指定したスプライト `id`（整数、`Symbol`、`String`）の左上原点を `(0, 0)` とみなし、ローカル座標 `(u, v)` から幅 `w` × 高さ `h` ピクセルを切り抜いて画面座標 `(x, y)` に描画します。`alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`blt`** | `(x = 0, y = 0, bank = 0, u = 0, v = 0, w = 16, h = 16, rotate = 0, scale = 1.0, pal = nil, alpha = 1.0)` | `nil` | バンク `bank` の矩形領域 `(u, v, w, h)` を画面座標 `(x, y)` にピクセル転送描画します。第3引数 `bank` にはバンク番号（整数）のほか、スプライト名（`Symbol`、例: `:hero`）を渡すこともでき、その場合は該当スプライトの左上を原点とするローカル切り抜きとして動作します。`w` や `h` に負の値を指定すると反転します。第10引数 `pal` でパレットスワップ、第11引数 `alpha`（`0.0`〜`1.0`）で不透明度を指定できます。 |
| **`map`** | `([layer,] cel_x = 0, cel_y = 0, sx = 0, sy = 0, cel_w = map.width, cel_h = map.height, bank = nil)` | `nil` | タイルマップのセル `(cel_x, cel_y)` から幅 `cel_w` × 高さ `cel_h` セル分の領域を、画面（ワールド）座標 `(sx, sy)` を左上基準として一括描画します（`1セル = 16 × 16`px、空マスはスキップ、タイル番号 `0` も有効なタイルとして描画されます）。第1引数にマップ名（`Symbol` または `String`、例: `map(:bg_layer)`）を渡すと、カレントマップを切り替えずに指定レイヤーを直接描画します（未定義マップ名は `ArgumentError`）。画面外セルは事前カリングによりスキップされます。 |
| **`map_use`** / **`use_map`** | `(name = :default)` | `nil` | `mget` / `mset` / `mdel` / `mclear` / `map` 等が操作するカレントマップを切り替えます（`Symbol` または `String`、`nil` で `:default`）。未定義のマップ名は `ArgumentError`（`:default` は `@MAP` 未定義でも空マップとして切り替え可能）。 |
| **`map_reset`** | `(name = nil)` | `nil` | `mset` / `mdel` 等で実行中に変更されたセルを初期 `@MAP` 定義の状態へ復元します。`name = nil`（省略時）はカレントマップ、`:all` 指定時は全マップ、特定マップ名指定時はそのマップのみを初期化します（未定義マップ名は `ArgumentError`）。 |
| **`map_size`** | `(name = nil)` | `[width, height]` | 指定マップ（`nil` でカレントマップ）のサイズ `[width, height]` を返します（空マップは `[0, 0]`、未定義マップ名は `ArgumentError`）。 |
| **`mget`** | `(cel_x = 0, cel_y = 0)` | `Integer` / `nil` | カレントマップ上のセル `(cel_x, cel_y)` に配置されているタイル番号（スプライトID）を返します。未設定セルまたは消去済みマスは **`nil`** を返します。`if mget(x, y) == spr_id(:wall)` のように判定可能です。 |
| **`mset`** | `(cel_x = 0, cel_y = 0, val = nil)` | `nil` | カレントマップ上のセル `(cel_x, cel_y)` のタイル番号を設定します。`val` には整数IDのほか、スプライト名（`Symbol`、例: `:wall`）や1文字エイリアス（例: `"#"`）も指定可能です。`val` に `nil` を渡す（または第3引数を省略する）と該当セルを消去（空マス化）します。 |
| **`mdel`** / **`mclear`** | `(cel_x = 0, cel_y = 0)` | `nil` | カレントマップ上のセル `(cel_x, cel_y)` に配置されているタイルを消去します（`mset(cel_x, cel_y, nil)` と同等）。 |
| **`mfind`** | `(tile_or_sym, name = nil)` | `Array` | 指定マップ（`nil` でカレントマップ）内で、指定された整数タイルID・スプライト名 `Symbol`（`:wall`, `:spawn` 等）・1文字エイリアスに一致する全セルの座標配列 `[[x, y], ...]` を `y` 昇順 → `x` 昇順で返します。 |
| **`map_objects`** / **`objects`** | `(filter_type = nil, name = nil)` | `Array` | 指定マップ（`nil` でカレントマップ）に紐づく `@OBJECTS` の配列（各要素は `{type: :enemy, x: 64, y: 80, ...}` の Hash、`:type` の値は **`Symbol`**）を返します。`filter_type`（`Symbol` または `String`、`nil` で全件）指定時は `type` が一致するオブジェクトのみ返します。 |
| **`print_text`** | `(text = "", x = 0, y = 0, col = 7, size = nil, alpha = 1.0, align = :left, outline = nil, shadow = nil)` | `nil` | 文字列 `text` を座標 `(x, y)` 基準、色 `col` の 1-bit ドット絵フォント（ASCII: `6×8`px、日本語全角・漢字: 美咲フォント `8×8`px、半角カナ: `4×8`px）でくっきり描画します。`size` 省略時（`nil`）は解像度によらずデフォルト `8`px で描画されます（`config(text_size: 16)` で全体のデフォルトを `16`px に変更可）。`size` で個別に `8` または `16`、`alpha`（`0.0`〜`1.0`、`nil` で `1.0`）、`align`（`:left` / `:center` / `:right`、複数行時は行ごとに整列）、`outline`（4近傍フチ取り色番号、`nil` で無効）、`shadow`（右下 `(+1, +1)` 影色番号、`nil` で無効）を位置引数で指定できます。 |
| **`text_width`** | `(text = "", size = nil)` | `Integer` | 文字列 `text` の描画幅（ピクセル単位の整数）を返します。ASCII・全角・半角カナ・絵文字の混在や `\n` を含む複数行（最大行幅）に対応し、`size` 省略時は `config(text_size: ...)` のデフォルトサイズに従います。 |
| **`text_height`** | `(text = "", size = nil)` | `Integer` | 文字列 `text` の描画高さ（ピクセル単位の整数：`行数 × 8` または `行数 × 16`、空文字列は `0`）を返します。 |



### 2.3 入力API

| メソッド | 引数とデフォルト値 | 戻り値 | 説明 |
| :--- | :--- | :--- | :--- |
| **`btn`** | `(id, player = 0)` | `true` / `false` | 指定したボタン `id`（方向 `:left`/`:right`/`:up`/`:down`、アクション `1`/`2`、マウス `:mouse_l`/`:mouse_r`/`:mouse_m`、個別キー `:key_a` 等）が現在押されているかどうかを返します。未定義の指定や引数なし、`1`/`2` 以外の整数を渡すと `ArgumentError` が発生します。第2引数 `player`（`0`〜`3`、省略時 `0`）でプレイヤー番号を指定でき、ゲームパッド 2 台以上接続時は `0` が 1P キーボード＋パッド1、`1` が 2P キーボード（`I/J/K/L` + `U/O`）＋パッド2、`2`〜`3` がパッド3〜4に対応します。ゲームパッドが **1 台だけ** 接続されている環境で `player >= 1` が呼ばれた場合は、先に仮想パッド（矢印 + `Z`/`X` またはパッド1）を押した側を自動的におもな `player 0`、もう片方を `player 1` に分離します。 |
| **`btnp`** | `(id, player = 0)` | `true` / `false` | 指定したボタン `id`（および `player`）が「前のフレームでは押されておらず、現在のフレームで新しく押された瞬間（エッジ）」のみ `true` を返します。シーン遷移やメニュー選択、ポーズ画面のチャタリング防止に最適です。 |
| **`gamepad_count`** | `()` | `Integer` | 現在接続されている物理ゲームパッドの台数（`0`〜`4`）を返します。 |
| **`mouse_x`** | `()` | `Integer` | 仮想スクリーン座標系における現在のマウス X 座標を返します。 |
| **`mouse_y`** | `()` | `Integer` | 仮想スクリーン座標系における現在のマウス Y 座標を返します。 |
| **`mouse_wheel`** | `()` | `Float` | 現在のフレームにおけるマウスホイールの縦方向スクロール量を返します（上回転が正、下回転が負、無操作時は `0.0`）。 |
| **`show_mouse`** / **`show_cursor`** | `(visible = true)` | `nil` | OS 標準マウスカーソルの表示（`true`）／非表示（`false`）を切り替えます。 |

#### ボタンIDとキー割り当て

| 指定 (`id`) | 区分 | 用途 | 対応キーボード / ゲームパッド / マウス入力 |
| :---: | :---: | :--- | :--- |
| **`:left`** | 方向 | 左 (Left) | `← (Left)` / 2P: `J` / パッド D-Pad左・左スティック |
| **`:right`** | 方向 | 右 (Right) | `→ (Right)` / 2P: `L` / パッド D-Pad右・左スティック |
| **`:up`** | 方向 | 上 (Up) | `↑ (Up)` / 2P: `I` / パッド D-Pad上・左スティック |
| **`:down`** | 方向 | 下 (Down) | `↓ (Down)` / 2P: `K` / パッド D-Pad下・左スティック |
| **`1`** | アクション | ボタン1 (Action 1) | `Z` / 2P: `U` / パッド `South` (XInput `A`) / Web `buttons[0]` |
| **`2`** | アクション | ボタン2 (Action 2) | `X` / 2P: `O` / パッド `East` (XInput `B`) / Web `buttons[1]` |
| **`:mouse_l`** | マウス | マウス左ボタン | マウス左クリック（別名 `:mouse_left`, `:mouse_1`, `:click`, `:lclick`） |
| **`:mouse_r`** | マウス | マウス右ボタン | マウス右クリック（別名 `:mouse_right`, `:mouse_2`, `:rclick`） |
| **`:mouse_m`** | マウス | マウス中ボタン | マウス中クリック（別名 `:mouse_middle`, `:mouse_3`, `:mclick`） |
| **`:key_a`〜`:key_z` / `:key_0`〜`:key_9`** | 個別キー | エディタ・デバッグ用 | 対応する英数字キー（1文字 `:a` や数字 `"1"` は不可、`:key_` 必須） |
| **`:space`, `:enter`, `:ctrl` 等** | 特殊キー | 補助・UI操作 | `Space` (`:space` / `:key_space`), `Enter` (`:enter` / `:return` / `:key_enter`), `Tab`, `Esc`, `F1`〜`F12` 等 |

> [!NOTE]
> 将来 4 ボタンに拡張する際はアクションボタンとして整数 `3`, `4` を追加予定です。現時点では `1`, `2` 以外の整数（`0` や `3` 以上）を渡すと `ArgumentError` が発生します。

### 2.4 システム設定（`config`）・実行時引数・リスタートAPI

| メソッド / 定数 | 引数とデフォルト値 | 戻り値 / 型 | 説明 |
| :--- | :--- | :--- | :--- |
| **`config`** | `(opts)` | `nil` | 仮想画面解像度・表示倍率・フォントサイズ・タイトル・標準パレット・セーブID等のエンジン設定を行います（通常はスクリプト冒頭のトップレベルで呼び出します）。対応キーは下表を参照してください。 |
| **`fps`** | `()` | `Integer` | 現在のフレームレート（FPS）を返します。 |
| **`wasm?`** | `()` | `true` / `false` | WebAssembly（ブラウザ）環境で実行中なら `true`、ネイティブ環境なら `false` を返します。 |
| **`restart`** / **`reset`** | `()` | `nil` | ゲームを先頭からリスタートし、シーン状態、グローバル変数やタイルマップ、再生音を初期状態に初期化します（起動時引数は維持されます）。 |
| **`arg`** | `(key, default = nil)` | `default` の型に応じた値 | CLI の `-a key=val` / `--arg key=val`（`=val` 省略時は `"1"`）または `<script.rb>` 直後の `key=val` 引数を取得します。`key` は `:stage` / `"stage"` のどちらでも指定でき、未指定時は `default` をそのまま返します。 |
| **`ARGS`** | 定数 | `Hash` (`Symbol => String`) | パース済み実行時引数の Hash 定数です（例: `{ stage: "4", god: "1" }`）。 |
| **`ARGV`** / **`$ARGV`** | 定数 / グローバル変数 | `Array<String>` | `<script.rb>` より後ろに渡された位置引数の文字列配列です。 |
| **`rand`** | `(max_or_range = nil)` | `Float` / `Integer` | 乱数を生成します（引数なし: `0.0...1.0`、整数 `max`: `0...max`、範囲 `min..max`: 範囲内の整数。`Random.rand` も利用可、`--seed` 決定論的リプレイ対応）。 |
| **`srand`** | `(seed = nil)` | `nil` | 乱数シードを設定します（`Random.srand` も利用可、`nil` で現在時刻から初期化）。 |
| **`trace`** | `(hash)` | `nil` | `--trace` 指定時のみ、そのフレームの任意状態（`Hash`）を記録します（通常実行時はゼロ負荷 no-op）。 |
| **`trace_event`** | `(name, data = nil)` | `nil` | `--trace` 指定時のみ、`:clear` / `:hit` 等のイベント名と付随データを記録します（通常実行時はゼロ負荷 no-op）。 |

#### `config(opts)` の対応キー一覧

| キー | 型 | デフォルト値 | 説明 |
| :--- | :--- | :--- | :--- |
| **`width`** | `Integer` | `256` | 仮想画面の横解像度（ピクセル）。 |
| **`height`** | `Integer` | `256` | 仮想画面の縦解像度（ピクセル）。 |
| **`scale`** | `Float` | `2.0` | 初期ウィンドウの表示倍率（ウィンドウサイズは `width * scale` × `height * scale`）。 |
| **`sprite_scale`** | `Float` | `1.0` | `spr` / `spr_ext` / `map` 等のデフォルト描画倍率。 |
| **`text_size`** | `Integer` | `8`（内部値 `0`） | `print_text` / `text_width` / `text_height` のデフォルト文字サイズ。`16` 指定時のみ 16px 東雲ゴシック、それ以外（省略時含む）は 8px 美咲ゴシックを使用します。 |
| **`title`** | `String` | `"Usakame Retro Engine"` | ウィンドウタイトルおよび Web エクスポート時のページタイトル。 |
| **`show_fps`** / **`fps`** | `Boolean` | `false` | `true` にすると画面右下に FPS を常時表示します（実行中は `F3` キーで切り替え可能）。 |
| **`palette`** / **`pal`** | `Integer` | `0` | 起動時に適用するカラーパレットバンク番号（`@PALETTE <id>` を適用、`0` は標準 PICO-8 16色）。 |
| **`save_id`** | `String` / `Symbol` / `nil` | `nil` | 永続セーブデータ（`save_set` / `save_get`）用のゲーム識別子。`save_salt` とセットで指定します。 |
| **`save_salt`** | `String` / `Symbol` / `nil` | `nil` | 永続セーブデータ用の衝突防止・互換バージョン管理ソルト文字列。`save_id` とセットで指定します。 |
| **`pad`** | `Boolean` / `nil` | `nil` | Web 実行時（`uk browser` / `uk export web`）の仮想ゲームパッド初期表示ヒント。`false` でタッチ端末でも初期非表示（タップ／マウス専用ゲーム向け、`[PAD]` ボタンでいつでも表示可能）、`true` で常に初期表示、`nil`（省略時）でタッチ端末のみ自動表示します（CLI `--pad` や URL クエリ `?pad=1` / `?pad=0` が優先されます）。 |

```ruby
config(
  width: 320,
  height: 240,
  scale: 2.0,
  sprite_scale: 1.0,
  text_size: 8,
  title: "My Game",
  show_fps: false,
  palette: 0,
  save_id: "my_game",
  save_salt: "a3f8c21d"
)
```

#### `arg(key, default = nil)` の自動型変換ルール
引数が指定されている場合、`default` の型に合わせて自動的に変換して返します（ホットリロードや `restart` 時も引数は維持されます）。
* `Integer`（例: `arg(:stage, 1)`）→ 整数へ変換（不正数値時は `default` を返す）
* `Float`（例: `arg(:speed, 1.5)`）→ 浮動小数点数へ変換（不正数値時は `default` を返す）
* `Symbol`（例: `arg(:scene, :title)`）→ 先頭 `:` を除いて `Symbol` 化（`scene=boss` → `:boss`）
* `true` / `false`（例: `arg(:god, false)`）→ `"1"`, `"true"`, `"yes"`, `"on"` は `true`、`"0"`, `"false"`, `"no"`, `"off"`, `""` は `false`（それ以外は `default`）
* `String` または `default == nil`（例: `arg(:name, "P1")`, `arg(:mode)`）→ `String`（未指定時は `default` または `nil`）

```ruby
# CLI 例:
#   uk run game.rb --arg stage=4 --arg god
#   uk run game.rb stage=4 scene=boss -s -f 60
#   uk check game.rb stage=4 -a god
$start_stage = arg(:stage, 1)       # => 4 (Integer)
$god_mode    = arg(:god, false)     # => true (Boolean)
$init_scene  = arg(:scene, :title)  # => :boss (Symbol)
```

### 2.5 ホットリロードとリスタート

* `uk run` または `uk browser` 実行中にスクリプトファイルを保存すると、自動的にホットリロードが行われます。
* **オブジェクト指向シーン（`run Scene.new`）のホットリロード**:
  * スクリプト保存時、現在動作しているシーンのインスタンスおよびそのインスタンス変数（`@x`, `@y` 等）は破棄されずそのまま維持されます。
  * スクリプト全体の再評価中に実行されるトップレベルの `run(Scene.new)`（初期化）呼び出しは自動的に無視され、更新された新しいクラス定義（`update`, `draw` などのメソッド定義）のみが実行中のインスタンスへシームレスに再バインドされます。
  * 通常フレームの `update` 処理内で `run(NextScene.new)` が呼ばれた場合は、通常通り新しいシーンへ遷移します。
* **グローバル変数とタイルマップ**:
  * `$x`, `$y`, `$score` などの**グローバル変数**および `mset` による実行時のタイルマップ変更も、ホットリロード後に状態が維持されます。
  * ただし、スクリプト先頭でのグローバル変数の初期値代入コードや `__END__` 内の `@MAP` 定義そのものを書き換えた場合は、ホットリロード時も新しい初期値で上書きされます。
* **先頭からやり直す（リスタート）**:
  * ショートカットキー **`F5`** または **`Ctrl+R`**（macOS: **`Cmd+R`**）を押すと、現在のシーンやグローバル変数、タイルマップ、再生音を完全に破棄・初期化し、スクリプトを先頭からやり直すことができます。
  * スクリプト内から **`restart`**（または **`reset`**）API を呼び出してゲームを先頭からリスタートすることも可能です。

### 2.6 デバッグ機能とショートカット

* **`F3` キー**: 画面右下に現在の **FPS 値（フレームレート）** を表示・非表示切り替え。
* **`F5` / `Ctrl+R`（macOS: `Cmd+R`）**: ゲームを**先頭からリスタート**（初期化）。
* **`F8` キー**: **GIF録画の開始地点をリセット**。リングバッファをクリアし、この瞬間から最大10秒間の録画を開始します。
* **`F9` キー（または `Shift+F12`）**: **アニメーションGIFを保存**。直近最大10秒間（または直前に `F8` を押した時点から現在まで）の画面を 30FPS アニメーションGIFとして `screenshots/screenshot_XXX.gif` に連番保存します。
* **`F12` キー**: 現在の画面を**スクリーンショット撮影**。`screenshots/screenshot_XXX.png` にピクセルパーフェクトな PNG 形式（ウィンドウ倍率に応じたスケール）で連番保存されます。
* **CLIからの自動撮影**:
  * `uk run game.rb -s [out.png] -f 60` で指定フレーム経過後に PNG スクリーンショットを自動保存して終了します（出力パス省略時は `screenshots/screenshot_001.png` の空き連番へ保存）。
  * `uk run game.rb --gif [out.gif] -f 180 --start-frame 30 -g` で指定フレーム区間（30FPS換算）のアニメーション GIF を自動録画して終了します（パス省略時は `screenshots/screenshot_001.gif` の空き連番へ保存、`-g` でガチャキー自動連打も併用可能）。
  * `uk run game.rb --strip [out.png] --frames 60..240 --step 15` で指定区間の画面を `--step` フレーム間隔（デフォルト `15`、`--frames` 省略時は `120`）でキャプチャし、各コマにフレーム番号ラベル（`#60`, `#75` 等）を付けたグリッド状のコンタクトシート PNG を 1 枚に合成して終了します（出力パス省略時は `screenshots/<stem>_strip_001.png` の空き連番へ保存）。
  * `uk run game.rb --capture-on boss_spawn,upgrade [-f 600] [--strip [out.png] [--capture-pad 2]]` で `trace_event(:name)` が初回発火したフレームの仮想画面を自動撮影します（通常時は `screenshots/<stem>_event_<name>_f<frame>.png` に保存、`--strip` 併用時は各発火フレームとその前後 `--capture-pad` フレーム（デフォルト `2`、計 `2N+1` フレーム、`0` で発火フレームのみ）を 1 枚のコンタクトシート PNG に合成）。全対象イベント（および事後パディングフレーム）を撮影するか上限フレーム（デフォルト `600`）に達すると自動終了します。
  * `uk check` / `uk run` ともに `--inputs <play.json>`（`frame` / `frames` 単位の `btns`, `mouse`, `click` 指定による決定論的入力再生）、`--seed <N>`（乱数シード固定、`--inputs` 指定時は未指定でも固定シード初期化）、`--trace <trace.json>`（`trace()` / `trace_event()` / `--trace-vars px,py,hp` / `--trace-vars @px,@py,@hp` のフレーム履歴 JSON 出力。`@` 付き変数名はアクティブな `current_scene` のインスタンス変数を自動サンプリング）を併用できます。
  * `uk run game.rb --record [play.json] [--seed <N>]` を指定すると、人間プレイのボタン・マウス入力と使用シードを自動ランレングス圧縮（連続フレームは `"frames": "12..28"`、単発は `"frame": 10`、無入力省略）し、`--inputs` でそのまま再生可能な JSON として保存します（パス省略時は `screenshots/<stem>_record_001.json` へ自動連番保存。ウィンドウを閉じるか `F10` キーで保存、`--inputs` との同時指定は不可）。
  * `uk check game.rb --stats`（`--gacha` / `--inputs` / `--arg` と併用可）を指定すると、シーン／ステージ別の滞在フレーム数、`trace_event` 回数、初回死亡フレーム（`trace_event(:dead)` 初回発火時の `time_to_first_death`）、1フレームあたりの `spr` 描画数・SFX 発火数・Idle 率を標準出力へサマリ出力します。また、スクリプトに `def uk_verify_once` / `def uk_verify` / `def check_balance` を定義しておくと `uk check` 時に自動実行され、例外または `false` を返した場合に検証失敗として検出できます（`uk_verify_once` は `--seeds` 実行時に先頭シードのみ 1 回実行され、BFS ソルバー等の重い静的検証の重複を回避できます）。引数を 1 つ取る形式（`def uk_verify(scene)` / `def check_balance(scene)` / `def uk_verify_once(scene)`）にすると、`current_scene`（未設定時は `nil`）が自動で渡されます。
  * `uk check game.rb --seeds <spec> [--jobs <N|auto>] [--no-draw] [--stats] [--stop-on-event <ev1,ev2,...>]` を指定すると、単一プロセス内でスクリプトを 1 回だけコンパイルしたうえで複数シード（`1..20` / `1..=20` / `1,2,5`、`--seed` との同時指定は不可）を実行し、全シードのフレーム数・Idle 率・`time_to_first_death`（`dead_seeds` 比率付き）・`trace_event` 回数・検証フック返却 Hash 数値項目の **mean / min / max / median** を集約出力します。`--jobs N`（`-j N` / `--jobs auto`）でシードをマルチスレッド並列実行でき（スレッド独立の決定論 PRNG により `--jobs 1` と同一結果を保証）、`--no-draw` 併用時は `draw` をスキップして高速実行します（描画依存メトリクスは `N/A (no-draw)` 表記）。また、`--stop-on-event clear,dead`（`uk check` 単発でも可）を指定すると、該当の `trace_event(:name)` が発火したフレームでその実行／シードを即座に打ち切り（後処理の検証フックや `--trace` / `--stats` 集計はそのまま実行）、`frames` 統計に実際の決着までの実行フレーム数を記録します。

### 2.7 背景描画 API（`bg` / `@BG`）

手前のドット絵スプライトを引き立てるための高解像度背景・プリセット背景描画機能です。

* **`bg(id_or_name, x = 0, y = 0, **opts)`**:
  * 指定したプリセット背景（`:sky` など）または `__END__` 内の `@BG` 画像を描画します。
  * キーワード引数（`{}` なし・あり両対応）で多彩な演出を指定できます。

| オプション | 型 / デフォルト | 説明 |
| :--- | :--- | :--- |
| `x`, `y` | `Float` / `0.0` | 描画オフセット位置 |
| `scale` | `Float` / `1.0` | 拡大率（明示指定時は `fit` 未指定の自動スケーリングより優先） |
| `fit` | `Symbol` / `:auto` | 自動スケーリング方法。<br>・`:auto`（デフォルト）：仮想解像度が `256x256` のときは等倍（`1.0`）、`640x480` などそれ以外の解像度では `:screen` と同様に画面全体を覆うよう自動拡大<br>・`:screen`（または `true`）：画面全体を隙間なく覆うよう自動拡大（`loop_x` / `mirror_x` 併用時は高さ基準、`loop_y` / `mirror_y` のみ併用時は幅基準）<br>・`:cover`：ループ有無に関わらず画面全体を覆う（`max(screen_w / tex_w, screen_h / tex_h)`）<br>・`:contain`：アスペクト比を保ち画面内に収める（`min(screen_w / tex_w, screen_h / tex_h)`）<br>・`:height` / `:width`：画面の高さ / 幅に合わせてスケーリング<br>・`:none`（または `false`）：自動スケーリングを無効化し、`scale` の値で描画 |
| `dim` | `Float` / `0.0` | 暗さ（`0.0`〜`1.0`）。`0.3`〜`0.5` にすると手前のスプライトがくっきり引き立ちます |
| `alpha` | `Float` / `1.0` | 不透明度（`0.0`〜`1.0`） |
| `tint` | `String` / `Array` / `Integer` | 乗算ティント色（`"#FFB078"`, `[255, 180, 120]`, パレット番号） |
| `filter` | `Symbol` / `:linear` | 補間モード（`:linear` または `:nearest`） |
| `scroll_x`, `scroll_y` | `Float` / `0.0` | スクロール量（視差スクロール用） |
| `loop_x`, `loop_y` | `Bool` / `false` | 横方向 / 縦方向のシームレスループ描画 |
| `mirror_x`, `mirror_y` | `Bool` / `false` | 横方向 / 縦方向の鏡面反転ループ描画（継ぎ目のない画像以外でも違和感なく連続） |

* **内蔵プリセット（厳選 8 種・事前定義不要で即利用可能）**:
  * `:sky` — 青空と雲（`tint` で夕焼け風にも応用可）
  * `:mountain` — 連なる山脈
  * `:forest` — 深い森と木漏れ日
  * `:cave` — 地下洞窟・鍾乳洞
  * `:city` — 都市・ビルの夜景
  * `:space` — 深宇宙・星雲・星団（上下左右シームレス、縦/横STG両対応）
  * `:cyber` — 遠近ネオングリッド（SF・ボス戦向け）
  * `:training`（エイリアス `:checker`）— トレモ用市松模様グリッド（上下左右シームレス）

* **外部画像定義（`@BG`）**:
  * `__END__` 以降に `@BG :name path/to/image.png`（PNG/JPEG等）と記述することで独自の背景画像を読み込めます。
  * `uk bundle` / `uk browser` ビルド時には自動的に Base64 インライン化されるため、単一バイナリやブラウザ上でもそのまま動作します。

```ruby
def draw
  cls(0)
  # プリセット背景を暗めにして手前のキャラを引き立てつつ、カメラに合わせて視差スクロール
  bg(:mountain, dim: 0.35, scroll_x: $cam_x * 0.25, mirror_x: true)
  camera($cam_x, 0)
  spr(:player, $px, $py)
end
```

---

### 2.8 永続セーブデータ API（`save_set` / `save_get`）

ハイスコア、クリア状況、設定値、ゴースト座標列などをデスクトップ（OS標準データディレクトリ内の JSON ファイル）および Web（ブラウザの `localStorage`）へ永続保存するための API です。

#### 事前設定（必須）
セーブ API を利用するには、`config(...)` で **`save_id`** と **`save_salt`** の両方を指定する必要があります。未設定のまま `save_set` / `save_get` 等を呼び出すと実行時エラーになります。

* `save_id`: ゲームを識別する文字列（例：`"my_game"`）
* `save_salt`: 他ゲームとの衝突防止・セーブ互換バージョン管理用のソルト文字列（例：`"a3f8c21d"`）

補助コマンド `uk save-init [script.rb]` を使うと、`config(...)` への `save_id` / ランダム `save_salt` の追記や、`--rotate` によるソルト更新を自動で行えます。

```ruby
config(
  title: "My Game",
  save_id: "my_game",
  save_salt: "a3f8c21d"
)
```

#### API 一覧
* **`save_set(key, val)`**: `key`（`String` または `Symbol`）に `val` を保存します。
  * 対応型：`Integer`, `Float`, `String`, `Symbol`, `true` / `false`, `nil`, `Array`, `Hash`（ネスト可）。
  * 値が変化した場合のみフレーム末に自動で永続化されます。
* **`save_get(key, default = nil)`**: `key` の値を取得します。未登録時は `default`（省略時は `nil`）を返します（`Hash` のキーは `String` として復元されます）。
* **`save_del(key)`**: 指定キーを削除し、削除された場合は `true` を返します。
* **`save_has?(key)`**: 指定キーが存在すれば `true` を返します。
* **`save_keys()`**: 保存されているキー一覧（`Array<String>`）を返します。
* **`save_clear()`**: この `save_id` + `save_salt` のセーブデータをすべて消去します。

> **保存先の目安**
> * **環境変数 `USAKAME_SAVE_DIR` 指定時（優先）**: `<USAKAME_SAVE_DIR>/<save_id>_<save_salt>.json`（空文字・空白のみの場合は無視され、OS 標準ディレクトリを使用します。CI やサンドボックス環境でのテストに便利です）
> * **Windows**: `%APPDATA%\usakame\saves\<save_id>_<save_salt>.json`
> * **macOS**: `~/Library/Application Support/usakame/saves/<save_id>_<save_salt>.json`
> * **Linux**: `~/.local/share/usakame/saves/<save_id>_<save_salt>.json`
> * **WASM（ブラウザ）**: `localStorage` のキー `usakame_save:<save_id>:<save_salt>`
> * **ヘッドレス検証（`uk check`）**: 常にインメモリのみで動作し、実環境のセーブデータは書き換えません。
> * **自動撮影終了モード（`uk run` の `-s` / `--screenshot` / `--gif`）**: `USAKAME_SAVE_DIR` 未指定時は `uk check` と同様にインメモリ動作となり、OS 標準ディレクトリへの書き込みは行いません（永続化したい場合は `USAKAME_SAVE_DIR` を指定してください）。

### 2.9 オフスクリーン描画サーフェス・破壊可能地形 API（`Surface`）

オフスクリーンバッファを作成してライトマップ・永続デカール・視界マスクを描画する **`:gpu` モード** と、CPU 上で高速にピクセル読み書き・破壊可能地形・落下砂・レイキャスト判定を行う **`:pixel` モード** の 2 種類を統一 API で扱えます。

#### サーフェス生成・描画ターゲット制御
| メソッド | 引数とデフォルト値 | 戻り値 | 説明 |
| :--- | :--- | :--- | :--- |
| **`create_surface`** | `(w = nil, h = nil, mode = :gpu)` | `Integer` | 幅 `w` × 高さ `h` の透明なオフスクリーンサーフェスを生成しハンドルIDを返します（`w`, `h` 省略時は仮想画面サイズ）。`mode` は `:gpu`（デフォルト）または `:pixel` を指定できます（最大 64 枚、最大 `2048×2048`）。 |
| **`free_surface`** | `(surf)` | `Boolean` | 指定サーフェスを破棄してメモリを解放します。 |
| **`clear_surface`** | `(surf, col = nil, alpha = 1.0)` | `nil` | ターゲットを切り替えずに指定サーフェスをクリアします（`col = nil` で完全透明）。 |
| **`surface_size`** | `(surf)` | `[w, h]` / `nil` | サーフェスの `[幅, 高さ]` を返します（無効ID時は `nil`）。 |
| **`render_to`** | `(surf) { ... }` | `nil` | ブロック内の描画出力先を `surf` に切り替えます（ネスト可・例外や `break` 発生時も元のターゲットと `camera` / `clip` / `blend` / `pal` を自動復元）。 |
| **`set_target`** | `(surf = nil)` | `nil` | ブロックを使わずに描画先を切り替えます（`nil` でメイン仮想画面へ復帰、フレーム終了時にも自動リセット）。 |
| **`draw_surface`** | `(surf, x = 0, y = 0, alpha = 1.0, blend_mode = nil, **opts)` | `nil` | サーフェスを左上座標 `(x, y)` 基準で合成描画します（ニアレスト補間、`rot:` 指定時は描画矩形の中心ピボットで回転）。位置引数のほか末尾キーワード引数（`alpha:`, `blend:`, `u:`, `v:`, `w:`, `h:`, `scale:`, `scale_x:`, `scale_y:`, `rot:`, `flip_x:`, `flip_y:`, `pal:`）も指定可能です。 |

#### ピクセル取得・破壊可能地形クエリ API（`:pixel` サーフェス向け）
> 透明ピクセルおよび範囲外座標は `mget` と同じく **`nil`**、不透明ピクセルはパレット色番号 **`0`〜`15`** を返します（黒色 `0` も真として判定可能）。

| メソッド | 引数とデフォルト値 | 戻り値 | 説明 |
| :--- | :--- | :--- | :--- |
| **`pget`** | `(x, y, surf = nil)` | `0..15` / `nil` | `surf` 指定時（または `:pixel` サーフェスへの `render_to` / `set_target` 中）に座標 `(x, y)` の色番号を `O(1)` で取得します（メイン画面・`:gpu` サーフェスに対して呼ぶと `RuntimeError`）。 |
| **`surface_pget`** | `(surf, x, y)` | `0..15` / `nil` | `:pixel` サーフェス `surf` のローカル座標 `(x, y)` の色番号を取得します。 |
| **`surface_pset`** | `(surf, x, y, col = nil)` | `nil` | `:pixel` サーフェスの 1 ピクセルを直接書き換えます（`col = nil` で透明化）。 |
| **`surface_swap`** | `(surf, x0, y0, x1, y1)` | `nil` | `:pixel` サーフェス上の 2 ピクセルを 1 回の呼び出しで入れ替えます（落下砂等に最適）。 |
| **`surface_solid?`** | `(surf, x, y, w = 1, h = 1)` | `Boolean` | 矩形 `[x, y, w, h)` 内に非透明ピクセルが 1 つでもあれば `true` を返します。 |
| **`surface_circle_solid?`** | `(surf, cx, cy, r)` | `Boolean` | 中心 `(cx, cy)`・半径 `r` の円内に非透明ピクセルがあれば `true` を返します。 |
| **`surface_raycast`** | `(surf, x0, y0, x1, y1)` | `[hx, hy, col]` / `nil` | 始点 `(x0, y0)` から終点 `(x1, y1)` へ走査し、最初に衝突した非透明ピクセルの `[x, y, col]` を返します。 |
| **`surface_count`** | `(surf, col = nil, x = 0, y = 0, w = nil, h = nil)` | `Integer` | 指定矩形内のピクセル数を集計します（`col = nil` で全非透明ピクセル数、色番号指定で該当色のピクセル数）。 |

---

## 3. グラフィックス仕様

### 3.1 仮想スクリーンとレンダリングパイプライン

1. **オフスクリーン描画**:
   * `draw` 内の描画命令は、すべて `config(width:, height:)` で設定された仮想解像度（デフォルト `256 × 256`）のオフスクリーンレンダーターゲット（`FilterMode::Nearest`）に対して行われます。
2. **ピクセルパーフェクト・スケーリング**:
   * フレーム終端で実ウィンドウ（デフォルト `512 × 512`、`config(scale:)` で変更可能）のサイズを取得し、`scale = min(window_width / screen_width, window_height / screen_height)` でアスペクト比を維持したまま中央に配置（黒帯のレターボックス／ピラーボックス付き）して拡大描画します。

### 3.2 標準16色カラーパレット

色番号 `col` に範囲外の整数（負の数や `16` 以上）を指定した場合、`col % 16`（ユークリッド剰余）によって自動的に `0`〜`15` に丸められます。

| 色番号 | 16進表記 (スプライト用) | 色名 | HEXコード | RGB値 |
| :---: | :---: | :--- | :---: | :--- |
| **0** | `0` | Black | `#000000` | `(0, 0, 0)` |
| **1** | `1` | Dark Blue | `#1D2B53` | `(29, 43, 83)` |
| **2** | `2` | Dark Purple | `#7E2553` | `(126, 37, 83)` |
| **3** | `3` | Dark Green | `#008751` | `(0, 135, 81)` |
| **4** | `4` | Brown | `#AB5236` | `(171, 82, 54)` |
| **5** | `5` | Dark Grey | `#5F574F` | `(95, 87, 79)` |
| **6** | `6` | Light Grey | `#C2C3C7` | `(194, 195, 199)` |
| **7** | `7` | White | `#FFF1E8` | `(255, 241, 232)` |
| **8** | `8` | Red | `#FF004D` | `(255, 0, 77)` |
| **9** | `9` | Orange | `#FFA300` | `(255, 163, 0)` |
| **10** | `A` | Yellow | `#FFEC27` | `(255, 236, 39)` |
| **11** | `B` | Green | `#00E436` | `(0, 228, 54)` |
| **12** | `C` | Blue | `#29ADFF` | `(41, 173, 255)` |
| **13** | `D` | Indigo | `#83769C` | `(131, 118, 156)` |
| **14** | `E` | Pink | `#FF77A8` | `(255, 119, 168)` |
| **15** | `F` | Peach | `#FFCCAA` | `(255, 204, 170)` |

### 3.2.1 カスタムパレット定義（`@PALETTE <id>`）

`__END__` または `.spr` 内に `@PALETTE <id>`（`id` は 1 以上の整数）ブロックを記述することで、独自の16色カラーパレットを定義できます。未指定の色番号は標準PICO-8パレット（`PALETTE_RGBA`）の色が引き継がれます。
※ **パレット0番はシステムパレット（不変のPICO-8標準16色）として予約**されており、ユーザー定義で上書きすることはできません。

```ruby
__END__
# ① グリーン系パレット（パレット1番）
# ピンポイント上書き記法（インデックスは 0..15 または 0..F、コロンまたはスペース区切り）
@PALETTE 1
0: #000000  # 黒フチ
1: #006838  # 深い影の緑
3: #00B858  # 中間の緑
B: #78F878  # ハイライト黄緑
8: #F83800  # 鞍の赤
2: #A81000  # 鞍の影
7: #F8F8F8  # 白

# ② 16色一括指定記法（0番から順に割り当て）
@PALETTE 2
#000000 #1D2B53 #7E2553 #008751 #AB5236 #5F574F #C2C3C7 #FFF1E8
#FF004D #FFA300 #FFEC27 #00E436 #29ADFF #83769C #FF77A8 #FFCCAA
```

* カラーコードは `#RRGGBB`、`#RGB`、`0xRRGGBB` に対応しています。
* ゲーム起動時の標準パレットをカスタムパレットにしたい場合は、`config(palette: 1)` を指定するか、初期化時に `pal_bank(1)` を呼び出します。
* 各スプライト定義時に `@SPRITE <id> pal:<pal_id>` と指定することで、スプライトごとに適用するパレットを自由に紐付けることができます。
* `pal_bank(0)` または `pal_bank()` を呼び出すことで、いつでも確実に元の標準PICO-8パレットに戻すことができます。

### 3.3 スプライト定義フォーマット（絵文字・テキスト・Base64 PNG）

Usakame は用途に応じて以下の4通りのスプライト指定・定義方法を標準サポートしています。

#### 方法1: 標準内蔵の `16 × 16` 絵文字スプライト（定義不要）

エンジン内部に 1,400 種類の `16 × 16` ドット絵風絵文字アトラス（SFC RGB555 減色・1bit透過済み）が内蔵されており、`__END__` 定義なしで直接 `spr` に絵文字を渡して描画できます。また `@SPRITE <id> <emoji>` でスプライト番号に割り当てることも可能です。

```ruby
# 直接描画
spr("🐰", $x, $y, $flip_x)
spr("🐢", 100, 208)
spr("⚔️", 120, 208, false, nil, 45, 1.5) # 45度回転・1.5倍スケール（第5引数は一時パレット pal）

__END__
# スプライト番号に絵文字を割り当てる場合
@SPRITE 10 🍎
```

#### 方法2: PNG画像 / スプライトシートからの Base64 圧縮記法（`@SHEET` / `@PNG` / `@B64`）

外部ペイントツールで作成した PNG 画像（単体スプライトやスプライトシート）を、`uk encode` コマンドで Base64 ブロックに変換してスクリプト末尾に埋め込めます。PNG バイナリの可逆圧縮がそのまま活きるため、数十個のスプライトでも数十行に収まります。

```bash
# 16x16 タイル分割の @SHEET (または 16x16 単体なら @PNG) ブロックを出力
uk encode assets/sheet.png --id 0 --tile 16x16 >> game.rb
```

```ruby
__END__
# スプライトシートを 16x16 タイル単位で分割し、ID 0, 1, 2... に連番登録
@SHEET 0 16x16
iVBORw0KGgoAAAANSUhEUgAAAIAAAACACAYAAADDPmHL...

# 単体 PNG または 16x16 圧縮パレットデータの登録
@PNG 100
iVBORw0KGgoAAAANSUhEUgAAABAAAAAQ...
```

#### 方法3: `__END__` セクションでの名前指定・2次元オートパッキング・アニメーション定義（`@SPRITE`）

スプライトヘッダーでは、明示的な整数ID指定だけでなく、**`:名前`（ラベル）による宣言的定義、複数フレームのアニメーション定義、および2次元オートパッキング**に対応しています。

* **構文フォーマット**:
  ```ruby
  # 1. 従来の明示ID指定（後方互換）
  @SPRITE 4 32x32 pal:1

  # 2. 名前（シンボル）指定 + 絵文字
  @SPRITE :wall 🧱
  @SPRITE :apple 🍎

  # 3. アニメーション（複数絵文字スペース区切り）
  @SPRITE :enemy 👾 💣

  # 4. 可変サイズ・名前指定・カスタムパレット（スロット自動配置）
  @SPRITE :boss 32x32 pal:1

  # 5. アニメーション（テキストパターンの '---' 区切り）
  @SPRITE :hero pal:1
  ...(1フレーム目のテキストパターン)...
  ---
  ...(2フレーム目のテキストパターン)...
  ```
* **サイズと2次元オートパッキング（ハイブリッド方式）**:
  * Bank 0 のグリッドは `16 × 16` スロット（各スロット `16 × 16`px）で管理されます。
  * `8x8` など 16x16 未満の小型スプライトや可変サイズ（`16x32`, `32x32`等）を定義した場合、スロットとしては必要なセル分（`ceil(w/16.0) × ceil(h/16.0)`）を占有しつつ、実サイズ `(w, h)` が保持され、描画時や中心ピボット計算に反映されます。
  * 明示ID（整数）が指定されたスプライトがまず配置され、名前指定（`:hero` 等）やID省略のスプライトは空いているスロット矩形へ自動パッキング（スロットID `1` から探索）されます。
* **アニメーションフレームの自動パディング正規化**:
  * `---` 区切りで各フレームのテキストパターンの行数や文字数が異なる場合でも、最大幅 `max_w` × 最大高さ `max_h`（または指定サイズ）に合わせて、右側および下側に透明ピクセル（`.`）が自動でパディングされ、同一サイズ・ピボットに統一されます。

#### 方法4: グローバル変数 `$SPRITES` で定義

Rubyコード内で `$SPRITES` に文字列配列の配列（テキストパターン）、または絵文字／Base64文字列を代入することでも定義できます。

```ruby
$SPRITES = [
  "🐰",
  "🐢"
]
```

### 3.4 タイルマップ定義フォーマット（`@MAP` / `@OBJECTS` / `$MAP`）

`__END__` セクション内に `@MAP [:name] [offset_x] [offset_y]` ブロックを記述することで、マップデータを定義できます。

* **名前付き複数マップ（`@MAP :name`）**:
  * `@MAP` や `@MAP 0 0` のように名前を省略した場合は、デフォルトマップ `:default` として扱われます。
  * `@MAP :stage1`、`@MAP :boss_room 0 0`、`@MAP bg_layer` のように名前を指定すると、それぞれ独立したマップ／レイヤーとして保持されます。同じ名前の `@MAP` を複数回記述した場合は同一マップへ追記・上書きされます。
  * ランタイムでは `map_use(:stage1)` で操作対象を切り替えたり、`map(:bg_layer)` でカレントマップを切り替えずに重ね描きしたりできます。
* **`@OBJECTS [:name]` のマップ紐付け**:
  * `@OBJECTS`（名前省略）は直前に宣言された `@MAP` のマップ名（未宣言なら `:default`）に紐付きます。`@OBJECTS :stage1` のようにマップ名を明示することも可能です。
  * ランタイムでは `map_objects(filter_type = nil, name = nil)`（エイリアス `objects`）で取得でき、各要素は `{type: :enemy, x: 64, y: 80, ...}` のように `:type` が **`Symbol`** の Hash として返ります。

* **1文字エイリアス（凡例）宣言**:
  * `@MAP` セクション冒頭に `<1文字> = <スプライト名または整数ID>`（例: `W = :wall`、`$ = :coin`、`C = :chest`）の形式で凡例を宣言できます（`W=:wall` や `W: :wall` も可、1行に複数宣言も対応）。
  * ※ エイリアス文字に `#` を使うとエディタ（VSCode等）でRubyコメントとしてシンタックスハイライトされてしまうため、壁チップ等には `W` や `X`、`+` などの英数字・記号を使用することを推奨します。
  * **引き継ぎと部分上書き**: エイリアス宣言は同一ファイル内で上から下へ引き継がれるため、最初の `@MAP` で共通の宣言を行えば、後続の `@MAP` でもそのまま同じ文字を利用できます。また、特定のマップで `W = :ice_wall` のように再宣言すると、他のエイリアスを維持したまま特定文字だけを差分上書きできます。
  * **外部ファイル**: `.map` ファイルへ分割した場合は、その `.map` ファイルの先頭でエイリアスを宣言することで、ファイル単体で自己完結して可読性を保てます。
* **1文字1タイル記法（空白・カンマなし）**:
  * `1`〜`F` がスプライト番号 `1`〜`15`、`.` または `0` が空タイルに対応します。さらに、上記で宣言された1文字エイリアス（`W` や `@` 等）もそのまま記述できます。
* **スペース／カンマ区切り記法**:
  * `1 2 10 100 .` のような数値だけでなく、`wall . apple` のようにスプライト名（`:` あり/なし両方）を直接記述できます。
* Rubyコード内でグローバル変数 `$MAP`（文字列配列または2次元整数配列）に代入することでも定義可能です。

```ruby
__END__
@SPRITE :wall 🧱
@SPRITE :apple 🍎
@SPRITE :player 🏃

@MAP 0 0
# 1文字エイリアス宣言（イコールまたはコロン区切り）
W = :wall
@ = :apple
P = :player

# 1文字エイリアスによる配置
WWWWWW
W....W
W.P@.W
WWWWWW

# またはスペース/カンマ区切り記法（シンボル名直接指定）
# wall wall   wall wall
# wall player .    wall
# wall .      apple wall
# wall wall   wall wall
```

---

## 4. サウンド仕様

### 4.1 概要
* ネイティブ・Web（WASM）の双方で、8-bit ソフトシンセ（矩形波・パルス波・三角波・ノコギリ波・ノイズ等）による動的波形合成と `@SFX` / `@MUSIC` / `@WAV` / `@OGG` 再生に対応しています。
* `uk check` などのヘッドレス実行時は音声デバイスを開かずに安全にノーオペレーションで動作し、`uk sfx --check-only` で無音・音割れ・4ch拍数一致を検証できます。

### 4.2 サウンド API 仕様

外部アセットファイル無しで `.rb` 1ファイル（および `uk build` の単一バイナリ）に完結できるよう、波形合成（チップチューン・シンセサイザー）を Rust 側で動的生成し、`macroquad::audio` で再生します。`uk check` などのヘッドレス実行時は音声デバイスを開かずに安全にノーオペレーションで動作します。

* **`sfx(id_or_spec, channel = -1, volume = 1.0, pitch = 1.0)`**
  * 効果音を再生します。`id_or_spec` には `@SFX` の整数 ID・名前付きシンボル（`:explode` 等）、内蔵プリセットシンボル、またはインライン文字列（MML またはシンセレシピ `"wave:square freq:440->880 dur:0.15 env:decay"`）を指定できます。`-1` で停止します。
  * ユーザー定義 `@SFX :name` と内蔵プリセットが同名のときは、ユーザー定義が優先されます（プリセットの上書きが可能）。
  * 内蔵プリセット一覧（別名含む）:
    * `:jump`（ジャンプ上昇音）
    * `:coin` / `:pickup`（コイン・アイテム取得）
    * `:laser` / `:shoot`（レーザー・ショット）
    * `:explode` / `:explosion` / `:boom`（爆発）
    * `:hit` / `:damage` / `:hurt`（打撃・被ダメージ）
    * `:powerup`（パワーアップ）
    * `:select` / `:blip` / `:cursor`（カーソル・選択）
    * `:confirm` / `:ok` / `:decide`（決定）
    * `:cancel` / `:back` / `:no`（キャンセル）
    * `:click`（クリック・短パーカッション）
    * `:slash` / `:sword` / `:swing` / `:cut`（斬撃・スイング）
    * `:splash` / `:water` / `:bubble`（水しぶき・泡）
    * `:clear` / `:win` / `:victory` / `:stage_clear`（ステージクリア・勝利）
    * `:gameover` / `:lose`（ゲームオーバー・敗北）
    * `:heal` / `:recover` / `:potion`（回復）
    * `:miss` / `:error` / `:ng` / `:buzzer`（ミス・ブザー）
    * `:pause`（ポーズ）
    * `:dash` / `:boost` / `:warp`（ダッシュ・ワープ）
    * `:bell` / `:chime` / `:ring`（ベル・チャイム）
    * `:step` / `:walk` / `:footstep`（足音）
  * `channel`: `-1` で自動割り当て（全 8 チャンネル使用時は最古のスロットをボイススチール）。`0..7` でチャンネル指定。
  * `volume`: 再生音量（`0.0..=2.0`）。
  * `pitch`: ピッチ倍率（`0.25..=4.0`）。コイン連続取得やコンボ時の音階上昇演出などに使用します。
  * 同一 ID / スペックの連続フレーム多重発音はエンジン側でクールダウン（2フレーム間引き）され、音割れを防ぎます。
* **`tone(freq, dur = 0.1, wave = :square, vol = 0.5, slide = 0.0)`**
  * 周波数と長さを直接指定して単音を鳴らします。
  * `freq`: 開始周波数 (Hz, `20.0..=20000.0`)。`0` 以下で無音。
  * `dur`: 長さ (秒, `0.005..=10.0`)。
  * `wave`: `:square` / `:pulse` / `:pulse12` / `:triangle` / `:saw` / `:noise` / `:organ` / `:phaser` / `:sine`（または `0..=8`）。
  * `vol`: 音量（`0.0..=2.0`）。
  * `slide`: 終了時までの周波数変化量 (Hz)。`0.0` で固定音程、正で上昇、負で下降します。
* **`stop_sfx(channel = -1)`**
  * 指定チャンネル（`-1` または省略時は全チャンネル）の効果音を停止します。
* **`music(id_or_name, loop = true, volume = 1.0)`**
  * `@MUSIC` 定義の BGM（整数 ID または `:boss_theme` 等のシンボル名）を再生します。`id_or_name` に `nil` または `-1` を渡すと BGM を停止します。
* **`stop_music()`**
  * 再生中の BGM を停止します。
* **`master_vol(v = nil)` / `sfx_vol(v = nil)` / `music_vol(v = nil)`**
  * 全体音量・SFX 音量・BGM 音量の取得および設定（`0.0..=1.0` にクランプ）を行います。引数を省略または `nil` を渡すと現在の音量を `Float` で返します。設定値は再生中の BGM・SFX にも即座に反映されます。

#### `__END__` セクションでの `@SFX` / `@MUSIC` 定義とシンセレシピ記法
* **`@SFX <id_or_symbol>`**: 整数 ID（`@SFX 0`）またはシンボル名（`@SFX :explode`）で効果音を定義できます。
  * **シンセレシピ記法（Key-Value）**: `wave:square freq:440->880 dur:0.15 env:decay vol:0.8`
    * `wave:` (`square`, `pulse`, `pulse12`, `triangle`, `saw`, `noise`, `organ`, `phaser`, `sine`)
    * `freq:` 単一周波数または `->` スイープ（例: `440`, `440->880`, `330->660->440`）
    * `dur:` 長さ（秒、または `150ms`）
    * `env:` エンベロープ（`decay`, `attack`, `flat`, `punch`, `drop`, `vibrato`, `arp`）
    * `vol:` 音量（`0.0..=1.0`）、`slide:` 周波数変化量 (Hz)
  * **MML 風記法**: `wave=pulse speed=2 c3 e3 g3 c4:fade` 等も引き続き利用可能です。
* **`@MUSIC <id_or_symbol>`**: 整数 ID（`@MUSIC 0`）またはシンボル名（`@MUSIC :boss_theme`）でマルチトラック BGM（`ch0`..`ch3`）や SFX パターン行を定義できます。
  * **4ch MML 記法サンプル**:
    ```ruby
    __END__
    @MUSIC :bgm_main
    # ch0..ch3 の各チャンネルに波形・音量・テンポ・MMLを記述（同一チャンネルの複数行連結可）
    ch0 wave=pulse12 vol=4 T132 L8 O5 e8 g8 > c4 < b8 g8 e4 r4 d8 e8 g4. r8
    ch1 wave=square  vol=3 T132 L8 O4 c4 g4 e4 g4 d4 a4 g4 r4
    ch2 wave=triangle vol=5 T132 L4 O3 c g e g d a g r
    ch3 wave=noise   vol=2 T132 L8 O4 c r c r c r c r c r c r c r c r
    ```
  * **主な MML コマンド・パラメータ**:
    * チャンネル指定: `ch0` 〜 `ch3`（コロン不要だが `ch0:` も受理。省略行は `ch0` 扱い）
    * 波形・音量: `wave=<square|pulse|pulse12|triangle|saw|noise|organ|phaser|sine>`、`vol=<0..7 または 0.0..1.0>`
    * テンポ・基本音価・オクターブ: `T<bpm>`（例: `T132`）、`L<len>`（例: `L8` で8分音符）、`O<0..7>`（例: `O5`）、`>` / `<`（1オクターブ上下）
    * 音符・休符: `c d e f g a b`（`#` / `+` で半音上げ、`-` で半音下げ）、`r`（休符）。音価は音名に**スペースを空けず密着**して記述します（例: `d8`, `c4.`, `r2`。`d 8` のようにスペースを空けると意図しない拍数になります）。付点 `.` で 1.5 倍長、`:fade` / `:vib` / `:slide` / `:drop` / `:arp` で音符単位エフェクト指定可。
    * 検証: `uk sfx game.rb --check-only -q` で全 4ch の拍数・秒数の一致や無音・音割れを自動検証できます。
* `uk check` 実行時は、`@SFX` / `@MUSIC` の構文エラーおよびコード内の未定義シンボル・ID 呼び出し（`sfx(:typo)` 等）が静的に検証されるほか、以下の診断警告（`[WARNING]`）が標準エラーに出力されます（`--strict` 指定時は警告が 1 件でもあれば終了コード `1` で失敗扱いになります）。
  * **テキストはみ出し検知**: `camera(0, 0)` 時（HUD 等）や `clip` 指定時の `print_text` が画面領域または `clip` 矩形からはみ出した場合、文字列・座標・超過 px 数を警告します（重複警告は抑制）。
  * **未使用リソース検知**: `@SPRITE :name`（名前付きスプライト）や `@OBJECTS` 内のオブジェクト種別が、`@MAP` エイリアス・スクリプト内のシンボル参照・実行時描画／参照のどれからも使われていない場合に警告します。
* **アセット確認・ホットリロード付きライブプレビュー CLI（`uk preview [spr|sfx|map] [script.rb]` / `uk spr` / `uk sfx` / `uk map`）**:
  * **モード切り替え規則**:
    * **非対話モード（ウィンドウを開かず即終了）**: `-s` / `-o` / `--output`（パス指定あり・省略とも）、`--wav`（パス指定あり・省略とも）、`--check-only`（`--check`）、または `uk sfx` の `--no-play`（`--headless` / `--silent`）を指定した場合（`uk preview foo.rb -s` のように `<kind>` を省略した場合は `spr` 扱いになります）。
    * **ライブプレビューウィンドウモード（ホットリロード有効 GUI）**: 上記フラグをいずれも指定しない場合（例: `uk preview`、`uk preview foo.rb`、`uk preview spr :hero`、`uk spr`、`uk preview sfx`、`uk map :stage1`）。`<kind>` 省略時は `SPR` モード始まりで起動し、1 つのウィンドウ左上の **`[ SPR ]` `[ SFX ]` `[ MAP ]` タブ**のクリック、または **`Ctrl+Tab` / `Ctrl+Shift+Tab`** で各リソースモードを切り替えられます。ヘッダー右上の **`[ > RUN ]` ボタン**をクリックすると、対象スクリプト（`.spr` / `.map` / `.sfx` を開いている場合は同名の `.rb`）を別ウィンドウ（`uk run`）で即座に起動できます。対象 `.rb` および `.spr` / `.map` / `.sfx` の保存を監視してリアルタイム反映し、編集途中の構文エラーやシンボル欠損時もウィンドウを落とさず直前の正常表示を維持したまま画面上部にエラー／警告バナーを表示します。ウィンドウ内で `F12` または `S` キーを押すと現在のプレビューを自動連番 PNG 保存（`sfx` モードでは `W` キーで選択中サウンドの自動連番 WAV 保存も対応）します。
  * **ファイル名省略時の自動連番出力**: `-s` や `--wav` の直後の出力パスを省略（またはディレクトリを指定）すると、既存ファイルを上書きせず空き連番へ保存します（`-s game.rb` や `--wav :bgm` のように直後にソースファイルやシンボルが続く場合も誤上書き防止ガードによりパス省略と判定されます）。
  * `uk spr [game.rb] [target] [-s [out.png]] [--scale N] [--check-only] [-q|--quiet]`:
    * `-s` 指定時: 全スプライト（または `target` 単体）を市松背景・ラベル付き PNG として出力します（省略時は `screenshots/<stem>_sprites_001.png`、ターゲット指定時は `screenshots/<stem>_<target>_001.png`）。`--check-only` は検証のみ実行（定義 0 件時は SKIP 終了）。
    * ライブウィンドウ時: ターゲット指定時は単体拡大＆下部フレームストリップ表示（`Space`:再生/一時停止、`Left`/`Right`:コマ送り、`Up`/`Down`:FPS変更、`B`:市松/黒/白背景切替、`G`:1pxグリッド切替、ホイール:倍率変更）。ターゲット省略時はカードグリッド一覧表示（クリック/`Enter` で単体フォーカス、`Esc` で一覧復帰）。
  * `uk sfx [game.rb] [target] [-s [out.png]] [--wav [out.wav]] [--no-play] [--check-only] [-q|--quiet]`:
    * 非対話時: 再生時間・Peak・RMS・クリッピング有無・無音判定、`@MUSIC` の 4ch 拍数／秒数と曲長不一致 `[WARNING]` を出力します。`-s` で波形／ピアノロール PNG（省略時 `screenshots/<stem>_sfx_001.png` / `<stem>_<target>_001.png`）、`--wav` で合成 WAV 音声（省略時 `screenshots/<stem>_<target>_001.wav`、インライン時は `screenshots/sfx_inline_001.wav`、ターゲット未指定時は全定義を `screenshots/<stem>_<name>_001.wav` として一括出力）を書き出します。`--check-only` は無音・音割れがあれば非ゼロ終了します。
    * ライブウィンドウ時: 波形・4ch ピアノロール・再生インジケータを表示して試聴（`Space`/クリック:再生・停止、`L`:ループ切替、`W`:WAV連番保存、`S`/`F12`:PNG連番保存）。ターゲット省略時は全 `@SFX` / `@MUSIC` 一覧を表示し、**ホットリロード時に前回から変更・新規追加されたサウンドを自動検出して選択・即座に再生**します（複数変更時は `@MUSIC` 優先）。
  * `uk map [game.rb] [:stage1] [-s [out.png]] [--scale N] [--grid <CxR>] [--check-only] [-q|--quiet]`:
    * `-s` 指定時: 全 `@MAP`（または指定マップ）のタイル・座標ルーラー・空セル・未定義タイル警告枠・`@OBJECTS` オーバーレイを PNG 出力します（省略時は `screenshots/<stem>_map_001.png` / `<stem>_<target>_001.png`）。`--grid 3x2` を指定すると複数マップを `C` 列 × `R` 行の格子状に並べて 1 枚の PNG へ合成し、`@OBJECTS` が非空タイルと重なっている場合や `@MAP` 内の `#` / `@` エイリアス誤記があれば `[WARNING]` を出力します。`--check-only` は未定義タイル参照があれば非ゼロ終了します。
    * ライブウィンドウ時: ホイールでズーム、ドラッグ／矢印キーでパン移動（ホットリロード時もズーム倍率とパン位置を維持）、`G` でグリッド線、`O` で `@OBJECTS` オーバーレイ表示切替、複数 `@MAP` 時はタブクリックまたは `Tab` / 数字キー（`1`〜`9`）でマップを切り替え可能です。

---

## 5. Web エクスポート CLI（`uk export web`）

1 本または複数本のゲームスクリプトを、GitHub Pages 等へそのまま配置できる静的 HTML / WASM サイトとして書き出します。複数スクリプト（またはディレクトリ／ワイルドカード）を指定すると、共有 `uk.wasm` を用いたマルチゲームポータル（`index.html` + 個別ゲーム OGP ページ `play/<slug>.html` + 後方互換 `play.html` + `games.json`）が自動生成されます。

### 5.1 基本コマンドとオプション

```sh
# 単一ゲームを静的サイトとして出力（OGP 絶対 URL 付き）
uk export web dist/ game.rb --base-url https://example.com/mygame --release

# 複数ゲームをポータル付き静的サイトとして出力（OGP・カスタム JS/CSS 注入付き）
uk export web dist/ games/ --title "My Arcade" --base-url https://example.com/arcade \
  --description "Retro mini-games built with Usakame" --thumb auto --release \
  --portal-css portal/style.css --portal-script portal/badges.js
```

| オプション | 説明 |
| :--- | :--- |
| `--thumb <auto\|manual\|none>` | サムネイルおよび OGP 画像の生成モード（単一・複数出力共通、既定: `auto`。<br>`auto`: 同名画像があれば採用し、無ければ自動撮影 / `manual`: 同名画像または `thumbs/<stem>.*` のみ使用 / `none`: サムネイル無し）。幅・高さともに `512px` 未満の PNG は SNS カードでのボケ防止のため長辺 `512px` 以上へ整数倍ニアレストネイバー拡大して保存されます。 |
| `--thumb-frame <N>` | `--thumb auto` 時に撮影するフレーム番号（既定: `60`）。 |
| `--title <text>` | マルチゲームポータルのページタイトル（既定: `Usakame Games`）。 |
| `--base-url <url>` | 公開サイトのベース URL（末尾 `/` は自動正規化、未指定時は環境変数 `UK_EXPORT_BASE_URL` にフォールバック）。指定時は `og:image`, `twitter:image`, `og:url`, `<link rel="canonical">` を完全な絶対 URL で出力します。未指定時は `og:url` / `canonical` を省略し、`og:image` は相対パスで出力します。 |
| `--description <text>` | サイト／ゲームの説明文（`description` / `og:description` / `twitter:description`）。未指定時はタイトルまたはゲーム数に応じたデフォルト説明文を自動生成します。 |
| `--pad` | 画面上の仮想ゲームパッドを既定で有効化します（ゲーム側 `config(pad: false)` より優先）。 |
| `--release` | ダウンロードサイズ削減のため release ビルドの `uk.wasm` を優先使用／ビルドします（公式リリースバイナリには release 版 `uk.wasm` が同梱されているため、Rust 環境なしでも `--release` の有無にかかわらずそのまま動作します）。 |
| `--portal-script <path>` | 指定した JS ファイルを `output_dir/` へコピーし、マルチゲームポータル `index.html` の `</body>` 直前に `<script src="..."></script>` を挿入します（複数指定可）。同名ファイルが衝突した場合は `name_2.js` のように安全なユニーク名で出力されます。 |
| `--portal-css <path>` | 指定した CSS ファイルを `output_dir/` へコピーし、マルチゲームポータル `index.html` の `</head>` 直前に `<link rel="stylesheet" href="...">` を挿入します（複数指定可）。同名ファイルが衝突した場合は安全なユニーク名で出力されます。 |

### 5.2 `uk.wasm` ランタイムの解決優先順位と環境変数

`uk browser` および `uk export web`（`--release` 指定時を含む）で使用する `uk.wasm` は、以下の優先順位で解決されます。

1. **環境変数 `UK_WASM_PATH`**（最優先オーバーライド。指定したファイルが存在しない場合はフォールバックせずエラーになります）
2. **実行ファイルと同じディレクトリの `<exe_dir>/uk.wasm`**（サイドバイサイド配置。`--release` の有無にかかわらず優先使用）
3. **バイナリ内蔵の圧縮 `uk.wasm`**（公式リリースバイナリ、またはビルド時に環境変数 `UK_EMBED_WASM_PATH` を指定して圧縮同梱したバイナリ）
4. **ローカル開発ツリーのビルドキャッシュおよび自動 `cargo build --target wasm32-unknown-unknown`**（上記 1〜3 が無いソースビルド環境のみ。`src/**/*.rs` と `Cargo.toml` の最新更新時刻より古い場合は自動再ビルド）

### 5.3 マルチゲームポータルのメタデータ出力（`data-save-key` / `data-slug` / `games.json`）

マルチゲームエクスポート時には、ポータル上のカスタム JS/CSS から各ゲームの情報やブラウザの `localStorage` セーブデータへ汎用的にアクセスできるよう、以下の属性とメタデータファイルが出力されます。

* **各ゲームカード（`<a class="card">`）の `data-*` 属性**:
  * `data-slug="<slug>"`: 各ゲームの一意なスラッグ（常に付与）。
  * `data-save-key="usakame_save:<save_id>:<save_salt>"`: スクリプトの `config(...)` に `save_id` と `save_salt` が両方設定されている場合のみ付与されます。キー文字列は WASM ランタイム（`localStorage`）と同一のサニタイズ規則で生成されるため、`localStorage.getItem(card.dataset.saveKey)` でそのままセーブ JSON を参照できます（未設定ゲームでは属性自体が省略されます）。
* **`output_dir/play/<slug>.html`**:
  マルチゲーム出力時には、各ゲーム固有の OGP / Twitter Card メタタグ（タイトル・説明・サムネイル画像）を埋め込んだ静的ページ `play/<slug>.html` が生成され、ルートの共有 `../uk.wasm` と `../mq_js_bundle.js` を参照して動作します（ポータル `index.html` のカードリンク先も `play/<slug>.html` になります）。既存リンク互換のためルートの `play.html`（`?game=games/<slug>.bin...` 形式）も引き続き出力されます。
* **`output_dir/games.json`**:
  各ゲームのメタデータをまとめた JSON 配列が出力されます。

```json
[
  {
    "slug": "alpha",
    "title": "Alpha Quest",
    "filename": "alpha.rb",
    "url": "play/alpha.html",
    "thumb": "thumbs/alpha.png",
    "width": 480,
    "height": 270,
    "save_key": "usakame_save:alpha_1:v1_0"
  }
]
```

> `thumb` および `save_key` は該当情報が存在しない場合 `null` になります。エンジン側はセーブ JSON 内部のゲーム固有キー規約を持たないため、進捗バッジやハイスコア集計などのポータル表現は `--portal-script` / `--portal-css` で自由に実装できます。

