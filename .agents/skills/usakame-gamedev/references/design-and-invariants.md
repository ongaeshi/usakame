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

### 実装例（クラスベースシーン / `uk_verify_once` 単体テスト＆物理到達性検証）

`def uk_verify_once(scene)` は `--seeds 1..20` でも先頭シードで **1回だけ** 実行されるため、ゲームルールの単体テスト（役判定・経路探索・盤面生成）や物理到達性の数学的証明（ジャンプ頂点で弱点・目標軌道に届くか／地上素振りでは届かないか等）を内蔵するのに最適です。

```ruby
# 起動時1回だけの単体テスト・物理到達性・全ステージ構造チェック
def uk_verify_once(scene)
  # 例1: コアルール／アルゴリズムの単体テスト（パズル経路・役判定など）
  # raise "Solver failed on basic case" unless MyEngine.can_solve?(sample_board)

  # 例2: 物理到達性の自動証明（パラメータ調整で届かなくなる事故を防止）
  # apex_y = ground_y - (jump_vy * jump_vy) / (2.0 * gravity)
  # raise "Target unreachable at jump apex" if apex_y > target_y + hit_margin

  # 例3: 必須オブジェクト・全ステージ座標順序の検証
  spawns = map_objects(:player)
  raise "Missing :player spawn in @OBJECTS" if spawns.empty?

  true
end

# 毎シード終了時の状態破綻チェック
def uk_verify(scene)
  if scene.is_a?(GameScene)
    raise "Invalid HP: #{scene.hp}" if scene.hp < 0 || scene.hp > scene.max_hp
    raise "Player escaped screen: (#{scene.px}, #{scene.py})" if scene.px < -16 || scene.px > 272
  end

  true
end

# 複数シード統計（uk check --seeds 1..20 --jobs auto --no-draw --stats）用の数値メトリクス返却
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
- [ ] `def uk_verify_once(scene)` でルール単体テスト・物理到達性・全ステージ不変条件を検証し、`def uk_verify(scene)` / `def check_balance(scene)` で状態破綻と評価指標 Hash を返す設計にした。
- [ ] 使用する Ruby 構文が `docs/mrubyedge_api.md` の制約に違反していない（`compact!`, `shuffle!`, `hash.include?`, ブロック引数の配列展開, 複数行 `attr_reader`, `f(x, k: v)` 暗黙ハッシュ等を使わない）。
