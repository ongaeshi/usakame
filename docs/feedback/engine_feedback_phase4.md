# Usakame Engine & mrubyedge 開発フィードバック・改善要望メモ（Phase 4: 51〜60）

Phase 3（`docs/engine_feedback_phase3.md`）で対応された新機能（サウンド合成＆再生 `@SFX`/`@MUSIC`/`sfx`/`music`/`tone`/`master_vol`、`draw_surface` の `scale:`/`rot:` 修正、非対話アセット検証 CLI `uk spr`/`uk sfx`、新入力 API `btn(:left..)`/`btn(1..2, player)`）を全面活用し、完全新作8本＋DX進化版2本の計10本（No.51〜60）を連続制作した振り返りです。

---

## 1. Phase 4 新機能・CLI ツールで劇的に良くなった点

### ① サウンド合成・再生 API（`@SFX` / `@MUSIC` / `sfx` / `music` / `tone` / `master_vol`）
- **「無音」から「音ゲー・DAW・予兆アクション」への飛躍**:
  - **`51_crypt_of_the_beat.rb`**: `@MUSIC` のテンポとゲームループのビート判定を同期させ、連続成功時の `sfx(:beat_ok, -1, vol, pitch)` による音階上昇でリズムゲームの快感が成立した。
  - **`56_synth_groovebox_dx.rb`**: `tone(freq, dur, wave, vol, slide)` により 8 波形のステップシーケンサー＆スケール固定 XY パッドを外部音源ファイルゼロで構築でき、`master_vol` / `sfx_vol` ミキサーも即座に組み込めた。
  - **`55_cyber_punch_champs.rb` / `53_chrono_clone_lab.rb`**: 敵の攻撃予兆を `@SFX` の固有音色で聴き分けたり、クローンごとに異なるピッチでジャンプ音を再生したりと、ゲームプレイの核に音を直結できた。
- **場面に応じた動的 BGM 切替（`music`）**:
  - **`51` / `52` / `57` / `59` / `60`**: ボス戦突入、エリア移動、ピンチ状態、マルチボール突入に合わせて `music(:boss_bgm)` や `music(:pinch_bgm)` へシームレスに切り替えられ、演出の緩急が劇的に向上した。

### ② `draw_surface` の `scale:` / `rot:` 修正
- **低解像度 `:pixel` シミュレーション・ミニマップの高速拡大**:
  - **`54_aether_tide_command.rb`**: `96x54` の `:pixel` 流体シミュレーションサーフェスを `draw_surface(@fluid_surf, ox, oy, scale: 4.0)` で `384x216` px としてくっきり高速拡大描画できた（Phase 3 で必要だった `rectfill` 二重ループが不要になった）。
  - **`52_echo_cavern.rb` / `60_celestial_odyssey.rb`**: `20x12` や `24x16` の `:pixel` ミニマップを `scale: 3.0` で HUD に拡大表示でき、描画コードが数行で済むようになった。
- **回転サーフェス演出（`rot:`）**:
  - **`59_cyber_pinball_dx.rb`**: 盤面中央の回転ルーレット円盤を `draw_surface(@roulette_surf, ..., rot: @roulette_ang, scale: 1.25)` で滑らかに回転描画できた。

### ③ 非対話アセット検証 CLI（`uk spr` / `uk sfx`）
- **`uk spr` によるスプライト即検証**:
  - ゲームを起動せずに全スプライト・全アニメーションフレームを市松背景付き PNG で一覧確認でき、`55_cyber_punch_champs.rb` の `48x48` 6フレームや `51` / `52` / `60` の多数キャラの視認性・アニメーション整合を一瞬でチェックできた。
- **`uk sfx` による無音・音割れゼロ保証**:
  - 全 `@SFX` / `@MUSIC` の Duration・Peak・RMS・クリッピング有無・無音判定が数値と波形/ピアノロール PNG で自動確認でき、AI 制作でも「鳴らない音」や「音割れする音」を事前にゼロにできた。

### ④ 新入力 API 仕様（`btn(:left..)` / `btn(1..2, player)`）と `verify_game.py` の静的ガード
- 旧整数ボタン ID（`btn(0)` 等）が禁止・静的検査化されたことで、方向シンボルとアクション整数 `1`/`2` の混同がなくなり、2P 対応（`57_chroma_chain_duel.rb`）も明快に記述できた。

---

## 2. Phase 4 で新たに踏んだ制約・気づき・今後の改善要望

### ① `@MUSIC` の MML パターンと曲長・テンポ感の検証支援 【対応済み (`85b272f`)】
- **気づき**: `@MUSIC` で `ch0`（メロディ）と `ch1`（ベース）・`ch2`（ドラム）の記述長（小節数）がズレると、ループの繋ぎ目でベースやドラムが途中で切れたりズレたりする。
- **改善要望**: `uk sfx` の `@MUSIC` サマリにおいて、各チャンネル（`ch0`〜`ch3`）ごとの拍数・秒数を併記し、チャンネル間で長さが不一致の場合に `[WARNING]` を出してくれると、MML 作曲時のループズレを 100% 機械的に防げる。
- **対応内容**: `MusicData`（`src/sound.rs`）の合成時に各チャンネル（`ch0`〜`ch3`）の演奏秒数・サンプル数およびテンポ基準の拍数（パターン行記法時はステップ数）を算出・保持するよう拡張し、`uk sfx`（`src/preview.rs`）の `@MUSIC` サマリおよびライブプレビュー画面でチャンネル別の拍数・秒数を併記、有効な複数チャンネル間で曲長が一致しない場合に `[WARNING]` を出力するよう対応した（`src/sound.rs`, `src/preview.rs`, `src/tests.rs`, `docs/api.md`）。

### ② `:pixel` サーフェスの矩形一括クリア・一括転送のさらなる快適化
- **気づき**: `54_aether_tide_command.rb` で `96x54` セルを毎更新ごとに `surface_pset` で 5,184 回呼び出す場合でも十分実用速度で動作したが、`uk check -g -f 480` の実行時間は他のゲームよりやや長め（数秒）になった。
- **改善要望**: 変化したピクセルのみ `surface_pset` する差分更新が書ければベストだが、エンジン側に `surface_load_array(surf, flat_array)` のように 1 次元配列から一括転送できる API があると、セルオートマトンやプロシージャル生成のさらなる高速化が見込める。

### ③ `uk spr` / `uk sfx` の一括検証オプション 【対応済み (`85b272f`, `f447fff`)】
- **気づき**: 10本連続制作のように複数ファイルを検証する際、`uk sfx` は対象に `@SFX` / `@MUSIC` が無いと終了コードを確認する必要がある。`--quiet` や `--check-only`（画像出力なしでクリッピング・無音エラー時のみ非ゼロ終了）モードがあると、`scripts/verify_game.ps1` に統合して毎回の検証をさらに自動化できる。
- **対応内容**: `uk spr` / `uk sfx`（および新設の `uk map`）に `--check-only`（`--check`：PNG 出力や音声再生を行わず検証のみ実行し、対象アセット定義 0 件時は SKIP 扱いで終了コード 0、`uk sfx` のクリッピング・無音や `uk map` の未定義タイル参照など異常検出時のみ非ゼロ終了）と `-q` / `--quiet`（正常時のサマリ出力を抑制し、`[WARNING]`・エラー時のみ出力）を実装した（`src/cli.rs`, `src/preview.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`）。

### ④ サンドボックス環境（Windows）における `save_set` のパスフォールバック 【対応済み (`c1071ff`)】
- **現象**: `uk run ... --screenshot` を標準サンドボックス内で実行すると `%APPDATA%\usakame\saves` のディレクトリ作成が OS アクセス拒否となり `[save] Failed to write save data` 警告が出ることがある（ゲーム実行とスクリーンショット保存自体は正常に続行する）。
- **改善要望**: 環境変数 `USAKAME_SAVE_DIR` 等でセーブ先を上書きできると、CI やサンドボックス環境での永続セーブテストもクリーンに行える。
- **対応内容**: `SaveStore`（`src/save.rs`）の保存先ディレクトリ解決において環境変数 `USAKAME_SAVE_DIR` による上書きをサポートし（`custom_dir` 明示指定時および `uk check` 等のヘッドレスインメモリ動作は従来通り維持）、サンドボックスや CI 環境で任意の書き込み可能ディレクトリへクリーンに永続セーブできるよう対応した（`src/save.rs`, `docs/api.md`）。

### ⑤ 非対話マッププレビュー CLI（`uk map` / `uk preview map`） 【対応済み (`5dd09db`, `f447fff`, `818cf0b`)】
- **背景**: `@MAP` やテキスト文字列配列のマップ記述は人間・AI ともに作成・レビューしやすく、現時点では重い GUI タイルマップエディタの拡充よりも、非対話でマップ全体像を確認できる CLI の方が開発サイクルに直結する。
- **改善要望**: `uk spr` / `uk sfx` と同じ体系で `uk map game.rb -s tmp/map.png`（`uk preview map` の短縮エイリアス）を用意し、ゲームを起動・進行させることなく `@MAP` 全体のタイル配置・繋がり・未設定セルを一発で PNG 出力＆寸法検証できるようにすると、探索型ゲームやパズルのデバッグ効率がさらに向上する。
- **対応内容**: 前段として名前付き複数マップ `@MAP :name`・マップ別 `@OBJECTS :name`・ランタイム API（`map_use` / `use_map`, `map_reset`, `map(:layer, ...)` 直接描画, `map_size`, `mfind`, `map_objects` / `objects`）および `map` 描画のビューポート事前カリングを整備した（`5dd09db`）。その上で `uk map [game.rb] [:stage1] [-s [out.png]] [--scale N] [--check-only] [-q]`（`uk preview map` エイリアス）を実装し、全マップ一覧／指定マップ単体のタイル配置・座標ルーラー・空セルチェッカー・未定義スプライト警告枠・`@OBJECTS` オーバーレイの PNG 出力および数値検証に対応した（`src/main.rs`, `src/cli.rs`, `src/preview.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ⑥ `uk preview` のホットリロード付きライブビューワモード（`-s` なし時） 【対応済み (`818cf0b`, `6b34a4a`)】
- **背景**: 現在は「ゲーム本編をホットリロードする `uk run`」と「PNG を1回出力して終了する `uk preview -s`」の間が抜けており、スプライトの1ドット修正や `@SFX` / `@MUSIC` の数値調整をリアルタイムに確認する専用ウィンドウがあるとさらに快適になる。
- **改善要望**: `uk preview <kind> game.rb` で `-s`（画像出力）を省略した場合、ホットリロードが有効なライブビューワウィンドウを起動するモードを追加する：
  - `uk preview spr`: 全スプライト＆`---` アニメーションをリアルタイム再生表示し、保存即反映。
  - `uk preview sfx`: 波形／ピアノロール一覧を表示し、クリック試聴に加えて保存時に変更があった `@SFX` / `@MUSIC` を自動再生（MML・シンセレシピのライブコーディング環境）。
  - `uk preview map`: `@MAP` 全体をライブ表示し、マップ定義の書き換えを即座に確認。
- **対応内容**: 役割が重複していた旧 `uk viewer`（`examples/viewer.rb`）を廃止して CLI 体系を整理し、`uk preview [spr|sfx|map] [script.rb]`（および短縮 `uk spr` / `uk sfx` / `uk map`）で非対話フラグ（`-s`, `--wav`, `--check-only`, `--no-play`）を省略した際に Macroquad ベースのホットリロード付き統合ライブプレビューウィンドウ（`<kind>` 省略時は `SPR` 始まり、左上 `[ SPR ]` `[ SFX ]` `[ MAP ]` タブまたは `Ctrl+Tab` でモード切替可能）を起動するよう実装した（構文エラーや一時的なシンボル欠損時もクラッシュせずエラーバナー表示で待機・自動復帰）。
  - `spr`: 単体フォーカス拡大＆下部フレームストリップでのリアルタイムアニメ再生（一時停止・コマ送り・FPS変更・背景/1pxグリッド切替・ホイール倍率変更）およびカード一覧ドリルダウンに対応。
  - `sfx`: 波形・4ch ピアノロール・再生位置インジケータ表示での試聴に加え、ホットリロード時に前回から変更・新規追加された `@SFX` / `@MUSIC` を自動検出してフォーカス＆即座に自動再生するライブコーディング環境を実装。あわせて `--wav [out.wav]` による合成 WAV 音声書き出しも新設した。
  - `map`: ズーム倍率・パン位置を維持したままでのホットリロード反映、グリッド／`@OBJECTS` 表示切替、複数 `@MAP` のタブ・キー切替に対応。
  - さらに `uk spr` / `uk sfx` / `uk map` / `uk run` の `-s`・`--wav`・`--gif` で出力パス引数を省略可能にし、既存ファイルを避けて `screenshots/<stem>_..._001.png` / `.wav` へ自動連番保存する機能（ソース誤上書き防止ガードおよびライブウィンドウ内 `F12` / `S` / `W` ワンキー連番保存含む）を追加した（`src/preview.rs`, `src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。
