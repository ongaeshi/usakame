# Usakame Engine & mrubyedge 開発フィードバック・改善要望メモ（Phase 5.5: AI 自律調整ループ向け）

Phase 5（[`engine_feedback_phase5.md`](engine_feedback_phase5.md)）までの基盤で「1ファイル完結・15分規模」のゲームメカニズム自体は十分に実装できるようになった一方、**AI エージェントが“作って終わり”にせず、難易度・手触り・レベルデザインをデータ駆動で何周も繰り返しチューニングする**には、以下の CLI／エンジン機能が特に有効です。

---

## AI エージェントによる自律的な繰り返し調整に向けた追加要望 【全項目対応済み (`b004edc`, `818e5bf`, `3ffd079`, `327b094`)】

### ① 決定論的な入力スクリプト再生 ＆ 状態トレース（`--inputs` / `--trace`） 【対応済み (`3ffd079`)】
- **背景**: 現在の `uk check -g`（ランダム連打）は「クラッシュしないこと」の検証には強い反面、「最初の穴をジャンプで越えられるか」「パズルが本当に解けるか」「無敵時間やノックバックが適切か」といったゲームプレイの成立性を検証できない。
- **改善要望**: `uk check game.rb --inputs play.json --trace trace.json` のように、フレーム単位の確定入力シーケンスを渡してヘッドレス実行し、各フレームのプレイヤー座標・速度・HP・スコア・シーン名・クリア／死亡イベントを JSON で取得できる仕組みがあると、AI がプレイ結果を数値で検証しながら物理定数や敵配置を繰り返し調整できる。
- **対応内容**: `uk check` および `uk run`（`-s` / `--gif` / `--strip` 含む）に `--inputs <play.json>`（`frame` / `frames: "1..30"` ごとの `btns`, `mouse`, `mouse_x`/`mouse_y`, `click` 指定）、`--seed <N>`（`--inputs` 指定時は未指定でも固定シード初期化）、`--trace <trace.json>`、`--trace-vars <v1,v2,...>` を追加し、`src/save.rs` の `SaveValue` JSON パーサ／シリアライザを共通利用して入出力を実装した。Ruby 側には `srand(seed)`（`Random.srand` 含む）およびトレース無効時はゼロ負荷 no-op となる `trace(hash)` / `trace_event(name, data = nil)` を追加し、`InputState` のマウスオーバーライドでヘッドレス／GUI 両方の `mouse_x` / `mouse_y` 再現にも対応した（`src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ② 連続フレームのフィルムストリップ PNG 出力（`--strip`） 【対応済み (`818e5bf`)】
- **背景**: 静止画スクリーンショット1枚（`-s ... -f 180`）だけでは、ジャンプ軌道・ノックバック・ヒットストップ・弾幕密度・カメラ追従の滑らかさといった「動きの気持ちよさ」を画像から評価しづらい。
- **改善要望**: `uk run game.rb --strip tmp/strip.png --frames 60..240 --step 15` のように、指定区間の画面を一定フレーム間隔で並べた 1 枚のコンタクトシート PNG を出力できると、AI が 1 回の画像読み込みでモーション・手触り・遷移の流れをまとめて目視調整できる。
- **対応内容**: `uk run` に `--strip [out.png]`、`--step <N>`（デフォルト `15`）、および `--frames <start..end | count>` 範囲指定（`--start-frame` 併用可）を追加した。指定区間の `render_target` を `--step` 間隔でキャプチャし、内蔵フォントによる `#60`, `#75` 等のフレーム番号ラベル付きグリッド PNG 1 枚に合成して保存する（パス省略時は `screenshots/<stem>_strip_001.png` へ自動連番保存）。テストおよび仕様書を更新した（`src/cli.rs`, `src/preview.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ③ 引数／環境変数による任意ステージ・状態への直行（`--arg` / `ENV`） 【対応済み (`b004edc`)】
- **背景**: 現状はタイトル画面から始まるため、後半ステージ・ボス戦・リザルト画面をコードを書き換えずに直接起動・撮影・検証する手段がない。
- **改善要望**: `uk run game.rb --arg stage=4` のようにスクリプト側から参照可能な実行時引数／環境変数を渡せると、コードを汚さずに全ステージ・全ボス・特殊状態を順番に起動してバランス調整やスクリーンショット検証を回せる。
- **対応内容**: `uk run` および `uk check`（`uk run-with-edit` 含む）に `-a key=val` / `--arg key=val`（`=val` 省略時は `"1"`）および `<script.rb>` 直後の `key=val` 位置引数取り込み（既存の `ARGV` / `$ARGV` 後方互換維持、`-s stage=4` 等の自動連番出力との併用、ホットリロード／`restart` 時の引数保持）を追加した。Ruby 側には `default` の型（`Integer` / `Float` / `Symbol` / `Boolean` / `String` / `nil`）に合わせて自動変換する `arg(key, default = nil)`、パース済み引数定数 `ARGS`（`Symbol => String`）、OS 環境変数定数 `ENV`（`String => String`、`wasm32` では空 Hash `{}`）を実装し、テストおよび仕様書を更新した（`src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ④ プレイ統計・メトリクス集計とバランス診断 【対応済み (`327b094`)】
- **改善要望**: ヘッドレス実行やボットプレイ時に「1ステージあたりの所要フレーム数・被弾回数・リトライ回数」「画面上に敵やギミックが存在しない空白時間（Idle率）」「パズル面における最短手数ソルバー検証フック」等を標準出力へダンプできると、「3面だけ難しすぎる」「ボスのHPが低すぎて10秒で終わる」といった偏りをデータから機械的に補正できる。
- **対応内容**: `uk check --stats`（`--gacha` / `--inputs` / `--arg` と併用可）を追加し、`StatsCollector` と `SoundBank::total_sfx_triggers` によりシーン／ステージ別の滞在フレーム数、`trace_event` 発生回数（`hit`, `dead`, `retry`, `clear` 等）、フレームあたりの `spr` 描画数・SFX 発火数・Idle 率を標準出力へサマリ出力するようにした。あわせて、`uk check` 時にスクリプト側の検証フック（`def uk_verify` / `def check_balance`）を自動実行し、例外送出または `false` 返却時に失敗させる仕組みを実装した（`src/cli.rs`, `src/sound.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ⑤ レイアウトはみ出し・未使用リソースの自動警告（`uk check` 拡張） 【対応済み (`b004edc`)】
- **背景**: Phase 5 では「`map_objects` の `:type` が `String` だったため敵が生成されていなかった（66番）」「テキストが枠を数pxはみ出していた（68番）」といった問題を PNG の目視確認で発見した。
- **改善要望**: `uk check` 実行時に、`print_text` の画面外はみ出しや、`@OBJECTS` / `@MAP` で定義されたオブジェクト種別・スプライトが 1 度も参照・描画されなかった場合の `[WARNING]` を出せると、調整ループでの見落としをゼロにできる。
- **対応内容**: `uk check` にヘッドレス実行中の `print_text` はみ出し検知（`camera(0, 0)` 時および `clip` 指定時にピクセル矩形・超過 px 数を `[WARNING]` 出力、毎フレーム重複抑制）と、未使用リソース検知（`@SPRITE :name` および `@OBJECTS` の種別が `@MAP` エイリアス・スクリプト内シンボル・実行時描画／参照のいずれでも使われない場合に `[WARNING]` 出力）を追加した。また、`[WARNING]` が 1 件でもあれば終了コード `1` で失敗させる `--strict` オプションを実装し、テストおよび仕様書を更新した（`src/cli.rs`, `src/font.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

---

## 対応完了まとめ：AI 自律調整ループの組み合わせ例

Phase 5.5 の全5項目が完了したことで、ゲーム本体のコードを汚さずに **「任意ステージへ直行 → 確定入力で再生 → 数値トレース＆統計診断＋フィルムストリップ目視 → パラメータ再調整」** のループを CLI だけで完結して回せるようになった。

- **スクリプト側の軽量フック（通常実行時はデフォルト値／no-op でゼロ負荷）**:
  ```ruby
  $stage = arg(:stage, 1)
  $scene = arg(:scene, :title)
  # update 内（--trace / --stats 指定時のみ記録）
  trace(scene: $scene, stage: $stage, x: $px, y: $py, hp: $hp)
  trace_event(:clear, stage: $stage) if stage_cleared?
  # uk check 時の自動整合性・ソルバー検証フック（任意）
  def uk_verify; true; end
  ```
- **CLI による自律検証・チューニング手順**:
  ```powershell
  # 1. 構文・実行時エラー・テキストはみ出し・未使用リソース・uk_verify フックを一括厳格チェック
  uk check game.rb stage=4 -g --frames 180 --strict --stats

  # 2. 確定入力シーケンスでステージ4を再生し、座標・HP・クリア成否を JSON トレース検証
  uk check game.rb stage=4 --inputs play.json --seed 42 --trace trace.json --stats

  # 3. 同じ確定入力のままジャンプ軌道・ノックバック・演出の気持ちよさを 1 枚のフィルムストリップ PNG で目視確認
  uk run game.rb stage=4 --inputs play.json --seed 42 --strip tmp/strip.png --frames 1..120 --step 10
  ```

---

## 今後さらに追加すると便利な発展項目（次期候補） 【全項目対応済み】

### ⑥ 人間プレイの入力録画（`uk run --record <play.json>`） 【対応済み】
- **背景**: 現在は `--inputs <play.json>` による確定入力の**再生**に対応しているが、人間が実際にテストプレイした操作ログを同形式の JSON として保存する手段がない。「人間らしい反応遅延・見落としを持つテストプレイ用ボット」を人間の実プレイ成績や癖に合わせて較正（キャリブレーション）する際、実プレイのリプレイデータがあると乖離を定量的に比較できる。
- **改善要望**: `uk run game.rb --record play.json [--seed 42]` のように起動し、セッション終了時（またはショートカットキー押下時）に使用シードとフレームごとのボタン・マウス入力列（連続フレームは `"frames": "12..28"` 形式で自動ランレングス圧縮）を `--inputs` 互換の JSON として書き出せるようにする。これにより、人間のプレイをそのまま `uk check --inputs play.json --trace trace.json --stats` や `uk run --inputs play.json --strip` に流して再現・分析できるようになる。
- **対応内容**: `uk run` に `--record [play.json]`（パス省略時は `screenshots/<stem>_record_001.json` へ自動連番保存、`--inputs` との同時指定はエラー）を追加し、起動時に確定シードを自動生成（または `--seed` 採用）して `InputRecorder` で毎フレームの押下ボタン・仮想マウス座標を自動ランレングス圧縮し、`parse_input_script_json` 互換の `{"seed": <N>, "inputs": [...]}` JSON として保存するようにした。また `prevent_quit()` ＋ `is_quit_requested()` ハンドリング、`Drop` ガード、および `F10` 手動スナップショット保存を実装し、往復再生テストを追加した（`src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ⑦ ヘッドレス複数シード一括集計（`uk check --seeds <start..end>`） 【対応済み】
- **背景**: 敵やギミックを 1 つずつ足し引き（アブレーション検証）してゲームバランスを比較する際、単一シードだけでは初期配置や乱数の偏りに左右されるため、10〜30 シード分の実行結果の平均値・分散を見る必要がある。現状はシェル側でループを回して標準出力を集計する必要がある。
- **改善要望**: `uk check game.rb scene=play bot=human --seeds 1..20 --frames 3600 --stats` のように複数シード範囲を指定すると、単一プロセス内で高速に連続シミュレーションを実行し、全シードを通じた生存フレーム数・Idle 率・`trace_event` 発生回数・`check_balance` 返却 Hash の数値項目（平均・最小・最大・中央値など）を集約してサマリ出力できるようにする。あわせて `--no-draw`（ロジックのみ高速実行）も選択できると、数十エピソードの統計比較が数秒で完了する。
- **対応内容**: `uk check` に `--seeds <spec>`（`1..20` / `1..=20` / `1,2,5` 対応、`--seed` 同時指定はエラー）と `--no-draw`（`draw` スキップ、静的参照チェック維持、描画依存メトリクスは `N/A (no-draw)` 表記）を追加した。スクリプトのコンパイル・末尾リソース解析・サウンド静的検証を最初の 1 回のみ実行し、各シードごとにインメモリで `GameRuntime` を初期化して連続実行する `verify_ruby_script_file_headless_multi_seed` と、平均・最小・最大・中央値を集計する `MultiSeedStatsSummary` を実装した（`src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ⑧ 自律ゲーム開発ワークフロースキルの標準同梱（`.agents/skills/PROJECT_SKILLS`） 【対応済み】
- **背景**: 現在 `.agents/skills/PROJECT_SKILLS` 経由で `uk new` / `uk update-docs` 時にユーザープロジェクトへ配布されるスキルは `usakame-sprite` と `usakame-sprite-fast` の 2 つのみであり、Phase 5.5 で整備された検証・調整機能（`--seed`, `--inputs`, `--trace`, `--stats`, `uk_verify` / `check_balance`, `--strict`, `--strip`）を使いこなす自律開発手順自体はまだスキル化されていない。
- **改善要望**: `abagames/agentic-gamedev-skills` 等の知見を Usakame の仕様（`256×256` 解像度、方向＋2ボタン、mrubyedge 制約、`@PALETTE`、`@SFX` シンセレシピ）に最適化したワークフロースキル（例: コンセプト発散＆不変条件設計、人間風ボット＆`--stats` による要素の足し引き調整、`--strip` による手触り・視認性仕上げ）を `.agents/skills/` に追加し、`PROJECT_SKILLS` に登録して新規プロジェクトから即座に利用できるようにする。
- **対応内容**: `.agents/skills/usakame-gamedev/`（`SKILL.md`、`references/design-and-invariants.md`、`references/refinement-and-tuning.md`、`references/feel-visuals-and-sound.md`、および `abagames/agentic-gamedev-skills` の MIT License 全文を記載した `LICENSE`）を作成して `.agents/skills/PROJECT_SKILLS` へ登録し、`README.md` のライセンス表記・`PROJECT_AGENTS_MD`・`AGENTS.md`・`docs/api.md` を更新のうえ同梱展開テストを追加した。

---

## Phase 6 への引き継ぎメモ：自律的ゲーム作成・反復チューニングフロー

本ドキュメント（Phase 5.5）の全 8 項目が完了したことで、AI エージェントが「作って終わり」にせず、設計・定量シミュレーション調整・手触り仕上げを自律的に何周も回す基盤が整った。Phase 6 では従来の「一発実装中心の量産」から切り替え、この新基盤を用いた**自律反復チューニングフロー**で制作を行う。

### ① Phase 6 開始前の環境同期（`usakame-games` 等の制作リポジトリ側）
- 作業開始前に **`uk update-docs`** を実行し、最新の `AGENTS.md`、`docs/api.md`、`docs/mrubyedge_api.md`、および新設された自律開発スキル **`.agents/skills/usakame-gamedev/`**（`SKILL.md` と `references/` 3 種）を制作リポジトリへ展開すること。
- エージェントは各タイトルの制作開始時に必ず `usakame-gamedev` スキルを読み込んでから設計に入ること。

### ② Phase 6 で全面活用する新機能セット（Phase 5.5 実装分）
1. **任意ステージ・ボットへの直行（`arg` / `ARGS` / `ENV`）**: `uk check game.rb scene=play stage=4 bot=human` のようにコードを書き換えずに任意のシーン・ステージ・ボット・要素 ON/OFF フラグへ直行する。
2. **決定論的シードと複数シード高速統計（`srand` / `--seed` / `--seeds` / `--no-draw`）**: `uk check ... --seeds 1..20 --frames 1800 --no-draw --stats` で 20 シード分の平均・最小・最大・中央値を単一プロセスで高速集計する。
3. **確定入力再生・人間プレイ録画・状態トレース（`--inputs` / `--record` / `--trace` / `--trace-vars` / `trace` / `trace_event`）**: 確定入力 JSON での再現テストとフレーム単位の数値トレースに加え、`uk run game.rb --record play.json`（終了時または `F10` 保存）で人間のテストプレイをそのまま `--inputs` 互換 JSON として録画・ボット較正に利用する。
4. **プレイ統計と不変条件フック（`--stats` / `def uk_verify` / `def check_balance`）**: シーン滞在時間・イベント回数・`spr` 描画数・SFX 発火数・Idle 率（空白時間）を自動計測し、スクリプト内の `uk_verify` / `check_balance` でパズル可解性やバランス閾値の違反を機械的に失敗判定・集計する。
5. **レイアウト・未使用リソース厳格検査（`--strict`）**: `print_text` の画面外／`clip` 外はみ出しや未使用の `@SPRITE` / `@OBJECTS` を `[WARNING]` → 終了コード `1` として自動検出する。
6. **連続フレームのフィルムストリップ目視（`uk run --strip`）**: `--strip --frames 60..240 --step 12` でフレーム番号ラベル付きのコンタクトシート PNG 1 枚を出力し、ジャンプ軌道・ノックバック・ヒットストップ・混戦時の視認性を時系列で目視検査する。

### ③ Phase 6 における 1 本あたりの標準制作プロトコル（`usakame-gamedev` 準拠）
1. **Phase 1（発散 ＆ 不変条件設計）**:
   - 実装前に複数案を比較して「面白さの源泉（快感のコア）」を言語化し、放置・1 ボタン連打・端待ちなどの退屈な最適解を潰すルールと不変条件（`uk_verify` / `check_balance`）を先に設計する。
2. **Phase 2（コア実装 ＆ ボット・複数シード統計による足し引き調整）**:
   - `arg(:scene)` / `arg(:stage)` / `arg(:bot)` と `trace` / `trace_event` を最初から組み込む。
   - `bot=idle`（放置）・`bot=mash`（連打）・`bot=human`（反応遅延 10〜18F・視野制限・狙いブレを持つ人間風ボット）を用意し、`--seeds 1..20 --no-draw --stats` で「`human` が `idle` / `mash` を明確に上回ること」「Idle 率が過大でないこと」を確認する。
   - 敵やギミックは一度に全部盛らず **1 要素ずつ足し引き（アブレーション検証）** して統計の変化を計測し、立ち回りや面白さに寄与しない要素は削る。
   - 人間の試遊時は `--record` で録画を取り、ボットの生存時間・スコア分布と人間のプレイ感の乖離を較正して難易度を追い込む。
3. **Phase 3（手触り・視認性・サウンド仕上げ ＆ 完了ゲート）**:
   - ヒットストップ・画面揺れ・先行入力／コヨーテタイム・明度階層パレット・`@SFX` / `@MUSIC` を仕上げる。
   - 完了前に以下の検証ゲートをすべて通過させること：
     - `uk check <game.rb> -g --frames 300 --strict --stats`（エラー・レイアウトはみ出し・未使用リソース・`uk_verify` 違反ゼロ）
     - `uk check <game.rb> scene=play bot=human --seeds 1..20 --frames 1800 --no-draw --stats`（バランス統計・不変条件クリア）
     - `uk spr <game.rb> -s` / `uk map <game.rb> -s` / `uk sfx <game.rb> --check-only -q`（全アセット整合・音割れ／無音ゼロ）
     - `uk run <game.rb> scene=play ... --strip` による連続フレーム PNG の目視確認

### ④ Phase 6 の制作本数とジャンル構成の方針
- **本数の目安（従来の 10 本から 3〜5 本へ絞り込み）**:
  - 自律反復フローでは 1 本あたり「複数案設計 → ボット実装 → 複数シードでの要素の足し引き（数周） → `--strip` 手触り修正 → 人間プレイ録画と較正」を行うため、10 本目標にすると後半が形骸化しやすい。Phase 6 は **「量より反復密度と完成度」を重視し、3〜5 本（例: No.71〜74 または No.71〜75）** に絞る。
- **検証価値の高いジャンル配分案**:
  1. **1 画面アーケードアクション**（反応遅延ボット＋要素の足し引き＋連打耐性・Idle 率チューニングの王道検証）
  2. **ステージ制アクション／プラットフォーマー**（`stage=N` 直行＋`--inputs` クリア軌道検証＋`--strip` によるジャンプ・ヒットストップ手触り検証）
  3. **ターン制パズル／タクティクス**（`uk_verify` への最短手数ソルバー・全ステージ可解性保証の組み込み検証）
  4. **過去作のリファイン（DX 版）または複合メカニクス作**（過去 70 本から惜しかった 1 本を選び、自律チューニングフローでどこまで面白さが化けるかを比較検証）
