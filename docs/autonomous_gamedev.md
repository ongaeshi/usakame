# Usakame エージェント自律ゲーム開発ガイド

Usakame（`uk`）は、Ruby（mrubyedge）とテキスト埋め込みリソースによる単一ファイル構成を土台に、AI エージェントがゲームの設計・実装・バランス調整・アセット検収までを自律的に反復するための検証基盤を備えています。本ドキュメントでは、Phase 5.5 から Phase 7 にかけて整備してきた自律開発向けのエンジン機能・CLI・スキル構成を体系的に整理します。

---

## 1. 自律反復ループにエンジン側の検証基盤が必要な理由

エージェントにゲームを 1 本書かせるだけであれば、構文チェックと数秒の起動確認で足ります。しかし「放置やボタン連打が最適解にならないか」「ジャンプで弱点に物理的に届くか」「パズル全 10 面に解があり、抜け道がないか」「ヒットストップや画面揺れが意図どおりのタイミングで出ているか」といった品質は、静的レビューだけでは確かめられません。

人間であれば実機で数分遊べば気付ける破綻も、エージェントには画面とコントローラを直接扱う前提がありません。そこで Usakame では、ゲーム本体のコードをテスト専用ロジックで汚さずに、**ヘッドレスでの高速シミュレーション・構造的不変条件の自動検査・数値統計の集計・決定的瞬間の画像出力**を CLI だけで完結させる閉ループをエンジン側に組み込んでいます。

---

## 2. 自律開発基盤を構成する 5 つの柱

Usakame の自律開発機能は、次の 5 つの層で噛み合うように設計されています。

### 2.1 実行時引数とクラスベースシーンによるテスト容易性

ゲーム本体は `TitleScene` / `GameScene` / `EffectSystem` といったクラスベースシーン（`run Scene.new`）と、設定ハッシュ `$cfg` で構成します。CLI から渡された `stage=4` や `phase=boss` などの引数は Ruby 側の `arg(key, default)` でデフォルト値の型に合わせて自動変換されるため、コードを書き換えずに後半ステージ・ボス戦・特定ボット動作へ直行できます。

また、`current_scene` API と `--trace-vars @px,@py,@hp` のインスタンス変数対応により、計測のためだけに `$px` や `$hp` のようなグローバル変数を二重管理する必要がなくなりました。`uk check --stats` の `scenes_frames` もシーンクラス名単位で自動集計されます。

### 2.2 組み込み不変条件と静的診断（`uk_verify_once` / `uk_verify` / `--strict`）

スクリプト内に特定の検証フック関数を定義しておくと、`uk check` が自動的に呼び出します。いずれも引数を 1 つ取る形式（`def uk_verify_once(scene)` など）に対応しており、実行時の `current_scene` が渡されます。

| フック関数 | 実行タイミング | 主な用途 |
| :--- | :--- | :--- |
| `uk_verify_once(scene)` | `--seeds` 指定時でも先頭シードで **1 回だけ** 実行 | ルール単体テスト（役判定・経路探索）、全ステージの BFS 可解性証明、ジャンプ頂点の物理到達性検証、マップ配置禁則チェック |
| `uk_verify(scene)` | 各シードのシミュレーション終了時に実行 | 座標逸脱・HP 異常・必須オブジェクト欠損などの状態破綻検知（`false` 返却または `raise` で失敗） |
| `check_balance(scene)` | 各シードのシミュレーション終了時に実行 | スコア・生存フレーム・撃破数などの数値 Hash を返却し、`--seeds` 時に全シードの mean / min / max / median を自動集計 |

これに加えて、`uk check --strict` はヘッドレス実行中の静的・動的警告をエラーとして扱います。検知対象は、`print_text` の画面外・`clip` 領域外はみ出し、未使用の `@SPRITE` / `@OBJECTS`、未定義の `btn` / `btnp` シンボル、未定義の `sfx` / `music` 参照、仮想解像度に対して過大な外部 `@BG` 画像です。

### 2.3 決定論的リプレイと複数シード並列統計

乱数に左右されるゲームバランスを単一実行で判断すると、当たりシードや外れシードに引きずられます。Usakame は決定論的乱数（`--seed` / `srand`）と複数シード一括実行（`--seeds`）を提供し、同じ条件で要素を 1 つずつ変えるアブレーション検証を支援します。

* **高速並列シミュレーション**: `uk check game.rb scene=play bot=human --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead` のように組み合わせます。コンパイル・末尾リソース解析・サウンド静的検証は最初の 1 回だけ行い、`--no-draw` で描画および外部 `@BG` ピクセルデコードを省略したうえで、スレッド並列に各シードを実行します。
* **イベント早期終了と初回死亡集計**: `--stop-on-event clear,dead` を指定すると、決着イベント（`trace_event(:clear)` / `trace_event(:dead)`）が発火したフレームでそのシードを即座に打ち切ります。あわせて `time_to_first_death` が標準集計されるため、自動リスタート機能を備えたゲームでも初回死亡までの分布をボイラープレートなしで比較できます。
* **進捗可視化**: 複数シード実行中は標準エラー出力へ `[uk check --seeds] 4/20 seeds done (1.2s)` の形式で進捗を表示します（`-q` / `--quiet` で抑制可能）。
* **人間プレイ録画との較正**: `uk run game.rb --record play.json` で人間の操作ログとシードを RLE 圧縮 JSON として保存し、`uk check --inputs play.json --trace trace.json --stats` で再生できます。人間プレイの実測値に近づくよう、反応遅延・判断間隔・見落とし率を持つ `bot=human` を較正します。

### 2.4 視覚・音声アセットの非対話検収とモバイル確認

動きの手触りや見た目の破綻は数値だけでは取り切れないため、エージェントが画像として読み込める非対話出力を各リソースごとに揃えています。

| コマンド | 出力・検証内容 |
| :--- | :--- |
| `uk run game.rb --strip --frames 1..120 --step 10` | 指定区間の連続フレームをフレーム番号付き 1 枚 PNG（コンタクトシート）へ合成 |
| `uk run game.rb --capture-on parry,clear --strip --capture-pad 2` | `trace_event` 発火の前後フレームを当て推量なしで自動収録 |
| `uk spr game.rb -s` | 全スプライトを市松背景・ラベル付き一覧 PNG へ出力 |
| `uk map game.rb -s --grid 3x2` | 複数マップを格子状に 1 枚 PNG へ合成し、`@OBJECTS` の壁埋没や特殊文字誤記を警告 |
| `uk sfx game.rb --check-only -q` | 全 `@SFX` / `@MUSIC` の無音・音割れ（クリッピング）・4ch 拍数一致を検証（`-s` で波形 PNG、`--wav` で WAV 出力） |

さらに、人間が PC のゲームパッドを使えない環境からでも検収できるよう、`uk browser --pad` によるスマホ用バーチャルパッド表示（ずらし押し・マルチタッチ対応）と、タイトル画面からタップで観戦できる `[ AUTO DEMO ]` の運用パターンを整備しています。

### 2.5 スキルとドキュメントの標準同梱

個別の CLI 機能が揃っていても、エージェントが手順や制約を知らなければ再現性が出ません。Usakame では以下のスキルを `.agents/skills/PROJECT_SKILLS` 経由で `uk new` および `uk update-docs` に同梱し、新規プロジェクト作成直後から同じ手順を使えるようにしています。

* `usakame-gamedev`: 3 フェーズ自律開発ループ、不変条件設計、`BotInput` パターン、最終ゲート手順
* `usakame-sprite` / `usakame-sprite-fast`: カスタム `@PALETTE` 付きの精細なスプライト生成と、プロトタイプ向けの高速量産
* `docs/api.md` / `docs/mrubyedge_api.md`: エンジン固有 API と mrubyedge v2.2.0（`ruby-compat` 有効）の互換性リファレンス

また、専用背景アート（`@BG`）を含む作品も `uk pack game.rb --resize-bg` でリサイズしつつ単一 `.rb` ファイルへ統合できるため、表現力と単一ファイル配布を両立できます。

---

## 3. 3 フェーズ自律開発サイクルの流れ

実際の制作は、`usakame-gamedev` スキルで定義された 3 つのフェーズを順に回して進めます。

```mermaid
flowchart LR
    P1["Phase 1: コンセプト選定と不変条件設計"] --> P2["Phase 2: 実装と複数シード統計調整"]
    P2 --> P3["Phase 3: 手触り・視覚・音声仕上げ"]
    P3 --> Gate["最終ゲート通過 (strict / seeds / sfx / strip)"]
    Gate -->|破綻・偏りを検知| P2
```

1. **Phase 1（コンセプト選定と不変条件のコード化）**: 方向 4 キーと 2 ボタンで成立する 2〜3 案を比較し、放置・連打・安全地帯待ちが最適解にならないルールを決めます。同時に `uk_verify_once(scene)` へルール単体テストや物理到達性の検証、`uk_verify(scene)` / `check_balance(scene)` へ状態破綻と評価指標を組み込みます。
2. **Phase 2（ファーストプレイアブルとデータ駆動調整）**: 最小限の見た目で最後まで遊べる状態を作り、`bot=human`・`bot=idle`・`bot=mash` の 3 種を `--seeds 1..20 --jobs auto --no-draw --stats --stop-on-event clear,dead` で比較します。1 回の反復で変更する変数を 1〜2 個に絞り、`bot=human` が `idle` / `mash` を明確に上回り、かつ極端な運ゲーや空白時間が生じない範囲まで追い込みます。
3. **Phase 3（手触り・視認性・サウンドの仕上げ）**: ヒットストップ・画面揺れ・先行入力・コヨーテタイム・パーティクルを加え、`--capture-on` と `--strip` で決定的瞬間の連続フレームを目視確認します。最後に `uk check --strict`、`uk sfx --check-only`、`uk spr -s`、`uk map -s` をすべて警告ゼロで通過させて完了とします。

---

## 4. 実戦から定着した設計パターンと運用上の注意

Phase 6 から Phase 7 にかけての連続制作で有効性が確認されたパターンと、つまずきやすい注意点をまとめます。

* **`uk_verify_once(scene)` による物理到達性とルール単体テストの内蔵**: アクションゲームではジャンプ頂点の攻撃範囲と弱点座標の関係（ジャンプ斬りで届き、地上素振りでは届かないこと）を数式で検証し、パズルやボードゲームでは手牌判定・経路探索・全ステージ可解性の単体テストを `uk_verify_once` に置きます。パラメータ調整の途中で到達不能やルール破壊が混入しても、`uk check` の初回実行で即座に検知できます。
* **任意区間直行（`phase`）と時間スケール（`time_scale`）の導入**: チュートリアル・ショップ・ボス戦などの区間を `arg(:phase, :start)` で切り替え、レア遭遇イベントの間隔を `arg(:time_scale, 1.0)` で短縮できるようにしておくと、通常バランスを崩さずに `--capture-on` や統計検証を短時間で回せます。
* **`--jobs auto` の並列競合回避**: `--jobs auto` は利用可能な CPU スレッドをすべて使うため、重い探索ロジックを含むゲームで 20 シード検証コマンドを複数同時に走らせるとスレッド競合で極端に遅くなります。`--jobs auto` を使う場合は 1 コマンドずつ直列に実行し、複数プロセスを並列実行したい場合は `--jobs 2`〜`4` に抑えてください。
* **点滅 UI の撮り逃し防止**: タイトル画面の点滅表示は 50% デューティ比で完全非表示にするのではなく、高デューティ比（`(@tick % 40) < 30`）や明度差で表現し、確認時も単発静止画ではなく `--strip --frames 1..60 --step 10` で 1 周期を確認します。
* **mrubyedge の互換性境界**: Usakame は mrubyedge v2.2.0（`ruby-compat` 有効）を採用し、`Array#[start, len]` / `Array#slice` 等もエンジン側で補完していますが、`compact!` / `shuffle!`、`hash.include?`、ブロック引数の配列展開、複数行にまたがる `attr_reader`、位置デフォルト引数 `opts = {}` に対する暗黙ハッシュ渡し（`f(x, k: v)`）などは非対応です。新しい構文を使う前に `docs/mrubyedge_api.md` を確認してください。

---

## 5. 関連ドキュメント

* エンジン描画・入力・マップ・サウンド API 仕様: [docs/api.md](api.md)
* mrubyedge v2.2.0 互換クラス・メソッド一覧と制約: [docs/mrubyedge_api.md](mrubyedge_api.md)
* 自律ゲーム開発ワークフロースキル: [.agents/skills/usakame-gamedev/SKILL.md](../.agents/skills/usakame-gamedev/SKILL.md)
* フェーズ別の実戦フィードバック記録: [docs/feedback/engine_feedback_phase5_5.md](feedback/engine_feedback_phase5_5.md)、[engine_feedback_phase6.md](feedback/engine_feedback_phase6.md)、[engine_feedback_phase6_1.md](feedback/engine_feedback_phase6_1.md)、[engine_feedback_phase7.md](feedback/engine_feedback_phase7.md)
