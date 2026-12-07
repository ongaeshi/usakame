# Usakame Engine & mrubyedge 開発フィードバック・改善要望メモ（Phase 5.5: AI 自律調整ループ向け）

Phase 5（[`engine_feedback_phase5.md`](engine_feedback_phase5.md)）までの基盤で「1ファイル完結・15分規模」のゲームメカニズム自体は十分に実装できるようになった一方、**AI エージェントが“作って終わり”にせず、難易度・手触り・レベルデザインをデータ駆動で何周も繰り返しチューニングする**には、以下の CLI／エンジン機能が特に有効です。

---

## AI エージェントによる自律的な繰り返し調整に向けた追加要望

### ① 決定論的な入力スクリプト再生 ＆ 状態トレース（`--inputs` / `--trace`） 【対応済み（Step 4）】
- **背景**: 現在の `uk check -g`（ランダム連打）は「クラッシュしないこと」の検証には強い反面、「最初の穴をジャンプで越えられるか」「パズルが本当に解けるか」「無敵時間やノックバックが適切か」といったゲームプレイの成立性を検証できない。
- **改善要望**: `uk check game.rb --inputs play.json --trace trace.json` のように、フレーム単位の確定入力シーケンスを渡してヘッドレス実行し、各フレームのプレイヤー座標・速度・HP・スコア・シーン名・クリア／死亡イベントを JSON で取得できる仕組みがあると、AI がプレイ結果を数値で検証しながら物理定数や敵配置を繰り返し調整できる。
- **対応内容**: `uk check` および `uk run`（`-s` / `--gif` / `--strip` 含む）に `--inputs <play.json>`（`frame` / `frames: "1..30"` ごとの `btns`, `mouse`, `mouse_x`/`mouse_y`, `click` 指定）、`--seed <N>`（`--inputs` 指定時は未指定でも固定シード初期化）、`--trace <trace.json>`、`--trace-vars <v1,v2,...>` を追加し、`src/save.rs` の `SaveValue` JSON パーサ／シリアライザを共通利用して入出力を実装した。Ruby 側には `srand(seed)`（`Random.srand` 含む）およびトレース無効時はゼロ負荷 no-op となる `trace(hash)` / `trace_event(name, data = nil)` を追加し、`InputState` のマウスオーバーライドでヘッドレス／GUI 両方の `mouse_x` / `mouse_y` 再現にも対応した（`src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ② 連続フレームのフィルムストリップ PNG 出力（`--strip`） 【対応済み（Step 3）】
- **背景**: 静止画スクリーンショット1枚（`-s ... -f 180`）だけでは、ジャンプ軌道・ノックバック・ヒットストップ・弾幕密度・カメラ追従の滑らかさといった「動きの気持ちよさ」を画像から評価しづらい。
- **改善要望**: `uk run game.rb --strip tmp/strip.png --frames 60..240 --step 15` のように、指定区間の画面を一定フレーム間隔で並べた 1 枚のコンタクトシート PNG を出力できると、AI が 1 回の画像読み込みでモーション・手触り・遷移の流れをまとめて目視調整できる。
- **対応内容**: `uk run` に `--strip [out.png]`、`--step <N>`（デフォルト `15`）、および `--frames <start..end | count>` 範囲指定（`--start-frame` 併用可）を追加した。指定区間の `render_target` を `--step` 間隔でキャプチャし、内蔵フォントによる `#60`, `#75` 等のフレーム番号ラベル付きグリッド PNG 1 枚に合成して保存する（パス省略時は `screenshots/<stem>_strip_001.png` へ自動連番保存）。テストおよび仕様書を更新した（`src/cli.rs`, `src/preview.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ③ 引数／環境変数による任意ステージ・状態への直行（`--arg` / `ENV`） 【対応済み（Step 1）】
- **背景**: 現状はタイトル画面から始まるため、後半ステージ・ボス戦・リザルト画面をコードを書き換えずに直接起動・撮影・検証する手段がない。
- **改善要望**: `uk run game.rb --arg stage=4` のようにスクリプト側から参照可能な実行時引数／環境変数を渡せると、コードを汚さずに全ステージ・全ボス・特殊状態を順番に起動してバランス調整やスクリーンショット検証を回せる。
- **対応内容**: `uk run` および `uk check`（`uk run-with-edit` 含む）に `-a key=val` / `--arg key=val`（`=val` 省略時は `"1"`）および `<script.rb>` 直後の `key=val` 位置引数取り込み（既存の `ARGV` / `$ARGV` 後方互換維持、`-s stage=4` 等の自動連番出力との併用、ホットリロード／`restart` 時の引数保持）を追加した。Ruby 側には `default` の型（`Integer` / `Float` / `Symbol` / `Boolean` / `String` / `nil`）に合わせて自動変換する `arg(key, default = nil)`、パース済み引数定数 `ARGS`（`Symbol => String`）、OS 環境変数定数 `ENV`（`String => String`、`wasm32` では空 Hash `{}`）を実装し、テストおよび仕様書を更新した（`src/cli.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ④ プレイ統計・メトリクス集計とバランス診断 【対応済み（Step 5）】
- **改善要望**: ヘッドレス実行やボットプレイ時に「1ステージあたりの所要フレーム数・被弾回数・リトライ回数」「画面上に敵やギミックが存在しない空白時間（Idle率）」「パズル面における最短手数ソルバー検証フック」等を標準出力へダンプできると、「3面だけ難しすぎる」「ボスのHPが低すぎて10秒で終わる」といった偏りをデータから機械的に補正できる。
- **対応内容**: `uk check --stats`（`--gacha` / `--inputs` / `--arg` と併用可）を追加し、`StatsCollector` と `SoundBank::total_sfx_triggers` によりシーン／ステージ別の滞在フレーム数、`trace_event` 発生回数（`hit`, `dead`, `retry`, `clear` 等）、フレームあたりの `spr` 描画数・SFX 発火数・Idle 率を標準出力へサマリ出力するようにした。あわせて、`uk check` 時にスクリプト側の検証フック（`def uk_verify` / `def check_balance`）を自動実行し、例外送出または `false` 返却時に失敗させる仕組みを実装した（`src/cli.rs`, `src/sound.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ⑤ レイアウトはみ出し・未使用リソースの自動警告（`uk check` 拡張） 【対応済み（Step 2）】
- **背景**: Phase 5 では「`map_objects` の `:type` が `String` だったため敵が生成されていなかった（66番）」「テキストが枠を数pxはみ出していた（68番）」といった問題を PNG の目視確認で発見した。
- **改善要望**: `uk check` 実行時に、`print_text` の画面外はみ出しや、`@OBJECTS` / `@MAP` で定義されたオブジェクト種別・スプライトが 1 度も参照・描画されなかった場合の `[WARNING]` を出せると、調整ループでの見落としをゼロにできる。
- **対応内容**: `uk check` にヘッドレス実行中の `print_text` はみ出し検知（`camera(0, 0)` 時および `clip` 指定時にピクセル矩形・超過 px 数を `[WARNING]` 出力、毎フレーム重複抑制）と、未使用リソース検知（`@SPRITE :name` および `@OBJECTS` の種別が `@MAP` エイリアス・スクリプト内シンボル・実行時描画／参照のいずれでも使われない場合に `[WARNING]` 出力）を追加した。また、`[WARNING]` が 1 件でもあれば終了コード `1` で失敗させる `--strict` オプションを実装し、テストおよび仕様書を更新した（`src/cli.rs`, `src/font.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。
