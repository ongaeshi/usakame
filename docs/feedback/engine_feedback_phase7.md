# Usakame Engine & mrubyedge 開発フィードバック・改善要望メモ（Phase 7: 77〜80 最新自律フロー実戦編）

Phase 6（[`engine_feedback_phase6.md`](engine_feedback_phase6.md)）および Phase 6.1（[`engine_feedback_phase6_1.md`](engine_feedback_phase6_1.md)）で整備された最新自律開発基盤（クラスベースシーン + 1引数 `uk_verify_once(scene)` / `uk_verify(scene)` / `check_balance(scene)`、`--jobs auto`、`--stop-on-event`、`time_to_first_death`、`--capture-on`＋`--capture-pad`）を、Phase 7 の **No. 77〜80**（`games/77_tenpai_dungeon.rb`、`games/78_shisen_blitz.rb`、`games/79_search_for_santa.rb`、`games/80_hiruka_and_witch.rb`）で連続実戦投入した感想・知見・改善要望の記録です。

---

## 1. Phase 6 / 6.1 改善機能の実戦投入で劇的に効果があった点

### ① クラスベースシーン ＆ 1引数 `uk_verify_once(scene)` による単体テスト内蔵
- 従来の「計測用グローバル変数の二重管理（`$hp`, `$score` 等の同期）」を完全に廃止し、`TitleScene` / `GameScene` / `EffectSystem` + `$cfg` の純粋なクラス構成だけで `uk_verify(scene)` / `check_balance(scene)` を完結できた。
- `uk_verify_once(scene)` に麻雀エンジン（8枚手牌の面子分解・役判定・役満3種・四対子・不正手・テンパイ待ち列挙）の **11項目の単体自動テスト** を組み込んだことで、`--seeds 1..20` でも先頭1回だけ高速実行され、ルールバグを即座に機械検知できた（実際に後述の暗黙ハッシュ引数の挙動差を初回実行で即キャッチできた）。

### ② `--capture-on ron,yakuman,clear --strip --capture-pad 2` の圧倒的な検収効率
- フレーム番号を当て推量せず、**大三元役満（#399〜#403）** と **立直ロン反撃（#600〜#604）** の発動前後2フレームを1枚のストリップ PNG へ自動収録できた。
- 演出フラッシュ・立直棒・報酬3択画面への遷移が一目で確認でき、検収レポートの説得力と視覚バグ検出力（`DRAW` ラベルとカーソル矢印の微小重なりや、48px牌上の `万` の下端接触を即発見・修正）が一段上がった。

### ③ `--stop-on-event clear,dead` ＆ `time_to_first_death` による反復調整の明快さ
- `bot=idle`（平均 1716F・20/20 死亡）や `bot=mash`（平均 941F・20/20 死亡）が敗北フレームで即座に打ち切られるため、アブレーション調整の数値解釈が極めてクリアになった。
- 20シード統計の `rons: 0.00` という異常値から即座に `@hand[0, 7]` のサイレントバグを特定し、修正後に `rons: 2.65`・クリア率 `5% -> 70%` へ劇的改善できた。

### ④ `uk sfx --check-only` の 4ch 拍数チェック ＆ 日本語美咲フォントの表現力
- 初版の `@MUSIC` 記述ミスを「4ch拍数不一致 `[WARNING]`」で即検知でき、修正後に `:bgm_main`（T132）・`:bgm_boss`（T154）ともに **全4ch 16.00拍完全一致・音割れゼロ** を機械保証できた。
- `print_text` の美咲フォントで `一〜九`・`万`・`白`・`發`・`中` を直接描画できたため、スプライトスロットを圧迫せずに視認性の高い42×56pxの麻雀牌 UI を構築できた。

---

## 2. 次期エンジン・mrubyedge・CLI 改善要望サマリ（優先度別） 【usakame 本体側4項目対応済み / 外部リポジトリ1項目メモ】

| 優先度 | ステータス | カテゴリ | 改善要望タイトル | 主な効果・解決する課題 |
| :---: | :---: | :--- | :--- | :--- |
| **高** | ✅ 対応済み | mrubyedge / ドキュメント | **`Array#[start, len]`（2引数スライス）の実装またはドキュメント修正** | `docs/mrubyedge_api.md` の推奨代替に従った `@hand[0, 7]` が期待通りに動作せずロン判定がサイレントに不発となった問題を防ぐ |
| **高** | ⏭️ 外部リポ対象 | 検証スクリプト | **`scripts/verify_game.py` の禁止メソッド一覧を mrubyedge v2.2.0 (`ruby-compat`) へ同期** | 公式対応済みの `Array#include?` / `shuffle` / `Hash#key?` が `[FORBIDDEN]` で弾かれる二重基準を解消する（`scripts/verify_game.py` は `usakame` リポジトリ外のため対象リポジトリ側で更新が必要） |
| **中** | ✅ 対応済み | mrubyedge / ドキュメント | **複数行 `attr_reader` ＆ 暗黙キーワードハッシュ引数（`f(a, k: v)` → `opts = {}`）の互換性向上** | 標準 Ruby 感覚で書いた構文が実行時エラーや引数欠落になる罠を減らす |
| **中** | ✅ 対応済み | CLI UX / 並列検証 | **`uk check --seeds` の進捗表示（`4/20 seeds done...`）と並列プロセス競合ガイド** | 重い探索ロジックを含むゲームで `--jobs auto` 実行中に「進んでいるのかハングしたのか」が判別でき、無駄な待機やキャンセルを防げる |
| **低** | ✅ 対応済み | ドキュメント | **`docs/api.md` への `@MUSIC` 4ch MML 構文リファレンス追記** | `ch0 wave=... T132 L8 O5 ...` の正確な書式を既存ゲーム参照なしで即座に記述できるようにする |

---

## 3. タイトル別・詳細フィードバックログ

### 3.1 No. 77 `TENPAI DUNGEON` 制作時の詳細知見

1. **`Array#[start, len]` のサイレント挙動差（ロン判定 `0.00` の原因）**:
   - **発生状況**: `docs/mrubyedge_api.md` に `array.slice(idx, len)` の代替として `array[idx, len]` が記載されていたため、`recompute_hand_state` 内で `MahjongEngine.tenpai_waits(@hand[0, 7])` と記述した。例外は出ないものの7要素配列が正しく渡らず、Baseline / Iteration 1 の20シード検証で `rons = 0.00` になり続けた。
   - **回避策**: `@hand.take(7)` へ書き換えたところ即座に正常動作し、`rons` が `0.00 -> 2.65` に復旧した。
   - **要望**: mrubyedge 側で `Array#[start, len]` を正式対応するか、未対応であれば `docs/mrubyedge_api.md` の代替パターンを `array.take(n)` や添字ループへ修正してほしい。

2. **`scripts/verify_game.py` と `docs/mrubyedge_api.md` (v2.2.0) のルール乖離**:
   - **発生状況**: `AGENTS.md` と `docs/mrubyedge_api.md` では `ruby-compat` により `Array#include?` / `shuffle` / `Hash#key?` が利用可能と明記されているが、`pwsh -NoProfile -File scripts/verify_game.ps1` 実行時にこれらが `[FORBIDDEN]` として21件エラーになった（最終的に `arr_has?` / `shuffle_arr` / `!hash[k].nil?` へ書き換えて `strictForbidden=0` を達成）。
   - **要望**: `scripts/verify_game.py` の禁止ルールを現行 mrubyedge v2.2.0 で本当に未実装なメソッド（`compact!`, `shuffle!`, `hash.include?`, `:"...#{}"` 等）のみに更新すると、`AGENTS.md` との整合が取れてコードも簡潔になる。

3. **複数行 `attr_reader` と暗黙ハッシュ引数（`evaluate_hand(h1, tsumo: true)`）**:
   - **発生状況①**: 複数行にまたがる `attr_reader :a, :b,\n :c` を記述したところ、起動時に `RuntimeError: Class#attr_reader must be called with symbols` でクラッシュした（1行ごとの `attr_reader` に分割して解消）。
   - **発生状況②**: `def evaluate_hand(tiles, opts = {})` に対し `evaluate_hand(h1, tsumo: true)` と呼んだところ `opts[:tsumo]` が `nil` となり、`uk_verify_once` で即検出された（`evaluate_hand(h1, { tsumo: true })` と明示 `{}` にして解消）。
   - **要望**: mrubyedge のパーサ／VM 側で対応可能であれば嬉しい。難しければ `docs/mrubyedge_api.md` の注意点テーブルへ追記してほしい。

4. **`--seeds 1..20 --jobs auto` 実行時の進捗可視化と同時実行の注意点**:
   - **発生状況**: 8枚手牌の待ち計算を複数回行う構成で、`--jobs auto`（8スレッド）の20シード検証コマンドを2〜3本同時に並列起動したところ、CPUスレッド競合により数分間出力が一切出ず、ユーザー側から「タスクが終わらない」状態に見えてキャンセルが発生した。
   - **要望**:
     - `uk check --seeds` にシード完了ごとの簡易進捗表示（例: TTY / 非quiet時に `stderr` へ進捗ライン出力、あるいは `--progress` オプション）があると、長時間シミュレーションの進行状況が把握しやすくなる。
     - 開発ワークフロー（`usakame-gamedev` スキル）側でも、「`--jobs auto` の20シード実行は1コマンドずつ直列に回す（並列に複数コマンドを走らせる場合は `--jobs 2`〜`4` に抑える）」というベストプラクティスを明記しておくと安全。

5. **`docs/api.md` への `@MUSIC` MML 構文リファレンス追加**:
   - **発生状況**: `@MUSIC` ブロックで `ch0: T132 ... d5 8` と書いてしまい、コロンや音価スペースが想定と異なり拍数がズレた（既存作品 `71_recall_chakram.rb` を参照して `ch0 wave=pulse12 vol=4 T132 L8 O5 d8 ...` へ修正し解消）。
   - **要望**: `docs/api.md` のセクション 4.2 に `@MUSIC` の4ch記法サンプルと使用可能コマンド（`T`, `L`, `O`, `wave=`, `vol=`, 付点 `.`, 休符 `r`）の簡潔な一覧があると、新規制作時の試行錯誤がなくなる。

---

### 3.2 No. 78 `SHISEN BLITZ`（`games/78_shisen_blitz.rb`）制作時の詳細知見

1. **`320×320` 正方形レイアウト（スマホ縦最適）＋ 大型 `34×34` 牌の操作性**:
   - 従来の `480×270` ワイド画面ではなく、`320×320` 正方形（`scale: 2.0`）と `34×34` の大型牌を採用したことで、スマホ縦持ちでのタップ操作性と盤面視認性が大きく向上した（[HINT] / [SHUFFLE] ボタンやステージ継続コンティニュー・金銀銅メダル UI も無理なく配置）。
2. **`uk_verify_once(scene)` での二角取りロジック＆全ステージ不変条件の網羅検証**:
   - `ShisenEngine.find_path`（0〜2折れ・外周レーン・石ブロック遮断）、手詰まり検知（`find_all_pairs`）、全5ステージの盤面生成（偶数枚・初期手あり）、および金銀銅メダル判定 `evaluate_medal` を `uk_verify_once` 内で単体自動テストし、`uk check --strict` で起動時に保証できた。
   - `polyline` + `blend(:add)` による3重発光経路演出、4ch中華ペンタトニック BGM（`:bgm_main` / `:bgm_pinch` の通常⇔ピンチ切替）＋コンボ音階上昇 `@SFX` も `uk sfx --check-only -q` で無音・音割れ・拍数ズレゼロを確認済み。
3. **`scripts/verify_game.py` とのルール乖離の再発**:
   - No. 77 に続き、`scripts/verify_game.py` の `FORBIDDEN_METHODS` が `Array#include?` / `shuffle` / `Hash#key?` 等を弾き続けるため、本作でも `arr_has?` / `shuffle_arr` のヘルパー再定義が必要になった（`strictForbidden=0` は達成したが、冗長なボイラープレートが残る）。

---

### 3.3 No. 79 `SEARCH FOR SANTA`（`games/79_search_for_santa.rb`）制作時の詳細知見

1. **`uk_verify_once(scene)` による物理到達性の自動証明**:
   - `player_jump_apex_y` と `santa_pos_at`（全5種軌道 × 左右2方向）を用い、すべてのサンタ軌道でジャンプ捕獲可能フレーム数が `catchable_frames >= 8` であることを `uk_verify_once(scene)` で数学的に自動検証できた。
   - これにより、チューニング中に `jump_vy` や `gravity`・軌道式を変更しても「実は物理的に届かない軌道」が混入するのを完全に防止できた。
2. **「連打禁止（着地時 44F 雪埋まり硬直）」の `bot=human` vs `idle`/`mash` 定量検証**:
   - `--seeds 1..20 --jobs auto --stop-on-event clear,dead` による3回アブレーションで、`bot=idle` / `bot=mash` が 20/20 全滅・捕獲率 0% になる一方、`bot=human` が 1飛来あたり捕獲率 30%（平均約 3.3 回チャレンジ）となるバランスを数値で実証できた。
3. **時間スケール引数 `santa_scale: arg(:santa_scale, 1.0)` の有用性**:
   - 本番では 35〜55 秒間隔で飛来するレア遭遇イベント（サンタ飛来）を、検証や `--capture-on food_get,santa_spawn,catch_santa` 撮影時に短時間で再現できるよう `santa_scale` 引数を設けた。待機時間の長いゲームにおける `uk check` / `--strip` の実用的なパターンとして有効だった。

---

### 3.4 No. 80 `魔女とヒルカの旅`（`games/80_hiruka_and_witch.rb`）制作時の詳細知見

1. **`phase: arg(:phase, :start)` による特定区間への直行テスト**:
   - `:start | :sword | :shop | :silk_tut | :boss` の `arg(:phase, ...)` を設けたことで、道中〜ショップ〜シルクチュートリアル〜巨大フタビー戦を `uk check` や `--capture-on` で個別に素早く検証できた。
2. **「ジャンプ斬り必須・地上素振り無効」の物理不変条件チェック**:
   - `uk_verify_once(scene)` 内で、全3ステージの座標順序（`sword_x < shop_x < silk_tut_x < boss_arena_x`）に加え、巨大フタビー（`@SPRITE :futabi_giant 48x48 pal:3`）の「頭の二葉弱点」がジャンプ頂点付近の斬撃で到達可能（`slash_top_at_apex <= leaf_bottom - 12.0`）かつ地上素振りでは届かない（`standing_slash_top > leaf_bottom`）ことを起動時に自動検証できた。
3. **同時長押し（`btn(1) && btn(2)`）と `BotInput` ボイラープレート**:
   - 「地上 Z+X 同時長押し（`silk_cast_frames`＋`silk_hold_grace`）で魔女シルクを呼ぶ（ピンチ時回復／戦闘時レーザー／非ピンチ時は回数消費なしで攻略ヒント）」という複合入力を実装し、`uk browser --pad` のマルチタッチおよび `bot=human` での3面クリア率 75%（`idle`/`mash` は 20/20 全滅・`weak_hits=0`）まで追い込んだ。
   - 一方、78・79・80 いずれでも `BotInput` / `BotController` クラス（`@cur` / `@prev` のエッジ検出 `down?` / `pressed?` ラッパー）を各ゲーム内で毎回スクラッチ実装しており、定型コードの重複が目立った。

---

## 4. Phase 7（77〜80）を通じた横展開・次期アクション

1. **【最優先】`scripts/verify_game.py` の mrubyedge v2.2.0 (`ruby-compat`) 同期**:
   - No. 77・78 の双方で `arr_has?` / `shuffle_arr` 等の回避実装が必要となったため、`FORBIDDEN_METHODS` から `Array#include?` / `shuffle` / `sample` / `Hash#key?` 等の実装済みメソッドを除外し、`AGENTS.md`・`docs/mrubyedge_api.md` と基準を一本化する。
2. **`usakame-gamedev` スキルへの Phase 7 ベストプラクティス還元**:
   - **物理到達性＋ルール単体テストの `uk_verify_once(scene)` テンプレート化**（77の役判定11項目、78の経路・盤面検証、79の軌道到達性、80の弱点ジャンプ到達性＆地上非到達性）。
   - **直行・時間短縮引数の標準化**（`phase: arg(:phase, ...)`、`santa_scale` 等のデバッグ用タイムスケール、`--jobs auto` 並列競合を避ける直列実行ガイド）。
3. **`BotInput` 共通パターンの整理（またはエンジン側テスト入力注入の検討）**:
   - `bot=idle` / `mash` / `human` をクラスベースシーンで簡潔に書ける軽量ヘルパー／テンプレートをスキル・リファレンスに整備し、毎回 `down?` / `pressed?` を書き直す手間を削減する。

---

## 5. 対応完了サマリ（Phase 7 実装・ドキュメント更新記録）

1. **`Array#[start, len]` / `Array#[a..b]` / `Array#slice` の CRuby 互換補完（`src/main.rs`, `src/tests.rs`, `docs/mrubyedge_api.md`, `AGENTS.md`）**
   - `register_array_extensions` を追加し、単一添字・負添字・2引数スライス（`arr[start, len]`）・Range スライス（`arr[a..b]`, `arr[a...b]`）・`Array#slice` を CRuby 互換で実装した。
2. **複数行 `attr_reader` ＆ 暗黙ハッシュ引数（`f(x, k: v)`）の注意点追記（`docs/mrubyedge_api.md`, `AGENTS.md`）**
   - mrubyedge v2.2.0 側の仕様制約として、1行ごとの `attr_reader` 分割および明示ハッシュ `f(x, { k: v })` の回避パターンを明記した。
3. **`uk check --seeds` の進捗表示 ＆ `-q`/`--quiet` 追加（`src/cli.rs`, `src/main.rs`, `src/tests.rs`）**
   - 複数シード実行時に `stderr` へ `[uk check --seeds] 4/20 seeds done (1.2s)` 形式で進捗を出力する機能と、抑制用の `-q` / `--quiet` オプションを追加した（30 シード超ではステップ間引き＋1秒間隔で過密出力を防止）。
4. **`docs/api.md` の `@MUSIC` 4ch MML リファレンス追記 ＆ サウンド実装状況更新**
   - `ch0`〜`ch3`・`wave=`・`vol=`・`T`/`L`/`O`/`>`/`<`・音価密着ルール・付点・エフェクト・`uk sfx --check-only` 検証の仕様を追記し、古くなっていた「未実装」表記を修正した。
5. **`usakame-gamedev` スキル更新 ＆ 自律開発アーキテクチャドキュメント新設（`.agents/skills/usakame-gamedev/`, `docs/autonomous_gamedev.md`, `README.md`）**
   - `uk_verify_once(scene)` テンプレート、`phase` / `time_scale` 引数、`@cur`/`@prev` エッジ検出付き `BotInput` テンプレート、`--jobs auto` の並列競合回避ガイドを反映し、自律開発基盤全体をまとめた [docs/autonomous_gamedev.md](../autonomous_gamedev.md) を作成した。
6. **補足（外部リポジトリ対象）**:
   - `scripts/verify_game.py` は本リポジトリ（`usakame`）外（ゲーム集リポジトリ側）に存在するため、対象リポジトリにて `FORBIDDEN_METHODS` の v2.2.0 (`ruby-compat`) 同期を行う必要がある。
