---
name: usakame-gamedev
description: >-
  Autonomous game development and iterative tuning workflow for the Usakame (uk) game engine.
  Use when designing, building, playtesting, balancing, or polishing a complete Usakame Ruby game
  end-to-end using headless verification (--seeds, --no-draw, --stats, --strict, --inputs, --trace,
  uk_verify / check_balance), human replay recording (--record), and visual inspection (--strip, spr/map/sfx).
---

# Usakame Autonomous GameDev Workflow

**Usakame (`uk`)** エンジン上で、AI エージェントが「作って終わり」にせず、**設計 → 実装 → 定量シミュレーション調整 → 手触り・視認性・サウンド仕上げ** を自律的に反復するための統合ワークフロースキルです。

---

## 0. Usakame 固有の前提条件

| 項目 | 仕様・制約 |
| :--- | :--- |
| **画面解像度** | 標準 `256 × 256`（`config(width:, height:)` で変更可、16×16 基準タイル） |
| **入力体系** | 方向4キー（`:left`, `:right`, `:up`, `:down`）＋ 2ボタン（`1`, `2`）＋ 任意でマウス（`:mouse_l` 等） |
| **ファイル構成** | 単一 `.rb`（クラスベースシーン `run TitleScene.new` + `EffectSystem` + `$cfg`）＋ `__END__` 末尾リソース（`@PALETTE`, `@SPRITE`, `@MAP`, `@OBJECTS`, `@SFX`, `@MUSIC`） |
| **Ruby 実行環境** | **mrubyedge v2.2.0 (`ruby-compat` 有効)**（`sample`, `shuffle`, `key?`, `gsub`, `Array#[start, len]` 等は利用可能。`compact!`, `shuffle!`, `hash.include?`, `sleep`, `Time.now`, 複数行 `attr_reader`, `f(x, k: v)` 暗黙ハッシュ等は非対応。`docs/mrubyedge_api.md` 必須確認） |
| **スプライト生成** | 主人公・ボス等 → `/usakame-sprite`、プロトタイプ・量産 → `/usakame-sprite-fast` |

---

## 1. 3フェーズ自律開発ループ

各フェーズの詳細チェックリストとコードパターンは `references/` 配下を参照してください。

### Phase 1: 題材からの発散・足切り ＆ 面白さの源泉・不変条件設計
詳細: [references/design-and-invariants.md](references/design-and-invariants.md)

1. **題材の受け取り（ランダムタグまたはテーマ文章）**: ユーザーから与えられたランダムタグ群またはテーマ文章を出発点にする（未指定ならユーザーに確認する）。タグが与えられた場合は**引き直し・無視をせず**、組み合わせにくくても曲解・別レイヤー化（主アクション＋パワーアップ等）してすべて活かす。
2. **10案発散と足切り**: 既存作（`examples/` や既出作）を確認したうえで 10 案ほど出して比較し、**既存作とほぼ同じもの**・**同じ操作の繰り返しが最善になるもの**・**敵の位置や数が変わっても同じ場所で同じ操作を続ければ済むもの**を落とす。
3. **面白さの源泉 4 点の明文化（実装前必須）**: コードを書く前に、①遊んでいる最中の感覚（1文）、②単純プレイ（何もしない・連打・押しっぱなし・定位置）が上手なプレイに負ける理由（書けない案はボツ）、③得点や進行が生まれる出来事、④時間がたつと何が難しくなるか、を文章化する。
4. **不変条件のコード化**: 4 点を踏まえ、パズル可解性・マップ到達性・パラメータ整合性・バランス閾値を `def uk_verify_once(scene)` / `def uk_verify(scene)` / `def check_balance(scene)` としてスクリプトに埋め込み、`uk check` で毎回自動検証する。

### Phase 2: ファーストプレイアブル ＆ ボット・複数シード統計による調整
詳細: [references/refinement-and-tuning.md](references/refinement-and-tuning.md)

1. **テストフックの埋め込み（通常プレイ時はゼロ負荷）**:
   - `arg(:stage, 1)` / `arg(:scene, :title)` / `arg(:bot, :none)` で任意ステージ・ボット動作へ直行できるようにする。
   - `update` 内で `trace(...)` / `trace_event(...)` を仕込む（Phase 1 の「③得点・進行が生まれる出来事」をイベント化し、`--trace` / `--stats` 無効時は no-op）。
2. **人間風ボットと人間プレイ録画による較正**:
   - `bot=human`（反応遅延 10〜18F、見落とし、操作クールダウンを持つボット）と、Phase 1 の「②単純プレイが負ける理由」に対応する反証ボット（`bot=idle` / `bot=mash` / 必要に応じ `bot=hold`・`bot=camp`）を実装し、意図したプレイが単純プレイを明確に上回るか検証する。
   - 人間のテストプレイがある場合は `uk run game.rb --record play.json` で録画し、`uk check game.rb --inputs play.json --trace trace.json --stats` でボットの成績と較正するとともに、**Phase 1 の「①遊んでいる最中の感覚（1文）」どおりに感じたか**を評価基準として確認する。
3. **複数シード高速統計 ＆ アブレーション（要素の足し引き）**:
   - `uk check game.rb scene=play bot=human --seeds 1..20 --frames 1800 --no-draw --stats` で 20 シード分の生存フレーム・`trace_event`・`check_balance` 返却 Hash の **mean / min / max / median** を取得する。
   - 敵種別・ギミック・弾速・出現間隔を 1 要素ずつ変更して再計測し、数値で難易度の偏り・時間経過による難化（④）・空白時間（Idle 率）を補正する。

### Phase 3: 手触り（Game Feel）・視認性・サウンド仕上げ
詳細: [references/feel-visuals-and-sound.md](references/feel-visuals-and-sound.md)

1. **手触り演出の実装**: ヒットストップ、画面揺れ（`camera` オフセット）、被弾フラッシュ、ノックバック、先行入力、コヨーテタイム、撃破パーティクルを追加する。
2. **連続フレーム目視確認（`--strip` / `--capture-on`）**:
   - `uk run game.rb scene=play --inputs play.json --strip tmp/strip.png --frames 1..120 --step 10` でジャンプ軌道・ノックバック・弾幕視認性・UI 遷移を 1 枚のコンタクトシート PNG で確認する。
   - `uk run game.rb --capture-on parry,catch --strip --capture-pad 3` で Phase 1 の「①遊んでいる最中の感覚」を生む決定的瞬間（`trace_event` 発火前後）を自動収録して絵として成立しているか確認する。点滅 UI は `--strip --frames 1..60 --step 10` または高デューティ比（`(@tick % 40) < 30`）で撮り逃しを防ぐ。
3. **厳格チェックとアセット品質保証**:
   - `uk check game.rb --strict -g --frames 180` でテキストはみ出し・未使用 `@SPRITE` / `@OBJECTS`・実行時例外をゼロにする。
   - `uk spr game.rb -s`、`uk map game.rb -s`、`uk sfx game.rb --check-only -q` で全アセットの音割れ・無音・視認性を検証する。

---

## 2. 自律開発 CLI クイックリファレンス

```powershell
# 構文・実行時エラー・テキストはみ出し・未使用リソース・uk_verify_once / uk_verify を一括厳格チェック
uk check game.rb -g --frames 180 --strict --stats

# 複数シード並列シミュレーション（draw スキップ＋イベント早期終了＋stderr 進捗表示、-q で進捗抑制可）
uk check game.rb scene=play bot=human --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead

# 人間プレイの入力録画（ウィンドウ終了または F10 で保存、シード自動記録・RLE 圧縮）
uk run game.rb --record play.json

# 確定入力の再生・状態トレース出力（クラスベースシーンの @ivar も直接計測可）
uk check game.rb --inputs play.json --trace trace.json --trace-vars @px,@py,@hp --stats

# 同じ確定入力またはイベント発火前後でフィルムストリップ PNG を撮影して目視確認
uk run game.rb --inputs play.json --strip tmp/strip.png --frames 1..120 --step 10
uk run game.rb scene=play bot=human --capture-on parry,clear --strip tmp/ev.png --capture-pad 2

# アセットのヘッドレス検証・PNG 出力（GUI 待機を防ぐため必ずフラグを付ける）
uk spr game.rb -s
uk map game.rb -s
uk sfx game.rb --check-only -q
```

---

## 3. クレジット・ライセンス

このスキル（`usakame-gamedev`）は、abagames 氏による **[agentic-gamedev-skills](https://github.com/abagames/agentic-gamedev-skills)**（MIT License）の知見をベースに、Usakame エンジンの仕様および CLI ワークフロー向けに改変・最適化したものです。ライセンス全文は同ディレクトリの [LICENSE](LICENSE) を参照してください。
