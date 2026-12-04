# Usakame Engine & mrubyedge 開発フィードバック・改善要望メモ（Phase 5: 61〜70）

Phase 4（`docs/engine_feedback_phase4.md`）で整備された新機能（名前付き複数タイルマップ `@MAP :name`、オブジェクト配置 `@OBJECTS :name`、ランタイムAPI `map(:layer)` / `map_use` / `map_reset` / `map_size` / `mfind` / `map_objects`、非対話マップ検証 CLI `uk map`、`uk sfx` 4ch拍数不一致警告、`USAKAME_SAVE_DIR`）を全面活用し、**タイルマップ全面解禁＆サウンド個性化**をテーマに計10本（No.61〜70）を連続制作した振り返りです。

---

## 1. Phase 5 新機能・CLI ツールで劇的に良くなった点

### ① 名前付き複数タイルマップ（`@MAP :name`）と 1文字エイリアス引き継ぎ
- **複数ステージ・双子マップ・背景レイヤーの簡潔な記述**:
  - `63_sliding_knight_dx.rb`（全12面）、`67_tank_ricochet_dx.rb`（全12面＋対戦アリーナ）のように、多数のステージを `@MAP :stage01..:stage12` として1ファイル内に宣言的に並べるだけで即座にステージ管理が完結した。
  - `61_shinobi_scroll.rb` や `70_chrono_tower_70.rb` では、`map(:bg_castle)` / `map(:bg_gears)` によりカレントマップを切り替えずに視差背景レイヤーを重ね描きできた。
  - `70_chrono_tower_70.rb` では `:past_1..4` と `:future_1..4` の双子マップを `map_use` で瞬時に切り替え、過去の `mset` 行動を未来マップへ波及させる時空ギミックをクリーンに実装できた。
- **1文字エイリアスの引き継ぎ**:
  - 最初の `@MAP` で `W = :wall` 等を宣言すれば後続マップへ自動引き継ぎされるため、全12面の記述量が大幅に削減され可読性が向上した。

### ② ランタイムタイル操作（`mget` / `mset` / `mdel` / `mfind` / `map_reset`）
- **破壊・開墾・解錠・一括検索**:
  - `mdel` による障子破壊（61）・崩落橋（62）・レンガ壁破壊（67）・レーザー解除（69）や、`mset` による薄氷割れ（63）・アイテムドロップ（64）・作物成長（68）が直感的に書けた。
  - `mfind(:brazier)`（65）、`mfind(:terminal)`（69）、`mfind(:sprinkler)`（68）、`mfind(:warp)`（63）により、盤面走査ループを書かずにギミック対象を一括検索できた。
  - `map_reset` によりリトライ時の初期マップ復元が1行で完結した。

### ③ `uk map` ＆ `uk sfx` 4ch 拍数検証 CLI
- **`uk map` によるステージ一括目視レビュー**:
  - ゲームを起動せずとも全ステージのタイル配置・未定義タイル有無・`@OBJECTS` 座標を1枚の PNG（`tmp/map.png`）で俯瞰でき、壁の抜けや配置ズレを即座に発見できた。
- **`uk sfx` 4ch 拍数不一致 `[WARNING]`**:
  - `verify_game.ps1` の警告エラー化と相まって、全10作品・全 `@MUSIC`（和風都節・カントリー・3/4ワルツ・ファンク・フリジアン・バロック・マーチ・琉球・ジャズ・ゴシック）の `ch0`〜`ch3` 拍数ズレを 100% 機械的にゼロへ追い込めた。

---

## 2. Phase 5 で新たに踏んだ制約・気づき・今後の改善要望

### ① `map_objects` の `o[:type]` が `String` で返る仕様 【対応済み (`5f30daf`)】
- **現象**: `@OBJECTS` で `knight 64 80` と記述し `map_objects` を呼ぶと、戻り値の Hash は `{:x=>64, :y=>80, :type=>"knight"}` となり、`:type` の値が `Symbol`（`:knight`）ではなく **`String`（`"knight"`）** で返る。
- **踏んだ罠**: スプライト名やテーブルキーをシンボルで統一している場合、`o[:type] == :knight` や `$unit_specs[o[:type]]` が一致せずオブジェクトが生成されないバグを踏みやすい（Phase 5 では `o[:type].to_sym` で変換して対応）。
- **改善要望**: `map_objects` の `:type` を `Symbol` で返す（または `docs/api.md` に `:type` が `String` である旨を明記する）と、Ruby 側の `@SPRITE :name` / `$hash[:name]` とシームレスに噛み合う。
- **対応内容**: `map_objects` / `objects` の返却 Hash における `o[:type]` を `String` から `Symbol`（例: `:knight`）へ変更し、`@SPRITE :name` やシンボルキーのテーブルと直接一致するよう対応した。あわせて既存サンプルおよび仕様書・テストを更新した（`src/main.rs`, `examples/tiny_dungeon.rb`, `src/tests.rs`, `docs/api.md`, `AGENTS.md`）。

### ② mrubyedge における未対応構文・メソッドの発見 【対応済み (`71fbeff`)】
- **動的シンボル補間 `:"prefix_#{var}"` 非対応**:
  - `67_tank_ricochet_dx.rb` で `:"tank_#{f[:kind]}"` を使用したところ、実行時に `not implemented: INTERN: Not supported yet` パニックが発生した。ハッシュテーブルに `:tank_heavy` 等のシンボルリテラルを直接持たせることで回避した。
- **`nil.to_i` 未定義**:
  - `63_sliding_knight_dx.rb` の `uk check -g` テストにて、`save_get` から復元したハッシュの未登録キーに対して `hash[key].to_i` を呼んだ際、`NoMethodError: undefined method 'to_i' for NilClass` が発生した。`val ? val.to_i : 0` の明示ガードが必須。
- **改善要望**: `docs/mrubyedge_api.md` の注意点リストに「動的シンボル補間 `:"...#{}"` 不可」「`nil.to_i` 不可」を追記すると、AI・開発者双方の事前回避精度がさらに高まる。
- **対応内容**: `NilClass#to_i`, `NilClass#to_f`, `NilClass#to_a`, `NilClass#to_h` および `Symbol#to_sym`, `Symbol#intern` を VM 起動時定義に追加し、`nil.to_i` 等が標準 Ruby 同様に動作するよう対応した。また、動的シンボル補間 `:"prefix_#{x}"` が `OP_INTERN` 未実装により非対応である旨と代替パターン（`"prefix_#{x}".to_sym` 等）をドキュメントに明記し、テストを追加した（`src/main.rs`, `src/tests.rs`, `docs/mrubyedge_api.md`, `AGENTS.md`）。

### ③ `USAKAME_SAVE_DIR` とサンドボックス環境での `uk run` 【対応済み (`f9736f5`)】
- `uk check` はインメモリ動作で警告なしだが、`uk run ... -s` でスクリーンショット撮影を行う際、環境変数 `USAKAME_SAVE_DIR` を指定しない場合は OS 標準ディレクトリへの書き込み権限エラー（`[save] Failed to write save data`）がログに出る（実行自体は継続）。検証スクリプト（`scripts/verify_game.ps1` 等）側でも `USAKAME_SAVE_DIR=tmp/saves` をデフォルト設定しておくとさらにクリーンになる。
- **対応内容**: `uk run` の自動撮影モード（`-s` / `--gif`）実行時、`USAKAME_SAVE_DIR` が未設定の場合は `SaveStore` をインメモリ（一時）モードで動作させるよう変更し、サンドボックス環境でも `[save] Failed to write save data` 警告が出ないよう対応した（`USAKAME_SAVE_DIR` 指定時は従来通り指定ディレクトリへ永続化）（`src/save.rs`, `src/main.rs`, `src/tests.rs`, `docs/api.md`）。
