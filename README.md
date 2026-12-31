# 🐰 usakame (うさかめ) 🐢

🌐 **English**: **[README.en.md](README.en.md)** | **[Official Website & Docs (English)](https://usakame.ongaeshi.me/en/)**

- 🌐 **公式サイト・チュートリアル・API ドキュメント**: **[https://usakame.ongaeshi.me/](https://usakame.ongaeshi.me/)**
- 🎮 **ブラウザで遊べるゲームポータル（80本以上）**: **[https://usakame-games.ongaeshi.me/](https://usakame-games.ongaeshi.me/)**

**usakame** は、Ruby（mruby）でゲームロジックを記述し、グラフィックやサウンドなどの全アセットを**リソース込みのシングルスクリプト（単一ファイル）**で完結して表現できるゲームエンジンです。

Rust（`macroquad` + `mrubyedge`）で構築されており、ネイティブデスクトップ（Windows / macOS / Linux）での軽快なホットリロード開発から、WebAssembly（ブラウザ実行）、配布用スタンドアロン単一バイナリ生成までを1つの CLI ツール `uk` でサポートします。

---

## ✨ 特徴

- **リソース込みシングルスクリプト完結**:
  - スクリプト末尾（`__END__` 以降）にドット絵スプライト、タイルマップ、効果音、BGM を直接テキストや Base64 で埋め込み可能。
  - 1つの `.rb` ファイルを共有・実行するだけでゲームがそのまま動作します。
- **レトロスペック**:
  - **仮想解像度**: デフォルト 256x256 ピクセル（`config` で任意解像度・表示倍率に変更可能、リサイズ・アスペクト比維持対応）
  - **パレット**: 標準16色（PICO-8 準拠）＋カスタムパレット（`@PALETTE` / `pal_bank`）、パレット置換 `pal` / 透過色設定 `palt` / 半透明 `alpha` / ブレンドモード `blend` 対応
  - **日本語フォント & 絵文字**: 美咲ゴシック（8x8）・東雲ゴシック（16x16）および Twemoji 縮小ピクセル絵文字アトラス内蔵
- **レトロサウンドシステム**:
  - **8-bit ソフトシンセ内蔵**: 矩形波・パルス波（25% / 12.5%）・三角波・ノコギリ波・ノイズ・オルガン・フェイザー・サイン波の **9波形**
  - **テキスト記法**: シンセレシピ（`wave:square freq:440->880 dur:0.15 env:decay`）や音符列・MML（`T140 L8 O4 c e g > c`）による手書き編集
  - **プリセット効果音（サウンド絵文字）**: `sfx(:jump)` や `sfx(:coin)` など定番SEを1行で即座に再生
  - **パターンシーケンサ BGM**: `@MUSIC` によるマルチトラック（ch0〜ch3）同時演奏・自動ループ
  - **外部音声の埋め込み**: `@WAV` / `@OGG` による Base64 音声ファイルの埋め込み再生にも対応
- **超高速ホットリロード**:
  - `uk run` ではソース更新を即座に検知し、実行中のシーンインスタンスやグローバル変数（`$x`, `$y`, `$hp` 等）を維持したままコードやグラフィック・サウンドを再読込
  - 再生中だった BGM も曲定義が変更されない限りシームレスに継続演奏
- **マルチターゲット**:
  - ネイティブ実行（`uk run`）
  - スタンドアロン単一実行バイナリ生成（`uk build`）
  - ブラウザ向けローカル Web サーバー & ライブリロード（`uk browser`）
  - 静的 HTML / WASM サイト・マルチゲームポータル出力（`uk export web`）
- **AI エージェント自律開発基盤**:
  - ヘッドレス並列多シード検証（`uk check --seeds --jobs auto --no-draw --stats --stop-on-event`）、組み込み不変条件フック（`uk_verify_once` / `uk_verify` / `check_balance`）、イベント前後連続フレーム撮影（`--capture-on --strip`）、ワークフロースキル同梱（`usakame-gamedev`）
  - 詳細は **[docs/autonomous_gamedev.md](docs/autonomous_gamedev.md)** を参照してください。

---

## 🚀 クイックスタート

### 動作要件
- **公式リリースバイナリ（`uk` / `uk.exe`）を利用する場合**: **追加のツールやランタイムは一切不要**です。配布バイナリには release 版 `uk.wasm` が圧縮同梱されているため、Rust や `wasm32-unknown-unknown` をインストールせずに `uk run` / `uk browser` / `uk export web` / `uk build` がすべて単体で動作します。
- **Usakame エンジン自体をソースコードからビルドする場合のみ必要**:
  - Rust 1.85+（2024 edition）
  - （ソースビルド版でブラウザ実行・Web エクスポートを行う場合）`rustup target add wasm32-unknown-unknown`

### インストール（ワンライナー / GitHub Releases）

Rust の開発環境をセットアップしなくても、公式インストーラまたは GitHub Releases から各 OS 向けのビルド済み安定版バイナリ（`v1.0.0`）を導入してすぐに利用できます。

#### ワンライナーインストール（推奨）

**Windows (PowerShell)**:
```powershell
irm https://usakame.ongaeshi.me/install.ps1 | iex
```

**macOS (Apple Silicon) / Linux (x64)**:
```sh
curl -fsSL https://usakame.ongaeshi.me/install.sh | sh
```

デフォルトでは安定版 `v1.0.0` がインストールされます。別バージョンを導入したい場合は環境変数 `UK_VERSION`（例: `UK_VERSION=v1.0.0`）、配置先を変えたい場合は `UK_INSTALL_DIR` を指定できます。

#### 手動ダウンロード（GitHub Releases）

- 📦 **[GitHub Releases (v1.0.0) からダウンロード](https://github.com/ongaeshi/usakame/releases/tag/v1.0.0)**
  - **Windows (x64)**: [`uk-windows-x86_64.zip`](https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-windows-x86_64.zip)
  - **macOS (Apple Silicon)**: [`uk-macos-arm64.tar.gz`](https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-macos-arm64.tar.gz)
  - **Linux (x64)**: [`uk-linux-x86_64.tar.gz`](https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-linux-x86_64.tar.gz)

ダウンロードしたアーカイブを展開し、実行ファイル `uk`（Windows の場合は `uk.exe`）を PATH の通ったディレクトリに配置してください。

> 開発中の最新ビルド（Nightly）を試したい場合は [Latest Development Build](https://github.com/ongaeshi/usakame/releases/tag/latest)（インストーラ実行時に `UK_VERSION=latest` を指定）も利用できます。

### ソースコードからのビルド & インストール
```bash
cargo build --release
# 生成された target/release/uk を PATH の通った場所に配置
```

配布バイナリと同様に `uk.wasm` をバイナリ内へ圧縮同梱してビルドしたい場合は、事前に `wasm32-unknown-unknown` ターゲットで `uk.wasm` をビルドし、環境変数 `UK_EMBED_WASM_PATH` にパスを指定してネイティブビルドを実行します（未指定時は空でビルドされるため、通常の開発ビルドにはオーバーヘッドがありません。また `wasm32` ターゲット自身のビルド時は自動的に無視されます）：

```bash
cargo build --release --target wasm32-unknown-unknown --bin uk
UK_EMBED_WASM_PATH=target/wasm32-unknown-unknown/release/uk.wasm cargo build --release
```

### 新規プロジェクトの作成 (`uk new`) & 実行
```bash
# 1. 新規プロジェクトを作成（AIエージェント連携用の AGENTS.md & docs/ も自動生成）
uk new myapp
cd myapp

# 2. ゲームを実行（ホットリロード対応）
uk run

# 3. 統合ライブプレビュー（SPR / SFX / MAP）や内蔵スプライトエディタを起動
uk preview game.rb
uk edit game.rb

# 4. オプション付きプロジェクト作成
uk new myapp --split          # game.rb と game.spr / game.map / game.sfx を分離して作成
uk new myapp --with-refs      # refs/examples/ に全サンプルコードを展開（AIのお手本にも最適）
uk new myapp --minimal        # AGENTS.md や docs/ を省略し最小構成で作成
uk new myapp -t demo          # examples/ 内のサンプルコードから作成

# 5. 🤖 初手 LLM プロトタイプ自動生成（自動コンパイル＆60フレーム実行検証・自己修復機能付き）
# 環境変数 GEMINI_API_KEY (または OPENAI_API_KEY / ANTHROPIC_API_KEY) を設定して実行:
uk new moon_rabbit -p "うさぎが月面で餅をつきながら隕石を避けるアクションゲーム"

# 6. 🤖 高速ヘッドレス検証（構文＆60フレーム実行チェック、ガチャキー擬似連打対応）
uk check game.rb
uk check game.rb -g --frames 120   # -g (--gacha) で方向キー・パッドボタンを擬似連打してテスト

# 7. 内蔵サンプル集を任意のフォルダに展開（Pyxel の copy_examples 相当）
uk examples ./examples

# 8. 既存プロジェクトの AGENTS.md や docs/ ドキュメントを最新版に更新
uk update-docs

# 9. ブラウザで実行（Server-Sent Events による自動ライブリロード対応）
uk browser game.rb

# 10. 静的 Web サイト / マルチゲームポータルとして書き出し（GitHub Pages 等へそのまま公開可能）
uk export web dist/ game.rb --release

# 11. 配布用単一バイナリのビルド
uk build game.rb -o my_game.exe

# 12. 永続セーブ設定の初期化・サードパーティライセンス表記の出力
uk save-init game.rb
uk licenses -o THIRD_PARTY_NOTICES.txt
```

---

## 🎵 サウンドシステム仕様

### 1. Ruby 再生 API
| メソッド | 説明 |
|---|---|
| `sfx(id_or_spec, channel = -1, volume = 1.0, pitch = 1.0)` | 効果音を再生。`@SFX` の整数ID・シンボル名（`:explode` 等）、内蔵プリセット（`:jump` 等）、インライン文字列（シンセレシピ `"wave:square freq:440->880 dur:0.15 env:decay"` または MML）を指定可能。`channel = -1` で自動割り当て（8ch）、`pitch` で音程倍率（`0.25..4.0`）を指定。 |
| `tone(freq, dur = 0.1, wave = :square, vol = 0.5, slide = 0.0)` | 周波数（Hz）・長さ（秒）・波形・音量・ピッチスライドを指定して単音を直接再生。 |
| `stop_sfx(channel = -1)` | 効果音を停止（`channel = -1` で全チャンネル停止）。 |
| `music(id_or_name, loop = true, volume = 1.0)` | `@MUSIC` で定義した BGM（整数ID または `:bgm_main` 等のシンボル名）を再生（`nil` または `-1` で停止）。 |
| `stop_music()` | 再生中の BGM を停止。 |
| `master_vol(v = nil)` / `sfx_vol(v = nil)` / `music_vol(v = nil)` | 全体・SFX・BGM 音量の取得および設定（`0.0..=1.0`）。引数省略時は現在値を `Float` で返す。 |

### 2. プリセット効果音（`:preset`）
効果音をゼロから組まなくても、スプライトの絵文字感覚ですぐに気持ちいいレトロSEが鳴らせます。
- `:jump` : ジャンプ上昇音
- `:coin` / `:pickup` : コイン・アイテム取得チャイム
- `:laser` / `:shoot` : レーザー・ショット発射音
- `:explode` / `:explosion` / `:boom` : 爆発・重低音ノイズ
- `:hit` / `:damage` / `:hurt` : 被ダメージ・打撃音
- `:powerup` : パワーアップ・アルペジオ
- `:select` / `:blip` / `:cursor` : UI選択・カーソル移動
- `:confirm` / `:ok` / `:decide` : 決定音
- `:cancel` / `:back` / `:no` : キャンセル音
- `:click` : 超短パーカッション・クリック音
- `:slash` / `:sword` / `:swing` / `:cut` : 斬撃・スイング音
- `:splash` / `:water` / `:bubble` : 水しぶき・泡音
- `:clear` / `:win` / `:victory` / `:stage_clear` : ステージクリア・勝利ジングル
- `:gameover` / `:lose` : 敗北・ゲームオーバー下降和音
- `:heal` / `:recover` / `:potion` : 回復音
- `:miss` / `:error` / `:ng` / `:buzzer` : ミス・ブザー音
- `:pause` : ポーズ音
- `:dash` / `:boost` / `:warp` : ダッシュ・ワープ音
- `:bell` / `:chime` / `:ring` : ベル・チャイム音
- `:step` / `:walk` / `:footstep` : 足音

ピッチ指定（`sfx(:coin, -1, 1.0, 1.25)`）やインライン調整も可能です：
```ruby
sfx("jump pitch=1.5")
sfx("wave:square freq:440->880 dur:0.15 env:decay")
```

### 3. リソース定義記法（`__END__` 以降）

#### ① `@SFX <id_or_symbol>`（効果音・フレーズ定義）
整数 ID だけでなく、名前付きシンボル（`@SFX :explode` 等）でも定義できます。

```ruby
__END__
# シンセレシピ記法（Key-Value）
@SFX :laser
wave:square freq:880->220 dur:0.12 env:decay vol:0.8

# MML / 音符列記法（複数行・1行両対応）
@SFX :fanfare
wave=pulse speed=4
c3 e3 g3 c4 g3 e3 c3:fade

@SFX 1 wave=pulse speed=3 c2 c4:slide

# プリセットをカスタム調整して名前付き定義
@SFX :high_jump :jump pitch=1.2 speed=1.0
```

- **波形 (`wave:` / `wave=`)**: `square` (矩形波), `pulse` (25%パルス), `pulse12` (12.5%パルス), `triangle` / `tri` (三角波), `saw` (ノコギリ波), `noise` (ノイズ), `organ` (オルガン), `phaser` (フェイザー), `sine` (サイン波) の全 9 波形
- **シンセレシピ項目**: `wave:`, `freq:`（単一周波数または `440->880` スイープ）, `dur:`（秒または `150ms`）, `env:`（`decay`, `attack`, `flat`, `punch`, `drop`, `vibrato`, `arp`）, `vol:`, `slide:`
- **MML ノートエフェクト**: `:fade` (減衰), `:slide` (前の音からポルタメント), `:vib` (ビブラート), `:drop` (音程急降下), `:arp` (高速アルペジオ)

#### ② `@MUSIC <id_or_symbol>`（BGM・パターンシーケンサ定義）
**マルチトラック MML 記法**:
```ruby
@MUSIC :bgm_main
ch0 wave=square vol=4 T140 L8 O4 c e g > c < g e c e
ch1 wave=tri    vol=6 T140 L4 O3 c c g g
ch2 wave=noise  vol=2 T140 L8 O2 c r >>> c r <<<
```
- `T<bpm>`: テンポ指定
- `L<len>`: 基本音長（4: 4分音符, 8: 8分音符 等）
- `O<oct>` / `<` / `>`: オクターブ指定・上下移動

**トラッカー風パターン記法**:
各チャンネルで同時に鳴らす `@SFX` の ID を行ごとに並べて記述することもできます（`.` または `-` は休符）。
```ruby
@MUSIC 1
# ch0 ch1 ch2 ch3
10  11  12  .
13  11  14  .
```

#### ③ `@WAV <id>` / `@OGG <id>`（外部音声埋め込み）
`uk encode` コマンドで外部の `.wav` や `.ogg` を Base64 化してスクリプト内に直接埋め込めます。

---

## 🎨 グラフィック・API リファレンス概要

詳細な引数仕様・全 API 一覧は **[docs/api.md](docs/api.md)**、mrubyedge で利用可能な Ruby 標準メソッド一覧は **[docs/mrubyedge_api.md](docs/mrubyedge_api.md)** を参照してください。

### シーン管理（クラスベース / トップレベル）
- `run(scene_obj, reset_state: true)` / `scene(...)` : `update` / `draw` を持つオブジェクトへフレーム境界で安全に遷移（ダックタイピング対応）
- `current_scene` : 現在アクティブなシーンオブジェクトを取得

### 描画プリミティブ & ステート（位置引数・半透明 `alpha` 対応）
- `cls(col = 0, alpha = 1.0)` : 画面・サーフェスクリア（`cls(nil)` で透明クリア）
- `pset(x, y, col = 7, alpha = 1.0)` : 点描画
- `line(x0, y0, x1, y1, col = 7, width = 1, alpha = 1.0)` / `polyline(points, col = 7, width = 1, alpha = 1.0)` : 直線・折れ線
- `rect(x, y, w, h, col = 7, width = 1, alpha = 1.0)` / `rectfill(x, y, w, h, col = 7, alpha = 1.0)` : 矩形・塗りつぶし矩形
- `circ(x, y, r, col = 7, alpha = 1.0)` / `circfill(...)` : 円・塗りつぶし円（別名 `circle` / `circlefill`）
- `oval(x, y, rx, ry, col = 7, alpha = 1.0)` / `ovalfill(...)` : 楕円・塗りつぶし楕円（別名 `ellipse` / `ellipsefill`）
- `tri(...)` / `trifill(...)` / `quad(...)` / `quadfill(...)` / `poly(...)` / `polyfill(...)` : 三角形・四角形・多角形
- `spr(id, x = 0, y = 0, flip_x = false, pal = nil, rotate = 0.0, scale = 1.0, alpha = 1.0)` : スプライト描画（整数ID、`:name` シンボル、内蔵絵文字文字列に対応。`pal` で一時パレットスワップ）
- `spr_ex` / `spr_ext` / `spr_rot` : 上下反転（`flip_y`）や縦横独立スケール（`scale_x`, `scale_y`）を含む拡張スプライト描画
- `spr_clip(id, x, y, u, v, w, h, ...)` / `blt(...)` : スプライトやバンクの矩形切り抜き描画
- `spr_id(name, frame = 0, loop = true)` : 名前付きスプライト・アニメーションフレームからスロットIDを解決
- `map([layer,] cel_x, cel_y, sx, sy, cel_w, cel_h)` / `map_use(:name)` / `map_reset` / `map_size` : 複数レイヤー・名前付き `@MAP` 対応のタイルマップ描画・操作
- `mget(cel_x, cel_y)` / `mset(cel_x, cel_y, val)` / `mdel(cel_x, cel_y)` / `mfind(tile)` / `map_objects(filter_type = nil)`（別名 `objects`）: セル取得・書換・検索・配置オブジェクト取得
- `print_text(text, x, y, col = 7, size = nil, alpha = 1.0, align = :left, outline = nil, shadow = nil)` : 日本語（美咲 / 東雲）＋英数＋絵文字テキスト描画（`text_width` / `text_height` 対応）
- `camera(x = 0, y = 0)` / `clip(x, y, w, h)` / `blend(mode = :normal)` : カメラ・クリッピング・ブレンドモード（`:normal` / `:add` / `:mul` / `:erase`）
- `pal(c0, c1)` / `palt(col, transparent)` / `pal_bank(id = 0)` / `spr_bank(id = 0)` / `map_bank(id = 0)` : パレット置換・透過色・カスタムパレット（`@PALETTE`）・バンク切替

### 高解像度・視差スクロール背景（`bg` / `@BG`）
- `bg(id_or_name, x = 0, y = 0, dim: 0.0, scroll_x: 0.0, loop_x: false, mirror_x: false, ...)` : 内蔵 8 プリセット（`:sky`, `:mountain`, `:forest`, `:cave`, `:city`, `:space`, `:cyber`, `:training`）および `@BG` 外部画像を描画

### オフスクリーン描画 & ピクセル破壊可能地形サーフェス（`Surface`）
- `create_surface(w, h, mode = :gpu)` / `free_surface(surf)` / `clear_surface(surf, col = nil)` / `render_to(surf) { ... }` / `draw_surface(surf, x, y, ...)` : ライトマップ・影・残像などのオフスクリーン描画
- `:pixel` モード専用クエリ: `pget(x, y)` / `surface_pget` / `surface_pset` / `surface_swap` / `surface_solid?` / `surface_circle_solid?` / `surface_raycast` / `surface_count`

### 永続セーブデータ（デスクトップ JSON / Web `localStorage`）
- `config(save_id: "my_game", save_salt: "a3f8c21d")` を設定（`uk save-init` で自動追記可能）した上で、`save_set(key, val)` / `save_get(key, default = nil)` / `save_del` / `save_has?` / `save_keys` / `save_clear` でハイスコアや進捗を永続保存

### 入力 & システム
- `btn(id, player = 0)` : 押し続け判定（未定義の指定で `ArgumentError`）
  - 方向ボタン: `:left`, `:right`, `:up`, `:down`（矢印キー / ゲームパッド）
  - アクションボタン: `1`（Z / パッドボタン1）, `2`（X / パッドボタン2）
  - マウス: `:mouse_l` (左クリック), `:mouse_r` (右クリック), `:mouse_m` (中クリック)
  - フルキーボード: `:tab`, `:ctrl`, `:shift`, `:alt`, `:space`, `:enter`, `:escape`, `:backspace`, `:del`, `:key_a`..`:key_z`, `:key_0`..`:key_9`, `:f1`..`:f12` 等のシンボルに対応
- `btnp(id, player = 0)` : このフレームで新たに押された瞬間判定（クリック検出や単発アクションに最適）
- `gamepad_count` : 接続されているゲームパッド台数（`0..4`）
- `mouse_x` / `mouse_y` / `mouse_wheel` / `show_mouse(visible = true)` : 仮想画面基準のマウス入力・カーソル制御
- `fps` / `wasm?` / `arg(key, default = nil)` / `restart`（別名 `reset`） : フレームレート・WASM環境判定・実行時引数取得・リスタート

### デバッグ機能 & ショートカット
- **`F3` キー**: 実行中にいつでも画面右下に現在の **FPS 値（フレームレート）** を表示・非表示トグル可能。
- **`F5` または `Ctrl+R`（macOS: `Cmd+R`）**: ゲームを**先頭からリスタート**。普段スクリプト保存時のホットリロードではシーンや変数の進行状態が維持されますが、このショートカットまたは `restart` API を呼ぶことで、いつでも最初からやり直すことができます。
- **`F8` キー**: **GIF録画の開始地点をリセット**。リングバッファをクリアし、この瞬間から最大10秒間の録画を開始します。
- **`F9` キー（または `Shift+F12`）**: **アニメーションGIFを保存**。直近最大10秒間（または `F8` 押下時点から現在まで）の画面を 30FPS アニメーション GIF として `screenshots/screenshot_XXX.gif` に連番保存します。
- **`F12` キー**: 現在の画面を**スクリーンショット撮影**。`screenshots/screenshot_XXX.png` にピクセルパーフェクトな PNG 形式（設定のウィンドウ倍率に応じたスケール）で連番保存されます。

---

## 🖥️ 画面解像度・倍率・フォント・セーブ設定 (`config`)

ゲームの冒頭（トップレベル）で `config` を呼び出すことで、画面解像度やウィンドウ倍率、スプライトスケール、標準フォントサイズ、パレット、セーブ設定を柔軟にカスタマイズできます。

```ruby
config(
  width: 640,            # 仮想画面の横解像度（デフォルト: 256）
  height: 480,           # 仮想画面の縦解像度（デフォルト: 256）
  scale: 1.5,            # ウィンドウの表示倍率（デフォルト: 2.0）
  sprite_scale: 2.0,     # spr / map のグローバルスケーリング値（デフォルト: 1.0）
  text_size: 16,         # デフォルト文字サイズ（省略時は 8、16 指定時のみ 16px 東雲ゴシック）
  title: "My Game",      # ウィンドウタイトル
  show_fps: true,        # 画面右下に FPS を常時表示（F3キーでも切り替え可能）
  palette: 0,            # 起動時の標準カラーパレットバンク（@PALETTE id、デフォルト: 0）
  save_id: "my_game",    # 永続セーブデータ用のゲーム識別子（save_salt とセットで指定）
  save_salt: "a3f8c21d"  # セーブデータ衝突防止・互換バージョン管理用ソルト
)
```

### フォントシステム（美咲フォント & 東雲ゴシック 16 & Twemoji）
- **8x8 美咲フォント**: レトロ携帯機や 256x256 の低解像度画面に最適化された超小型漢字・かなフォント（デフォルト）。
- **16x16 東雲ゴシック**: PC-98 / 90年代レトロPC風の高品位な 16x16 漢字・かな・英数フォント（Public Domain）。JIS第1・第2水準をバイナリ内蔵。
- **16x16 Twemoji 絵文字**: テキスト内の絵文字（🐰🐢⭐など）も自動的にテキストサイズに合わせてジャストサイズで埋め込み描画されます。
- **個別サイズ指定**: `print_text("STATUS", x, y, col, 8)` のように位置引数で指定することで、16px 設定の画面でも部分的に 8px フォントを混在描画できます。

### `sprite_scale`
- `sprite_scale: 2.0` を指定すると、既存の 16x16 スプライトやタイルマップが自動的に 32x32px サイズ（Stardew Valley や Enter the Gungeon のような現代的レトロゲームの手法）で描画されます。個別 `spr` 呼び出しで倍率をオーバーライドすることも可能です。

---

## 🎨 開発ワークフロー（ライブプレビュー・エディタ & パックシステム）

Usakame は **「1ファイルで配布・共有できる手軽さ」** と **「快適なアセット制作・リアルタイム確認」** を両立しています。

```
          [ コードエディタ (VSCode) / AI エージェント ]
                                │
                           編集・保存
                                ▼
                             game.rb  ◄── [ 内蔵スプライトエディタ (uk edit) ]
                 (+ 任意で game.spr / .map / .sfx)
                                │
                ┌───────────────┴───────────────┐
                ▼                               ▼
         [ uk run game.rb ]          [ uk preview game.rb ]
       (自動マージ & ホットリロード)    (SPR / SFX / MAP 統合ライブプレビュー)
```

### 1. 統合ライブプレビュー（`uk preview` / `uk spr` / `uk sfx` / `uk map`）
- `uk preview game.rb` を起動すると、1つのウィンドウ内で **`SPR` / `SFX` / `MAP` のタブ切替（`Ctrl+Tab`）** ができるホットリロード付きライブプレビューが開きます。
- コードやテキスト定義（`@SPRITE`, `@SFX`, `@MUSIC`, `@MAP`）を保存するたびに即座に再描画・試聴でき、ヘッダーの `[ > RUN ]` ボタンからゲーム本体を起動することもできます。

### 2. 内蔵スプライトエディタ（`uk edit`）
- スプライト（`@SPRITE`）を GUI でドット編集・確認したい場合は、内蔵スプライトエディタ（`uk edit game.rb`）を利用できます。
- 単一ファイル構成の `game.rb` でも、Ruby コードや他のセクションを壊さず `__END__` 内の該当 `@SPRITE` ブロックだけを書き換える**非破壊インプレース保存**（分離構成時は `.spr` 保存）に対応しています。

### 3. 分離開発と 1 ファイル集約（`uk pack` / `uk unpack`）
外部ファイル（`.spr` / `.map` / `.sfx`）に分離して開発している場合でも、`uk run` が自動的にマージしてホットリロードします。配布時はいつでも 1 ファイルに統合できます。
- **パック（Pack）**:
  ```bash
  uk pack game.rb -o my_game_packed.rb
  ```
  外部の `.spr` / `.map` / `.sfx` などのリソースを `__END__` 以降にすべて統合した、配布用シングルスクリプトを出力します。
- **アンパック（Unpack）**:
  ```bash
  uk unpack my_game_packed.rb
  ```
  1ファイルにパックされたスクリプトからリソースを `.spr` / `.map` / `.sfx` に安全に分離展開します。

---

## 🛠️ CLI ツール (`uk`)

```bash
# スクリプトをネイティブ実行（外部リソース含むマルチファイル・ホットリロード付き）
uk run game.rb

# 統合ライブアセットプレビューを起動（SPR / SFX / MAP タブ切替）
uk preview game.rb

# 内蔵スプライトエディタを起動
uk edit game.rb

# 外部リソースをシングルスクリプトにパック（1ファイル配布用）
uk pack game.rb -o standalone_game.rb

# シングルスクリプトから外部リソースを分離展開
uk unpack standalone_game.rb

# 静的 HTML / WASM サイトまたはマルチゲームポータルを生成
uk export web dist/ game.rb --release

# 配布用スタンドアロンバイナリ生成（外部アセット不要の1実行ファイル）
uk build game.rb -o my_game.exe

# ブラウザ向けローカル配信（ライブリロード付き）
uk browser game.rb

# 永続セーブ設定（save_id / save_salt）を config(...) に自動追記
uk save-init game.rb

# サードパーティライセンス表記（THIRD_PARTY_NOTICES.txt）を出力
uk licenses -o THIRD_PARTY_NOTICES.txt

# 画像（PNG）や音声（WAV/OGG）を Base64 リソースブロックにエンコードして出力
uk encode my_icon.png --id 0
uk encode se.wav --id 10
```

---

## 📂 サンプルスクリプト

Usakame には、アクション・パズル・カードゲームなどの実践的なゲームサンプルや、演出・アルゴリズム集、各機能別のデモコードが豊富に用意されています。

各サンプルの詳細一覧や学べるポイント、実行方法については **[examples/README.md](examples/README.md)** をご覧ください。

```bash
# サンプル集を展開
uk examples

# 代表的なゲームサンプルの実行
uk run examples/platformer.rb     # 2D横スクロールアクション
uk run examples/rabbit_knight.rb  # 見下ろし型アクションRPG
uk run examples/survivors.rb      # 全方位弾幕サバイバー
```

---

## 📜 ライセンスと制作ゲームの配布・商用利用について

- **エンジン本体**: **MIT License**（全文は [LICENSE](LICENSE) を参照）
- **ユーザーが作成したゲーム（`.rb` スクリプトおよび独自アセット）**:
  - あなたが記述した `.rb` スクリプトおよび独自に作成したアセット（`@SPRITE`, `@MAP`, `@SFX`, `@MUSIC`, `@BG` 等）の著作権は **100% ゲーム作者に帰属**します。
  - **商用・非商用・有償販売（Steam / itch.io / BOOTH / GitHub Pages 等）・改変・再配布すべて自由**で、ロイヤリティや利用料は一切不要です。
- **`uk export web` / `uk build` でランタイム込み配布する場合**:
  - 出力される Web サイト（`uk.wasm`）やスタンドアロン単一バイナリには、MIT ライセンスの Usakame エンジン・依存ライブラリおよび Twemoji 絵文字アトラス（CC-BY 4.0）・内蔵フォントが含まれます。
  - `uk export web` と `uk build` は、必須の著作権・帰属表記をまとめた **`THIRD_PARTY_NOTICES.txt`** を出力先へ自動生成します（`uk licenses -o THIRD_PARTY_NOTICES.txt` でいつでも再出力可能）。
  - Web エクスポートではそのまま公開するだけで、デスクトップ単一バイナリ配布では自動生成された `THIRD_PARTY_NOTICES.txt` をバイナリに添えるだけで、商用・非商用を問わず適法に配布・販売できます。
- **サードパーティ・同梱アセットの権利一覧**: 詳細は **[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)** を参照してください。
  - [mrubyedge](https://github.com/mrubyedge/mrubyedge) - MIT License
  - [mruby-compiler2](https://github.com/hasumikin/mruby-compiler2) (HASUMI Hitoshi 氏) - MIT License
  - [mruby-compiler2-sys](https://github.com/mruby/mruby-compiler2-sys) (Uchio Kondo 氏) - MIT License
  - [Prism](https://github.com/ruby/prism) (Ruby Core Team) - MIT License
  - [macroquad](https://github.com/not-fl3/macroquad) / [miniquad](https://github.com/not-fl3/miniquad) - MIT OR Apache-2.0
  - [agentic-gamedev-skills](https://github.com/abagames/agentic-gamedev-skills) (abagames 氏) - MIT License（同梱スキル `usakame-gamedev` のベースとして改変・利用）
  - 内蔵フォント:
    - 美咲ゴシック第2 (8x8): M+ FONTS License（門真 なむ 氏制作）
    - 東雲ゴシック (16x16 / 8x16): Public Domain（古川 泰人 氏 / `/efont/`）
  - 内蔵絵文字: Twemoji (Copyright 2020 Twitter, Inc and other contributors, CC-BY 4.0 — 16×16 RGB555 ピクセルアトラスへ改変収録)
