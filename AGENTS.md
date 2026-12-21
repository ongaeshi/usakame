# AGENTS.md

このリポジトリ（Usakame）で AI エージェントがコードを生成・編集・リファクタリングする際のガイドラインです。

---

## 1. プロジェクト概要

* **Usakame** は、Rust（Macroquad）と軽量 Ruby VM **mrubyedge**（mruby-compiler2）で構築されたゲームエンジンです。
* ゲーム本体やサンプルコード（`game.rb`, `examples/*.rb`）は Ruby で記述され、ネイティブおよび WebAssembly（WASM）環境で実行されます。

---

## 2. ⚠️ Ruby コード作成・編集時の絶対ルール（最重要）

Usakame で使用している Ruby 実行環境は **mrubyedge** であり、標準の CRuby と比べて**組み込みクラス・メソッドが軽量化（一部のみ実装）**されています。
存在しないメソッドを呼び出すと実行時に `NoMethodError` 等でクラッシュするため、以下のルールを必ず遵守してください。

### ① 必ず API 仕様書を確認すること
Ruby コードを生成・修正する前に、必ず以下のドキュメントを確認してください。
* **[docs/mrubyedge_api.md](file:///c:/Users/ongaeshi/Code/usakame/docs/mrubyedge_api.md)**: mrubyedge で利用可能な Ruby 標準クラス・メソッド一覧、および未実装メソッドと代替コード集。
* **[docs/api.md](file:///c:/Users/ongaeshi/Code/usakame/docs/api.md)**: Usakame エンジン固有の描画・入力・タイルマップ・サウンド API（`cls`, `spr`, `btn`, `map`, `sfx` 等）。

### ② 存在しない頻出メソッドと代替パターンの遵守
Usakame は **mrubyedge v2.2.0 (`ruby-compat` 有効)** を採用しており、`Array#sample` / `shuffle` / `reverse` / `delete` / `dig`、`Hash#key?` / `fetch` / `dig`、`String#gsub` / `sub` / `reverse`、`Integer#upto` / `downto` / `even?` / `odd?`、`Float#floor` / `ceil` / `round`、`Object#instance_variables` / `instance_variable_get` 等は利用可能です。
一方、以下のメソッド・構文は引き続き未実装のため、記載の代替パターンを必ず使用してください。

* ❌ `array.compact!` / `shuffle!`（一部破壊的版は未実装） → ⭕ 非破壊版を再代入（`array = array.compact` / `array = array.shuffle`）
* ❌ `hash.include?(k)` → ⭕ **`hash.key?(k)`** または **`hash.has_key?(k)`**
* ❌ `hash.select` / `reject` → ⭕ 手動ループ（`res = {}; hash.each { |k, v| res[k] = v if ... }`）
* ❌ `sleep(sec)` → ⭕ ゲームループ（毎フレーム呼ばれる `update`）内のタイマー変数・フレームカウンタで制御
* ❌ `Time.now` → ⭕ フレームカウンタ（60FPS想定）から経過秒数を計算する
* ❌ `require` / `load` / `eval` → ⭕ 単一スクリプト構成で記述する
* ❌ `:"prefix_#{x}"`（動的シンボル補間） → ⭕ `"prefix_#{x}".to_sym` またはシンボルリテラルのハッシュテーブルを使用（`OP_INTERN` 未実装のため）
* ❌ `[[a, b]].each do |x, y|`（ブロック引数の配列展開非対応）→ ⭕ `each do |pair| x = pair[0]; y = pair[1]` で添字アクセスする
* ❌ 複数行の `attr_reader :a,\n :b` → ⭕ 1行ごとの `attr_reader :a, :b` に分割する
* ❌ `f(x, k: v)` で `def f(x, opts = {})` へ渡す暗黙ハッシュ → ⭕ `f(x, { k: v })` と明示 `{}` で渡す
* ⭕ `Array#[start, len]` / `Array#[a..b]` / `Array#slice` は Usakame 側で CRuby 互換補完済み

### ③ タイルマップ API（`mget` / `mset` / `mdel` / 複数マップ）のルール
* **空マスの取得**: `mget(x, y)` は空マス・未設定セルに対して **`nil`** を返します（`-1` ではありません）。
  * ⭕ `if mget(x, y)` でタイルが存在するか判定できます（0番タイルも真になります）。
  * ❌ `if mget(x, y) > 0` や `if mget(x, y) != -1` と書かないこと。
* **タイルの消去**: 消去には **`mdel(x, y)`** または **`mset(x, y, nil)`** を使用してください。
  * ❌ `mset(x, y, -1)` などの負数を渡すと **`ArgumentError` 例外が発生** します。
* **名前付き複数マップ（`@MAP :name`）**: `map_use(:stage1)`（`use_map`）でカレントマップを切り替え、`map_reset` で初期状態へ復元、`map(:bg_layer, ...)` でレイヤー直接描画が可能です。`map_size`、`mfind(:wall)`、`map_objects(:enemy, :stage1)`（`objects`、各要素の `o[:type]` は `:enemy` 等の **`Symbol`** で返ります）も利用でき、未定義マップ名には `ArgumentError` が発生します。

### ④ 入力 API（`btn` / `btnp`）のルール
* **方向ボタン（Symbol / String 専用）**: `:left`, `:right`, `:up`, `:down` の4種類のみを使用してください（旧整数 `0..3` や `:l, :r, :u, :d` は廃止）。
* **アクションボタン（Integer `1`, `2` 専用）**: `1`（1ボタン: 1Pキーボード `Z` / パッド `South`）と `2`（2ボタン: 1Pキーボード `X` / パッド `East`）を使用してください。旧整数 `4, 5` や旧シンボル `:a, :b, :btn_a, :btn_b, :btn1, :btn2, :z, :x` はすべて廃止です（`WASD` / `Space` / `Enter` の補助割り当てもありません）。
* **マウスボタン**: `:mouse_l`, `:mouse_r`, `:mouse_m`（または `:mouse_left`, `:click` 等のエイリアス）を使用してください（旧整数 `6..8` は廃止）。
* **生キー指定（エディタ・デバッグ用途）**: 英字・数字の個別キーはすべて `:key_` プレフィックス必須（`:key_a`〜`:key_z`, `:key_0`〜`:key_9`）です。`:space` / `:key_space`, `:enter` / `:return` / `:key_enter` 等の特殊キーも利用可能です。
* **不正な引数は `ArgumentError`**: 引数なし `btn()` / `btnp()`、旧番号（`0, 3, 4, 6` 等）、未定義シンボル（`:a, :b, :z` 等）を渡すと実行時に **`ArgumentError`** が発生します。

### ⑤ 数学関数・乱数
* Usakame エンジンでは `Math.sin(x)`, `Math.cos(x)`, `Math.sqrt(x)` のほか、トップレベル関数 `sin(x)`, `cos(x)`, `sqrt(x)` も直接呼び出し可能です。
* 乱数は `rand()`（0.0...1.0）、`rand(max)`（0...max）、`rand(min..max)` が利用可能です。

### ⑥ スプライト・カスタムパレット（`@PALETTE` / `@SPRITE`）の生成
用途に応じて以下の2つのスキルを使い分けてください。
* **高品質・リッチなスプライト（`/usakame-sprite`）**: 主人公やボスなど、標準16色だけでは表現しきれない固有色や滑らかな3〜4段階グラデーションが必要な場合は、**`@PALETTE <id>`（`id >= 1`、ベースパレットからのピンポイント差分定義）** と **`@SPRITE :name [WxH] pal:<id>`** をセットで定義してください（詳細は [.agents/skills/usakame-sprite/SKILL.md](.agents/skills/usakame-sprite/SKILL.md) を参照）。
* **高速・大量生成（`/usakame-sprite-fast`）**: プロトタイプ作成や雑魚敵・アイテム・弾・タイル等の大量生成で速度を重視する場合は、`@PALETTE` 設計を省略して標準パレット（`pal:0`）＋フラット2〜3色塗り・`:name` 自動配置・`8x8` 小型サイズ・内蔵絵文字を活用してください（詳細は [.agents/skills/usakame-sprite-fast/SKILL.md](.agents/skills/usakame-sprite-fast/SKILL.md) を参照）。
* **自律ゲーム開発ワークフロー（`/usakame-gamedev`）**: コンセプト発散・不変条件（`uk_verify` / `check_balance`）設計・複数シード統計チューニング・`--strip` による手触り仕上げまでを一貫して行う場合は [.agents/skills/usakame-gamedev/SKILL.md](.agents/skills/usakame-gamedev/SKILL.md) を参照してください。

---

## 3. テストと動作確認

* **ヘッドレス構文・実行チェック（推奨）**:
  GUI ウィンドウを開かずにコンパイルエラーおよび 60 フレーム分の実行時エラー（`NoMethodError` 等）を即座に確認できます。`-g` オプション（ガチャキーモード）を付けると、方向キーやパッドボタンを擬似的に連打しながら移動・アクション処理の例外も自己検証できます。
  ```powershell
  cargo run --bin uk -- check game.rb
  # ガチャキーモード（方向キー・パッドボタン擬似連打）
  cargo run --bin uk -- check game.rb -g --frames 120
  # 実行時引数（--arg / key=val）で任意ステージ・状態へ直行して検証
  cargo run --bin uk -- check game.rb stage=4 --arg god -g
  # レイアウトはみ出し・未使用リソース等の [WARNING] を失敗扱いにする厳格モード
  cargo run --bin uk -- check game.rb --strict
  # 決定論的な入力スクリプト再生・乱数シード固定・状態トレース出力
  cargo run --bin uk -- check game.rb --inputs play.json --seed 42 --trace trace.json --trace-vars px,py,hp
  # プレイ統計・アクティビティ計測（spr/SFX/Idle率・time_to_first_death）・検証フック (uk_verify_once/uk_verify/check_balance) 実行
  cargo run --bin uk -- check game.rb --stats -g
  # 複数シード一括シミュレーション（--no-draw で draw をスキップ、--jobs/-j で並列実行し mean/min/max/median を集計）
  cargo run --bin uk -- check game.rb scene=play --seeds 1..20 --frames 600 --no-draw --stats --jobs 4
  # またはサンプルコードの検証
  cargo run --bin uk -- check examples/<sample>.rb -g
  ```
* **ヘッドレスでのアセット検証・画像/WAV出力（重要）**:
  `uk spr` / `uk sfx` / `uk map`（`uk preview [spr|sfx|map] [script.rb]`）をオプションなしで実行すると、人間向けのホットリロード付き統合ライブプレビューウィンドウ（GUI、`<kind>` 省略時は `SPR` 始まり、左上タブまたは `Ctrl+Tab` で `SPR` / `SFX` / `MAP` を切り替え可能）が起動して待機状態になります。**AI エージェントがヘッドレスでアセット検証・PNG/WAV 書き出しを行う際は、必ず `-s`（自動連番またはパス指定）、`--wav`、`--no-play`、または `--check-only` を付与してください**。
  ```powershell
  # 自動連番 PNG 出力（screenshots/<stem>_sprites_001.png 等へ保存して即終了）
  cargo run --bin uk -- spr game.rb -s
  cargo run --bin uk -- spr game.rb :hero -s
  cargo run --bin uk -- map game.rb -s
  # サウンド検証・波形PNG・WAV出力
  cargo run --bin uk -- sfx game.rb --check-only -q
  cargo run --bin uk -- sfx game.rb :bgm -s
  cargo run --bin uk -- sfx game.rb :bgm --wav
  # ゲーム実行画面の自動連番スクリーンショット / GIF / フィルムストリップ PNG 撮影（--arg / key=val でステージ直行可）
  cargo run --bin uk -- run game.rb -s --frames 60
  cargo run --bin uk -- run game.rb stage=4 -s --frames 60
  cargo run --bin uk -- run game.rb --strip --frames 60..240 --step 15
  # 人間プレイの入力を --inputs 互換 JSON（シード付き・RLE圧縮）へ録画（終了時または F10 で保存）
  cargo run --bin uk -- run game.rb --record play.json
  ```
* Rust コアのテスト:
  ```powershell
  cargo test
  ```
* スクリプトおよびライブプレビューの GUI 実行確認（人間向け・対話モード）:
  ```powershell
  cargo run --bin uk -- run game.rb
  cargo run --bin uk -- preview game.rb     # <kind> 省略時は SPR 始まり（左上タブ / Ctrl+Tab で切替）
  cargo run --bin uk -- preview spr game.rb
  cargo run --bin uk -- preview sfx game.rb
  cargo run --bin uk -- preview map game.rb
  ```
