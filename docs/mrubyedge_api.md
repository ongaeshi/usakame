# mrubyedge & Usakame Ruby API リファレンス

本ドキュメントは、**Usakame** エンジンのスクリプト実行基盤である **mrubyedge v2.2.0（`ruby-compat` 有効）** および Usakame による補完拡張で提供されている Ruby 組み込みクラス・メソッドの完全一覧と、CRuby（標準 Ruby）との違い・未実装メソッドの注意点をまとめたリファレンスです。

AI エージェントや開発者が Ruby コード（`game.rb` やスクリプト）を作成・編集する際は、**本ドキュメントに記載されているメソッドのみを使用**してください。

---

## 1. ⚠️ 最重要：よくある未定義メソッド（NoMethodError）と代替コード

Usakame は **mrubyedge v2.2.0（`ruby-compat` 有効）** を採用しています。
`ruby-compat` により、`Array#sample` / `shuffle` / `reverse` / `reverse!` / `delete` / `dig` / `take` / `drop` / `zip` / `rotate` / `insert`、`Hash#key?` / `member?` / `value?` / `fetch` / `dig` / `values_at` / `invert` / `keep_if` / `transform_keys` / `transform_values`、`String#gsub` / `sub` / `reverse` / `tr` / `ljust` / `rjust` / `center` / `%`、`Integer#upto` / `downto` / `even?` / `odd?` / `zero?` / `positive?` / `negative?` / `gcd` / `lcm`、`Float#floor` / `ceil` / `round` / `truncate`、`Enumerable#filter_map` / `flat_map` / `group_by` / `min_by` / `max_by` / `tally`、`Range#begin` / `end` / `cover?` / `step`、`Comparable`、`Math`、`Object#instance_variables` / `instance_variable_get` / `instance_variable_set` / `send` / `tap` / `then` 等が公式に利用できます。

一方、以下のメソッド・構文は引き続き未実装のため、代替パターンを使用してください。

| 使えないメソッド (CRuby) | 理由 / 状態 | 推奨される代替パターン |
| :--- | :--- | :--- |
| `array.compact!` / `shuffle!` | 一部破壊的版は未実装 | `array = array.compact` / `array = array.shuffle` |
| `hash.include?(k)` | 未実装 | **`hash.key?(k)`** または **`hash.has_key?(k)`** を使用する |
| `hash.select` / `reject`（Hash 返却版） | Enumerable 経由のため配列返却になる | 手動ループ（`res = {}; hash.each { \|k, v\| res[k] = v if ... }`）または `keep_if` |
| `sleep(sec)` | 未実装 | ゲームループ内のフレームカウンタやタイマー変数で管理 |
| `Time.now` | 未実装 | フレーム数（毎フレーム `update` 呼び出しでカウント）で経過時間を計測 |
| `eval`, `require`, `load` | 未実装 | 単一ファイル構成で記述する |
| `ENV` | セキュリティおよび WASM 互換性のため未提供 | 実行時引数は `arg(:key, default)` / `ARGS` を使用する |
| `:"prefix_#{var}"`（動的シンボル補間） | mrubyedge の `OP_INTERN` 命令未実装（実行時パニック） | `"prefix_#{var}".to_sym` またはシンボルリテラルのハッシュテーブル管理 |
| `[[a, b]].each do \|x, y\|` | ブロック引数の配列展開非対応 | `each do \|pair\| x = pair[0]; y = pair[1]` のように1引数で受けて添字アクセス |
| 複数行の `attr_reader :a,\n :b` | 実行時に `Class#attr_reader must be called with symbols` で失敗する場合がある | 1行ごとに `attr_reader :a, :b` のように分割して記述する |
| `f(x, k: v)`（`def f(x, opts = {})` への暗黙ハッシュ渡し） | 位置デフォルト引数 `opts = {}` にキーワード引数が渡らず `nil` になる | `f(x, { k: v })` のように明示的に `{}` ハッシュで渡す |

---

## 2. クラス・モジュール別 API リスト

### 2.1 Object / Kernel

すべてのオブジェクトやトップレベルで利用可能な基本メソッドです。

#### 利用可能なメソッド
* **出力・デバッグ**
  * `puts(*args)` : コンソールに改行付きで出力
  * `print(*args)` : 改行なしで出力（`ruby-compat`）
  * `p(*args)` : オブジェクトを `inspect` 形式で出力
  * `debug(*args)` : デバッグ出力
* **オブジェクト比較・型判定・凍結**
  * `==`, `!=`, `===`, `<=>`, `eql?`, `hash`
  * `nil?` : `nil` かどうか判定
  * `!` : 否定（Truthy / Falsy 判定）
  * `is_a?(klass)`, `kind_of?(klass)` : 型チェック
  * `class` : オブジェクトのクラスを返す
  * `respond_to?(sym)` : メソッドの存在チェック
  * `object_id`, `__id__` : オブジェクトID
  * `freeze`, `frozen?` : 凍結・凍結判定（`ruby-compat`）
* **型変換・文字列化**
  * `to_s`, `inspect`
  * `Integer(val)`, `Float(val)`, `String(val)` : 厳格な型変換（`ruby-compat`）
* **フロー制御・手続き・パイプライン**
  * `initialize`
  * `raise(msg)` : 例外を発生
  * `block_given?` : ブロックが渡されたか判定
  * `proc`, `lambda` : Proc オブジェクトの生成
  * `loop { ... }` : 無限ループ
  * `send(name, *args)`, `__send__(name, *args)`, `public_send(name, *args)` : メソッドの動的呼び出し
  * `method_missing(sym, *args)` : 未定義メソッドフック
  * `extend(mod)` : モジュールの特異クラスへの include
  * `tap { |x| ... }` : ブロックを実行して `self` を返す（`ruby-compat`）
  * `then { |x| ... }`, `yield_self { |x| ... }` : ブロックの評価結果を返す（`ruby-compat`）
  * `wasm?` : WASM 環境かどうか判定
* **リフレクション**
  * `instance_variables`, `instance_variable_get(name)`, `instance_variable_set(name, val)`, `instance_variable_defined?(name)`（`ruby-compat`）
  * `global_variables`, `global_variable_get(name)`（Usakame 拡張）
* **フォーマット（`ruby-compat`）**
  * `sprintf(fmt, *args)` / `format(fmt, *args)` : 書式付き文字列生成（`%d`, `%f`, `%s`, `%02d` 等に対応）
* **乱数（Usakame 拡張・`--seed` 決定論的リプレイ対応）**
  * `rand()` : `0.0 <= x < 1.0` の Float 乱数
  * `rand(max)` : `0 <= x < max` の Integer 乱数（整数引数）
  * `rand(range)` : `range.begin <= x <= range.end` の範囲乱数（例: `rand(1..6)`）
  * `srand(seed = nil)` : 乱数シードの設定

---

### 2.2 Array

配列クラス。`Enumerable` を include しています。

#### 利用可能なメソッド
* **構築・要素操作**
  * `Array.new`
  * `arr + other` : 配列の連結
  * `arr << item`, `arr.push(item)` : 末尾への追加
  * `arr.concat(other)` : 破壊的連結（`ruby-compat`）
  * `arr[index]`, `arr.at(index)` : インデックスアクセス（負の添字対応）
  * `arr[start, len]`, `arr[start..end]`, `arr[start...end]`, `arr.slice(...)` : 部分配列スライス（Usakame 補完）
  * `arr[index] = val` : 代入
  * `arr.dig(*indices)` : ネスト配列・ハッシュの安全な参照（`ruby-compat`）
  * `arr.values_at(*indices)` : 複数インデックスの要素取得（`ruby-compat`）
  * `arr.first`, `arr.last` : 先頭／末尾要素
  * `arr.take(n)`, `arr.drop(n)` : 先頭 n 個の取得／除外（`ruby-compat`）
  * `arr.pop` : 末尾から取り出して削除
  * `arr.shift` : 先頭から取り出して削除
  * `arr.unshift(item)` : 先頭に追加
  * `arr.insert(idx, *items)` : 指定位置へ挿入（`ruby-compat`）
  * `arr.fill(val, ...)` : 要素の塗りつぶし（`ruby-compat`）
  * `arr.delete(item)` : 一致要素の削除（`ruby-compat`）
  * `arr.delete_at(index)` : 指定位置の要素を削除
  * `arr.clear` : 全要素をクリア
* **反復・検索**
  * `arr.each { |item| ... }`
  * `arr.reverse_each { |item| ... }`（`ruby-compat`）
  * `arr.each_with_object(obj) { |item, obj| ... }`（`ruby-compat`）
  * `arr.empty?` : 空配列か判定
  * `arr.size`, `arr.length` : 配列の要素数
  * `arr.include?(item)` : 要素が含まれるか判定
  * `arr.index(item)` / `arr.index { |x| ... }`, `arr.find_index(...)` : 最初に一致する要素のインデックス（`ruby-compat`）
  * `arr.rindex(item)` / `arr.rindex { |x| ... }` : 最後に一致する要素のインデックス（`ruby-compat`）
* **並び替え・ランダム・変換**
  * `arr.reverse`, `arr.reverse!` : 逆順配列の生成／破壊的逆順（`ruby-compat`）
  * `arr.rotate(n = 1)` : 要素のローテーション（`ruby-compat`）
  * `arr.shuffle` : シャッフルした新配列（`ruby-compat`・`srand` 連動）
  * `arr.sample`, `arr.sample(n)` : ランダム抽出（`ruby-compat`・`srand` 連動）
  * `arr.zip(*others)`, `arr.product(*others)` : 組み合わせ・直積（`ruby-compat`）
  * `arr <=> other` : 辞書順比較（`ruby-compat`）
  * `arr & other` : 積集合、`arr | other` : 和集合
  * `arr.dup` : 浅いコピー
  * `arr.to_s`, `arr.inspect`
  * `arr.join(sep = "")` : 文字列連結
  * `arr.flatten`, `arr.flatten!` : 平坦化
  * `arr.pack(template)` : バイナリパック
* **破壊的走査・ソート**
  * `arr.map! { |x| ... }`
  * `arr.select! { |x| ... }`
  * `arr.reject! { |x| ... }`（非破壊版 `arr.reject { |x| ... }` も利用可能）
  * `arr.sort!`, `arr.sort_by! { |x| ... }`
  * `arr.uniq!`
* **Enumerable 経由で利用可能なメソッド**
  * セクション 2.3 の全メソッド

---

### 2.3 Enumerable

`Array`, `Hash`, `Range` に include されているコレクション用モジュールです。

#### 利用可能なメソッド
* **コア（prelude）**
  * `map { |x| ... }`
  * `find { |x| ... }`
  * `select { |x| ... }`
  * `all? { |x| ... }`, `any? { |x| ... }`
  * `count` / `count { |x| ... }`
  * `compact`
  * `delete_if { |x| ... }`
  * `each_with_index { |x, i| ... }`
  * `sort` / `sort { |a, b| ... }`, `sort_by { |x| ... }`
  * `max`, `min`, `minmax`
  * `reduce(init) { |acc, x| ... }`
  * `sum`
  * `to_a`
  * `uniq`
* **`ruby-compat` 追加メソッド**
  * `filter { |x| ... }`, `reject { |x| ... }`
  * `none? { |x| ... }`, `one? { |x| ... }`
  * `flat_map { |x| ... }`, `filter_map { |x| ... }`
  * `group_by { |x| ... }`, `partition { |x| ... }`, `tally`
  * `max_by { |x| ... }`, `min_by { |x| ... }`
  * `each_slice(n) { |slice| ... }`, `each_cons(n) { |slice| ... }`
  * `take_while { |x| ... }`, `drop_while { |x| ... }`

---

### 2.4 Hash

ハッシュ（連想配列）クラス。`Enumerable` を include しています。

#### 利用可能なメソッド
* `Hash.new`
* `hash[key]`, `hash[key] = val`, `hash.store(key, val)`
* `hash.fetch(key, default = ...)` / `hash.fetch(key) { |k| ... }`（`ruby-compat`）
* `hash.dig(*keys)` : ネストハッシュの安全な参照（`ruby-compat`）
* `hash.values_at(*keys)`（`ruby-compat`）
* `hash.clear`, `hash.dup`
* `hash.delete(key)` : キーを指定して削除
* `hash.keep_if { |k, v| ... }`（`ruby-compat`）
* `hash.empty?` : 空か判定
* `hash.key?(key)`, `hash.has_key?(key)`, `hash.member?(key)` : キーが存在するか判定（`key?` / `member?` は `ruby-compat`）
* `hash.value?(val)`, `hash.has_value?(val)` : 値が存在するか判定（`value?` は `ruby-compat`）
* `hash.key(val)` : 値からキーを逆引き
* `hash.keys`, `hash.values` : キー／値一覧の配列
* `hash.each { |k, v| ... }`, `hash.each_pair { |k, v| ... }`
* `hash.size`, `hash.length`, `hash.count`
* `hash.merge(other)`, `hash.merge!(other)`
* `hash.invert` : キーと値を反転（`ruby-compat`）
* `hash.transform_keys { |k| ... }`, `hash.transform_values { |v| ... }`（`ruby-compat`）
* `hash.to_h`, `hash.flatten`
* `hash.to_s`, `hash.inspect`

> [!NOTE]
> `hash.include?(k)` は未定義です。**`hash.key?(k)`** または **`hash.has_key?(k)`** を使用してください。

---

### 2.5 String

文字列クラス。`Comparable` を include しています（`ruby-compat`）。

#### 利用可能なメソッド
* **基本・部分取得・連結**
  * `String.new`
  * `str + other`, `str * n`, `str << other`
  * `str.concat(other)`, `str.prepend(other)`, `str.replace(other)`（`ruby-compat`）
  * `str[idx]`, `str[start, len]`, `str.slice(...)`, `str.slice!(...)`
  * `str.clear`, `str.dup`, `str.empty?`
  * `str.size`, `str.length`, `str.bytesize`
* **検索・置換・変換**
  * `str.index(sub)`, `str.include?(sub)`
  * `str.start_with?(prefix)`, `str.end_with?(suffix)`
  * `str.split(sep)`, `str.partition(sep)`, `str.lines`
  * `str.sub(pat, rep)`, `str.gsub(pat, rep)`（`ruby-compat`・文字列パターン対応）
  * `str.tr(from, to)`, `str.delete(chars)`, `str.squeeze(...)`, `str.count(chars)`（`ruby-compat`）
  * `str.reverse`, `str.chop`, `str.succ`（`ruby-compat`）
  * `str.chomp`, `str.chomp!`
  * `str.strip`, `str.strip!`, `str.lstrip`, `str.lstrip!`, `str.rstrip`, `str.rstrip!`
  * `str.upcase`, `str.upcase!`, `str.downcase`, `str.downcase!`
  * `str.capitalize`, `str.swapcase`, `str.casecmp(other)`, `str.casecmp?(other)`（`ruby-compat`）
  * `str.ljust(w, pad = " ")`, `str.rjust(w, pad = " ")`, `str.center(w, pad = " ")`（`ruby-compat`）
  * `str % args` : フォーマット展開（`ruby-compat`）
* **バイト・文字反復・数値変換**
  * `str.bytes`, `str.chars`, `str.each_byte`, `str.each_char`, `str.each_line`
  * `str.getbyte(idx)`, `str.setbyte(idx, byte)`, `str.ord`, `str.b`, `str.unpack(template)`
  * `str.to_i`, `str.to_f`, `str.hex`, `str.oct`, `str.to_sym`, `str.intern`
  * `str.to_s`, `str.inspect`

---

### 2.6 Integer

整数クラス。`Comparable` を include しています（`ruby-compat`）。

#### 利用可能なメソッド
* **算術・ビット演算**
  * `+`, `-`, `*`, `/`, `**`, `%`, `-@`
  * `&`, `|`, `^`, `~`, `<<`, `>>`, `[idx]` (ビット参照)
* **反復・判定・数学ユーティリティ**
  * `times { |i| ... }`
  * `upto(n) { |i| ... }`, `downto(n) { |i| ... }`, `step(limit, by = 1) { |i| ... }`（`ruby-compat`）
  * `even?`, `odd?`, `zero?`, `positive?`, `negative?`（`ruby-compat`）
  * `succ`, `pred`（`ruby-compat`）
  * `abs`, `clamp(min, max)`, `between?(min, max)`
  * `div(n)`, `fdiv(n)`, `modulo(n)`, `divmod(n)`, `pow(n)`（`ruby-compat`）
  * `gcd(n)`, `lcm(n)`, `digits(base = 10)`, `bit_length`, `coerce(n)`（`ruby-compat`）
  * `round`（`ruby-compat`）、`floor`, `ceil`（Usakame 補完）
  * `to_i`, `to_f`, `chr`, `to_s`, `inspect`

---

### 2.7 Float

浮動小数点数クラス。`Comparable` を include しています（`ruby-compat`）。v2.2.0 から `f -= 1`（Integer リテラルとの `-=`）も安全に動作します。

#### 利用可能なメソッド
* **算術演算**
  * `+`, `-`, `*`, `/`, `**`, `+@`, `-@`
  * `%`, `modulo(n)`, `divmod(n)`, `remainder(n)`（`ruby-compat`）
* **丸め・変換・判定**
  * `floor`, `ceil`, `round`, `truncate`（`ruby-compat`）
  * `to_i`, `to_f`, `abs`, `clamp(min, max)`, `between?(min, max)`
  * `zero?`, `positive?`, `negative?`, `step(...)`, `coerce(n)`（`ruby-compat`）
  * `finite?`, `infinite?`, `nan?`
  * `to_s`, `inspect`
* **定数**
  * `Float::INFINITY`, `Float::NAN`, `Float::EPSILON`

---

### 2.8 Comparable（`ruby-compat`）

`<=>` を定義したユーザー独自クラスに `include Comparable` することで比較演算子群を自動導出できるモジュールです。`Integer`, `Float`, `String` にも include されています。

* `<`, `<=`, `==`, `>`, `>=`
* `between?(min, max)`
* `clamp(min, max)`

---

### 2.9 Range

範囲クラス。`Enumerable` を include しています。

#### 利用可能なメソッド
* `(a..b).include?(val)`, `(a..b).cover?(val)`, `(a..b) === val`
* `(a..b).each { |x| ... }`, `(a..b).step(n = 1) { |x| ... }`（`step` は `ruby-compat`）
* `(a..b).begin`, `(a..b).end`, `(a..b).first`, `(a..b).last`, `(a..b).exclude_end?`, `(a..b).size`（`ruby-compat`）
* **Enumerable 経由:** `to_a`, `map`, `select`, `filter_map` など

---

### 2.10 Symbol

シンボルクラス。v2.2.0 からインターン化（同一シンボルは共有オブジェクト）されています。

#### 利用可能なメソッド
* `sym.to_s`, `sym.inspect`, `sym.to_proc`
* `sym.upcase`, `sym.downcase`, `sym.capitalize`, `sym.swapcase`, `sym.casecmp(other)`（`ruby-compat`）
* `sym.empty?`, `sym.length`, `sym.size`, `sym.succ`, `sym[idx]`, `sym <=> other`（`ruby-compat`）

> [!WARNING]
> 動的シンボル補間 `:"prefix_#{var}"` は mrubyedge の `OP_INTERN` 命令が未実装のため実行時にパニックします。`"prefix_#{var}".to_sym` を使用するか、あらかじめシンボルリテラルをハッシュテーブル等で管理してください。

---

### 2.11 Proc

手続きオブジェクト（`proc` / `lambda` / ブロック）。

* `Proc.new { ... }`
* `p.call(*args)`, `p === arg`（`ruby-compat`）
* `p.arity`, `p.to_proc`（`ruby-compat`）

---

### 2.12 TrueClass / FalseClass / NilClass

* `TrueClass`: `&`, `|`, `^`, `!`, `to_s`, `inspect`
* `FalseClass`: `&`, `|`, `^`, `!`, `to_s`, `inspect`
* `NilClass`: `nil?` (常に true), `!`, `to_s`, `inspect`

---

### 2.13 Math モジュール（`ruby-compat` + Usakame トップレベル委譲）

`mrubyedge` 公式 `ruby-compat` の `Math` モジュールが利用可能です。さらに Usakame では主要な数学関数をトップレベル（`Object`）および `include Math` にも委譲しているため、`Math.sin(x)` でも `sin(x)` でも直接呼び出しが可能です。

#### 定数
* `Math::PI` (約 3.141592653589793)
* `Math::E` (約 2.718281828459045)

#### 関数一覧
* **三角・双曲線関数:** `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)`, `atan2(y, x)`（以上はトップレベル呼び出しにも対応）、`Math.sinh(x)`, `Math.cosh(x)`, `Math.tanh(x)`
* **指数・対数・平方根:** `sqrt(x)`, `cbrt(x)`, `exp(x)`, `log(x, [base])`, `log2(x)`, `log10(x)`, `hypot(x, y)`（以上はトップレベル呼び出しにも対応）、`Math.pow(x, y)`, `Math.abs(x)`

---

### 2.14 Class & Module / Exception

* **Class / Module**
  * `Class.new`
  * `attr_reader(*syms)`, `attr_writer(*syms)`, `attr_accessor(*syms)` / `attr(*syms)`
  * `include(mod)`, `ancestors`, `name`, `inspect`
  * `method_defined?(name)`（v2.2.0 追加）
  * クラス継承比較 `<`, `<=`, `>`, `>=`, `<=>`（`ruby-compat`）
* **Exception**
  * `StandardError`, `RuntimeError`, `TypeError`, `ArgumentError`, `RangeError`, `IndexError`（v2.2.0 追加）, `ZeroDivisionError`, `NoMethodError`, `NameError`, `NotImplementedError`, `NoMatchingPatternError` など
  * `e.message`, `e.backtrace`, `e.to_s`, `e.inspect`

---

### 2.15 Usakame ゲームエンジン API

グラフィックス描画（`cls`, `spr`, `rect`, `line`, `blt`, `print_text` 等）、キー・マウス入力（`btn`, `mouse_x` 等）、タイルマップ（`map`, `mget`, `mset`, `mdel`）、サウンド（`sfx`, `music`）などのエンジン固有 API については、[docs/api.md](file:///c:/Users/ongaeshi/Code/usakame/docs/api.md) を参照してください。
