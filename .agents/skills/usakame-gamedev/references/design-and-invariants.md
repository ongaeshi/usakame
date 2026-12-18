# Phase 1: コンセプト発散 ＆ 不変条件（Invariants）設計

このガイドは、実装に入る前のゲームコンセプト選定と、`uk check` で毎回検証可能な不変条件（Invariants）の設計手順をまとめます。

---

## 1. コンセプト発散（3案比較テンプレート）

単一アイデアに飛びつかず、Usakame の制約（`256×256`、方向4キー＋2ボタン、1ファイル完結）を活かす 2〜3 案を比較してから 1 案を選びます。

| 評価軸 | 確認する問い |
| :--- | :--- |
| **1画面での可読性** | `256×256`（16×16 タイルなら 16×16 マス）で、プレイヤー・敵・弾・安全領域が一瞬で見分けられるか？ |
| **2ボタンの役割分担** | ボタン `1`（主アクション）とボタン `2`（補助/リスク行動）が明確に分かれているか？ |
| **リスク＆リターン** | 安全策ばかり取るとスコアが伸びない／時間が尽きるなど、踏み込む動機があるか？ |
| **退屈な最適解の不在** | 放置・1ボタン連打・画面端ガン待ち・往復パターン固定が最強にならないか？ |

---

## 2. 退屈な最適解（Degenerate Strategies）を潰すルール設計

以下の 4 パターンは自律テスト時に必ずチェックします。

1. **放置（Idle）対策**:
   - 狙い撃ち弾、追尾敵、時間制限、または床の崩落など「動かないと確実に不利になる」圧力を入れる。
2. **連打（Mash）対策**:
   - 連打すると硬直・ゲージ枯渇・反動・誤爆が起きる、あるいはタイミング一致で大きな報酬が出る設計にする。
3. **画面端・安全地帯待ち対策**:
   - 画面端で敵が湧かない／弾が当たらない死角を作らない。中央付近に高スコアアイテムや目標物を配置する。
4. **空白時間（Dead Time）対策**:
   - 敵を倒し切った後に次のウェーブまで長時間何も起きない状態を避ける（`uk check --stats` の `idle_frames` や `events` 密度で検知可能）。

---

## 3. 不変条件（Invariants）のコード化（`uk_verify` / `check_balance`）

Usakame の `uk check` は、スクリプトに `def uk_verify` または `def check_balance`（および `def uk_verify_once`）が定義されているとヘッドレス実行の末尾で自動呼び出しします。引数を 1 つ取る形式（`def uk_verify(scene)` / `def check_balance(scene)`）にすると、アクティブな `current_scene`（未設定時は `nil`）が自動で渡されます。

* 例外を `raise` する、または `false` を返すと `uk check` が非ゼロ終了します。
* `Hash`（数値項目を含む）を返すと、`uk check --seeds` 実行時に全シードの **mean / min / max / median** が自動集計されます。

### 実装例（クラスベースシーン / mrubyedge 準拠）

```ruby
# 構造的不変条件の検証（マップ整合性・到達性・パズル可解性など）
def uk_verify(scene)
  # 例1: 必須オブジェクトが配置されているか
  spawns = map_objects(:player)
  raise "Missing :player spawn in @OBJECTS" if spawns.empty?

  # 例2: GameScene の座標・HP・スコアが異常値になっていないか
  if scene.is_a?(GameScene)
    raise "Invalid HP: #{scene.hp}" if scene.hp < 0 || scene.hp > scene.max_hp
    raise "Player escaped screen: (#{scene.px}, #{scene.py})" if scene.px < -16 || scene.px > 272
  end

  true
end

# 複数シード統計（uk check --seeds 1..20 --no-draw --stats）用の数値メトリクス返却
def check_balance(scene)
  return {} unless scene.is_a?(GameScene)

  # 致命的な破綻があれば false / raise で即座に検知
  return false if scene.total_spawned == 0 && scene.frame > 120

  {
    score: scene.score,
    survived_frames: scene.survived_frames,
    hits: scene.hit_count,
    kills: scene.kill_count
  }
end
```

---

## 4. Phase 1 完了チェックリスト

- [ ] 2〜3 案を比較し、選んだ 1 案の「コア操作」「リスク＆リターン」「敗北条件」を 3 行以内で言語化した。
- [ ] 放置・連打・安全地帯待ちが最適解にならない仕組みをルールに組み込んだ。
- [ ] `def uk_verify(scene)` でマップ／状態破綻を検知し、`def check_balance(scene)` で評価指標 Hash を返す設計にした。
- [ ] 使用する Ruby 構文が `docs/mrubyedge_api.md` の制約に違反していない（`array.sample`, `hash.key?`, `gsub`, ブロック引数の配列展開などを使わない）。
