---
title: AI エージェント開発ガイド
description: Claude Code・Codex・Antigravity・Cursor などの AI コーディングエージェントと組み合わせて Usakame ゲームを自律開発・検証する実践ガイド。
---

# AI エージェント開発ガイド

Usakame は人間が手で書くだけでなく、Claude Code・Codex・Antigravity・Cursor といった AI コーディングエージェントと組んでゲームを反復開発することを前提に設計されています。

単一の `.rb` ファイルにロジック・ドット絵・マップ・サウンドがテキストとしてまとまっているため、エージェントはプロジェクト全体の構造を一度に把握でき、外部バイナリ資産の変換パイプラインを介さずに編集できます。

::: tip まずはプロンプトを自動生成してみる
作りたいゲームのジャンル・世界観・こだわりを選ぶだけで、Usakame の最新仕様と検証手順を盛り込んだ指示文を作成できる **[AI ゲーム制作プロンプトメーカー](/prompt/)** を用意しています。ローカル AI エージェント向け・Web チャット（ChatGPT / Claude 等）向けのどちらにも対応しています。
:::

---

## 1. `uk new` が自動で整えるファイル構成

新規プロジェクトを作成すると、`game.rb` と同時にエージェント向けの仕様書とワークフロースキルが配置されます。

```bash
uk new my_game
# 全サンプルコードを refs/examples/ に同梱したい場合
uk new my_game --with-refs
```

生成される主なファイルとその役割は次のとおりです。

| パス | 役割 |
| :--- | :--- |
| `AGENTS.md` | エージェント向けの運用ルール。mrubyedge の未実装メソッドや `mget` / `btn` の規約、ヘッドレス検証コマンドを定義 |
| `docs/api.md` | Usakame エンジン固有の描画・入力・マップ・背景・サウンド・セーブ API 仕様書 |
| `docs/mrubyedge_api.md` | mrubyedge v2.2.0（`ruby-compat` 有効）で利用できる Ruby 標準クラス・メソッド一覧と代替パターン |
| `.agents/skills/usakame-gamedev/` | 3 フェーズ自律開発ループ、不変条件設計、`BotInput` 構成、最終ゲート手順をまとめたスキル |
| `.agents/skills/usakame-sprite/` | カスタム `@PALETTE` を組み合わせた精細なドット絵生成スキル |
| `.agents/skills/usakame-sprite-fast/` | プロトタイプや雑魚敵・アイテム向けの高速なドット絵量産スキル |

エンジンをアップデートした後に既存プロジェクトのドキュメントとスキルを最新へ揃えたい場合は、プロジェクト直下で `uk update-docs` を実行します。

---

## 2. 丸投げで破綻させない 4 段階の実践ワークフロー

AI エージェントに「アクションゲームを作って」とだけ指示すると、起動はしても「放置しても死なない」「ジャンプで足場に届かない」「UI が画面端からはみ出している」といった破綻が残りやすくなります。

Usakame では、次の 4 段階を CLI だけで回すことで、人間が毎フレーム目視しなくても品質を収束させられます。

### 段階 1: コンセプトと不変条件（`uk_verify`）を先にコード化する

ゲーム本体を書き始める段階で、破綻してはならない条件を Ruby 関数としてスクリプトに組み込みます。`uk check` は以下の 3 つのフック関数を検出すると自動実行します。

- `uk_verify_once(scene)`: `--seeds` 指定時でも先頭シードで 1 回だけ実行されます。パズルの BFS 可解性証明、ジャンプ頂点の物理到達性、ルール判定の単体テストを置きます。
- `uk_verify(scene)`: 各シードの実行終了時に呼ばれます。座標逸脱や HP 異常、必須オブジェクトの欠損を検知したら `false` を返すか `raise` します。
- `check_balance(scene)`: 各シード終了時にスコア・生存フレーム・撃破数などの数値 Hash を返すと、`--seeds` 実行時に mean / min / max / median が自動集計されます。

```ruby
def uk_verify(scene)
  return true unless scene.is_a?(GameScene)
  raise "player out of bounds" if scene.px < 0 || scene.px > 400
  true
end

def check_balance(scene)
  { score: scene.score, cleared: scene.cleared? ? 1 : 0 }
end
```

### 段階 2: 複数シード並列検証でバランスを数値確認する

乱数を使うゲームを 1 回だけ試して調整すると、たまたま当たりシードを引いただけで合格と誤認してしまいます。`--seeds` と `--jobs`、`--no-draw` を組み合わせると、描画コストを省いたまま複数シードを並列シミュレーションできます。

```bash
# 人間相当ボット・放置ボット・連打ボットを比較する例
uk check game.rb scene=play bot=human --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
uk check game.rb scene=play bot=idle  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
uk check game.rb scene=play bot=mash  --seeds 1..20 --jobs auto --frames 1800 --no-draw --stats --stop-on-event clear,dead
```

`bot=human` が `bot=idle` と `bot=mash` を明確に上回り、かつ `time_to_first_death` やクリア率に極端な偏りがない状態までパラメータを 1〜2 個ずつ調整します。

### 段階 3: 連続フレーム撮影とアセット診断で見た目と音を検収する

数値で破綻がなくなったら、エージェント自身が画像と波形を確認できる非対話コマンドで検収します。

```bash
# テキストはみ出し・未使用スプライト・未定義SFXをエラー扱いで検証
uk check game.rb --strict -g --frames 180

# 指定区間の連続フレームをフレーム番号付き 1 枚 PNG へ合成
uk run game.rb --strip --frames 30..210 --step 15

# trace_event(:clear) 発火の前後フレームを自動収録
uk run game.rb --capture-on clear,dead --strip --capture-pad 2

# スプライト一覧・マップ・サウンド（無音/音割れ/4ch拍数一致）を検証
uk spr game.rb -s
uk map game.rb -s
uk sfx game.rb --check-only -q
```

### 段階 4: 人間による手触り確認と微調整

最終的な面白さや操作感の確認は人間が行います。人間が実際に遊んだ操作ログは `--record` で JSON へ保存でき、同じ入力をエージェント側の再現テストにそのまま渡せます。

```bash
# 人間プレイの入力とシードを RLE 圧縮 JSON に録画（終了時または F10 で保存）
uk run game.rb --record play.json

# 録画した入力をヘッドレスで決定論的に再生し、状態トレースを出力
uk check game.rb --inputs play.json --trace trace.json --trace-vars @x,@y,@score --stats
```

ドット絵の細かい輪郭や配色だけを直したい場合は、`uk edit game.rb` で内蔵スプライトエディタを開き、対象の `@SPRITE` ブロックだけを非破壊で保存できます。

---

## 関連リファレンス

- 質問に答えるだけで制作指示文を作れる [AI ゲーム制作プロンプトメーカー](/prompt/) も活用できます。
- より詳しい設計論と実戦パターンは [自律ゲーム開発ガイド（原本同期）](/reference/autonomous-gamedev) にまとめています。
- エージェントが書き誤りやすいメソッドの境界は [mrubyedge Ruby 対応表](/reference/mrubyedge-api) を参照してください。
