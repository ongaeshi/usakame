# Usakame Engine & mrubyedge 開発フィードバック・改善要望メモ（Phase 6.1: 75〜76 スケッチブック昇格・専用背景＠BG ＆ クラスベース刷新編）

`usakame-sketchbook` リポジトリ上で `/usakame-gamedev` 自律開発ワークフローを用いて新規制作した **`parry_knight.rb`** と **`catch_santa.rb`**（専用AI背景アート `@BG` 採用）の開発セッション分析、およびそれらを `usakame-user` の最新スタイル（クラスベースシーン `run Scene.new` + `EffectSystem` + `$cfg` + タップ `[ AUTO DEMO ]`）へ刷新・昇格（No.75〜76）した振り返りと次期改善提案です。

---

## 1. Phase 6.1（スケッチブック自律開発 → クラスベース昇格）で効果が高かった点

### ① `/usakame-gamedev` 自律3フェーズによる「単発プロトタイプからの高完成度ゲーム生成」
- `parry_knight.rb`（No.75）では、初回20シード計測で `bot=mash` の連打が通用しないよう空振り硬直（28F）＋スタミナペナルティと敵配置を調整し、`bot=human` が平均 1953F で全3ステージクリア・平均パリィ 8.3 回、`bot=idle` は平均 330.6F で全滅というメリハリのあるバランスを自律確立できた。
- `catch_santa.rb`（No.76）では、初回20シード計測で Stage 1 クリア率 10% に留まっていた原因をフレーム単位のトレースで突き止め、可変ジャンプ減速の条件競合を解消して全3ステージ通しクリア率 40%・`bot=idle`/`mash` は捕獲 0 の理想的な手触りへ追い込めた。

### ② 専用背景アート（`@BG`）＋ カスタム `@PALETTE` による表現力の大幅向上
- `76_catch_santa.rb` では、AI 画像生成で作成した専用クリスマス夜景（`assets/catch_santa_bg.jpg`）を `@BG :christmas_night` で `fit: :cover, dim: 0.42` 描画し、その上にカスタム `@PALETTE 1 / 2` の 16×16 ドット絵と降雪パーティクルを重ねることで、内蔵プリセット背景とは一線を画す世界観の統一感を得られた。

### ③ クラスベースシーン（`run Scene.new`）と `uk check --stats` の良好な親和性
- グローバル変数主体から `TitleScene` / `GameScene` / `EffectSystem` のクラス構成へリファクタリングしたところ、`uk check --stats` の `scenes_frames` が自動的にクラス名（`{"GameScene":179,"TitleScene":1}`）を集計してくれ、シーン遷移の検証が非常にスムーズだった。

---

## 2. 次期エンジン・CLI・スキル改善要望サマリ（優先度・カテゴリ別）

| 優先度 | カテゴリ | 改善要望タイトル | 主な効果・解決する課題 |
| :---: | :--- | :--- | :--- |
| **高** | 多シード検証高速化 | **`--no-draw` 時の外部 `@BG` デコードスキップ ＆ 並列実行（`--jobs N`）** | 高解像度 `@BG` 使用時の多シード検証（現状 20シード×3600F で 7〜8分）を大幅に短縮できる |
| **高** | アセット / 配布 | **外部 `@BG` のサイズ警告（`--strict`）＆ `uk pack` 自動リサイズ・インライン化** | 専用背景アートの高品質さと「1ファイル完結・ポータル自動配布」を両立できる |
| **高** | スキル / トレース API | **`--trace-vars` の `@ivar` 対応・`current_scene` API ＆ スキルのクラスベース化** | 計測のためにグローバル変数を二重管理する手間をなくし、AI が最初から最新 OOP 形式で書けるようになる |
| **中** | 多シード検証高速化 | **イベント早期終了オプション（`uk check --stop-on-event clear,dead`）** | ゲームオーバー／クリア後の無駄なフレーム実行を打ち切り、検証時間短縮とクリア時間分布の正確な集計を両立できる |
| **中** | 視覚キャプチャ CLI | **`trace_event` トリガー撮影（`--capture-on`）＆ 点滅UI撮り逃し対策** | パリィ・捕獲・煙突ワープ等の決定的瞬間を確実に撮影でき、タイトル点滅文字の撮り逃しも防げる |

---

## 3. 詳細フィードバック・発生背景（開発セッション分析より）

### 3.1 高解像度 `@BG` 使用時の `uk check` / `--seeds` 実行時間ボトルネック
- **背景（`catch_santa.rb` セッション実測）**:
  - `parry_knight.rb`（内蔵プリセット `bg(:cave)` のみ）では `--seeds 1..20 --frames 1800 --no-draw` が約 30〜60 秒で完了した一方、`catch_santa.rb`（外部 JPEG `assets/catch_santa_bg.jpg` 589KB を `@BG` で読み込み）では、`--seeds 1..20 --frames 3600 --no-draw` に **約 7〜8 分**、10シード×4800F に **約 4 分 36 秒**、さらに単発 `uk check -g --frames 180 --strict --stats` にも **1 分 18 秒** を要した。
- **要望**:
  1. `--no-draw` 指定時は外部 `@BG` 画像のピクセルデコードをスキップし、ファイルの存在・ヘッダ検証のみ行う。
  2. 描画ありモードや `--seeds` 実行時でも、同一 `@BG` ファイルのデコード結果をプロセス内でキャッシュ共有する。
  3. Phase 6 からの継続要望である `--jobs N` によるシード並列実行を実装し、3種ボット（`idle` / `mash` / `human`）のアブレーション反復を数十秒以内へ短縮してほしい。

### 3.2 `uk check --seeds` の早期終了オプション（`--stop-on-event`）
- **背景（`parry_knight.rb` / `catch_santa.rb` 両セッション共通）**:
  - 全3ステージ通しクリアを測るために `--frames 2400`〜`4800` を指定すると、`bot=idle` や `bot=mash` は開始数百フレームで死亡してゲームオーバー画面に留まるにもかかわらず、残りの数千フレームを最後まで回し続けてしまう。
- **要望**:
  - `uk check game.rb --seeds 1..20 --frames 4800 --stop-on-event clear,dead` のように、指定 `trace_event` が発火した時点でそのシードを即座に打ち切るオプションを追加してほしい。これにより、`idle` / `mash` の計測が数倍高速化し、`frames` 統計自体がそのまま「決着（クリアまたは死亡）までの所要フレーム分布」になる。

### 3.3 外部 `@BG` アセットのサイズ管理と 1ファイル完結・Web ポータル配布の両立
- **背景（`catch_santa.rb` 移植時の知見）**:
  - `catch_santa.rb` の専用背景 `assets/catch_santa_bg.jpg`（589KB）は見た目の訴求力が非常に高い一方、`games/` へ移植する際に `games/assets/catch_santa_bg.jpg` を別ファイルとして配置・管理する必要があり、従来の「1ファイル `.rb` 完結」モデルとの運用差分が生じた。
- **要望**:
  1. `uk check --strict` で、仮想解像度（例: `256×256`）に対して著しく過大な解像度・ファイルサイズの `@BG` 画像が指定された場合に `[WARNING]` を出す（最適化の目安を提示する）。
  2. `uk pack game.rb`（または専用フラグ）で `@BG` 画像を適切な解像度へリサイズしつつ Base64 インライン化できるオプションがあると、専用背景アートと 1ファイル完結配布を両立できる。

### 3.4 クラスベースシーン（`run Scene.new`）と検証フック・スキルの統一
- **背景（`usakame-sketchbook` → `usakame-user` 移植時の知見）**:
  - `usakame-sketchbook` 側で `/usakame-gamedev` を使って新規作成した2本がどちらもグローバル変数主体（`$px`, `$py`, `$enemies` + トップレベル `def update`/`def draw`）で生成された。原因を調べたところ、`.agents/skills/usakame-gamedev/references/refinement-and-tuning.md` のコード例がグローバル変数主体になっており、また `uk_verify` / `check_balance` や `--trace-vars` がトップレベルのグローバル変数参照を前提としているためだった。
- **要望**:
  1. エンジン側で `current_scene` ヘルパー（または `def uk_verify(scene)` / `def check_balance(scene)` の任意引数渡し）を提供し、`--trace-vars @px,@py,@hp` のようにアクティブシーンのインスタンス変数を直接トレースできるようにしてほしい。これにより、クラスベース設計のまま計測用のグローバル変数同期（`sync_stats` 等）を完全に不要にできる。
  2. `usakame-gamedev` スキルの `references/` サンプルコードを、`TitleScene` / `GameScene` / `EffectSystem` + `$cfg` の最新クラスベース構成へ更新したい。

### 3.5 視覚検査（`-s` / `--strip`）での決定的瞬間キャプチャと点滅UI対策
- **背景（`parry_knight.rb` / `catch_santa.rb` 両セッション共通）**:
  - `parry_knight.rb` ではタイトル画面の点滅テキスト（`PRESS [Z] TO START`）が `-f` 撮影フレームの非表示周期と重なり、点滅タイミングを手動修正した。
  - `catch_santa.rb` でも、リボン投げ縄のヒットや煙突ワープの瞬間を `--strip` で確実に確認するために撮影区間を試行錯誤した。
- **要望**:
  - Phase 6 継続要望の `uk run game.rb --capture-on parry,catch,stage_clear`（`trace_event` 発火時の自動 PNG / 前後 `--strip` 保存）を実装してほしい。
