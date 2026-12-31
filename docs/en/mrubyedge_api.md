<!-- source-sha256: ba4d12838f98613110689e9c22166da80814e6d80a94d81a697abbae85af2669 -->
# mrubyedge & Usakame Ruby API Reference

This document provides the complete list of built-in Ruby classes and methods available in **mrubyedge v2.2.0 (with `ruby-compat` enabled)**—the script runtime powering the **Usakame** engine—together with Usakame's compatibility extensions, differences from CRuby (standard Ruby), and workarounds for unimplemented methods.

When AI agents or developers write or edit Ruby code (`game.rb` and scripts), **use only the methods documented in this reference**.

---

## 1. ⚠️ Critical: Common Unimplemented Methods (`NoMethodError`) & Alternatives

Usakame uses **mrubyedge v2.2.0 (`ruby-compat` enabled)**.
With `ruby-compat`, methods such as `Array#sample` / `shuffle` / `reverse` / `reverse!` / `delete` / `dig` / `take` / `drop` / `zip` / `rotate` / `insert`, `Hash#key?` / `member?` / `value?` / `fetch` / `dig` / `values_at` / `invert` / `keep_if` / `transform_keys` / `transform_values`, `String#gsub` / `sub` / `reverse` / `tr` / `ljust` / `rjust` / `center` / `%`, `Integer#upto` / `downto` / `even?` / `odd?` / `zero?` / `positive?` / `negative?` / `gcd` / `lcm`, `Float#floor` / `ceil` / `round` / `truncate`, `Enumerable#filter_map` / `flat_map` / `group_by` / `min_by` / `max_by` / `tally`, `Range#begin` / `end` / `cover?` / `step`, `Comparable`, `Math`, and `Object#instance_variables` / `instance_variable_get` / `instance_variable_set` / `send` / `tap` / `then` are officially available.

However, the following methods and syntax constructs remain unimplemented—use the recommended alternatives below:

| Unavailable in Usakame (CRuby) | Reason / Status | Recommended Alternative |
| :--- | :--- | :--- |
| `array.compact!` / `shuffle!` | Some bang (in-place) variants are not implemented | `array = array.compact` / `array = array.shuffle` |
| `hash.include?(k)` | Not implemented | Use **`hash.key?(k)`** or **`hash.has_key?(k)`** |
| `hash.select` / `reject` (Hash-returning variant) | Goes through `Enumerable`, returning an `Array` | Use a manual loop (`res = {}; hash.each { \|k, v\| res[k] = v if ... }`) or `keep_if` |
| `sleep(sec)` | Not implemented | Manage timing with frame counters or timer variables inside the game loop |
| `Time.now` | Not implemented | Measure elapsed time by counting frames (each `update` call) |
| `eval`, `require`, `load` | Not implemented | Write as a single-file script |
| `ENV` | Not provided for security and WASM compatibility | Use `arg(:key, default)` / `ARGS` for runtime arguments |
| `:"prefix_#{var}"` (dynamic symbol interpolation) | mrubyedge `OP_INTERN` instruction is unimplemented (panics at runtime) | Use `"prefix_#{var}".to_sym` or a Hash lookup table of symbol literals |
| `[[a, b]].each do \|x, y\|` | Array destructuring in block parameters is not supported | Accept a single parameter and index into it: `each do \|pair\| x = pair[0]; y = pair[1]` |
| Multi-line `attr_reader :a,\n :b` | May fail at runtime with `Class#attr_reader must be called with symbols` | Split onto separate single lines: `attr_reader :a, :b` |
| `f(x, k: v)` (implicit Hash to `def f(x, opts = {})`) | Keyword args are not passed to positional default `opts = {}` and become `nil` | Pass an explicit Hash literal: `f(x, { k: v })` |

---

## 2. API List by Class / Module

### 2.1 Object / Kernel

Core methods available on all objects and at the top level.

#### Available Methods
* **Output & Debugging**
  * `puts(*args)` : Prints to console with trailing newline
  * `print(*args)` : Prints without newline (`ruby-compat`)
  * `p(*args)` : Prints objects in `inspect` form
  * `debug(*args)` : Debug output
* **Comparison, Type Inspection & Freezing**
  * `==`, `!=`, `===`, `<=>`, `eql?`, `hash`
  * `nil?` : Checks if `nil`
  * `!` : Logical negation (truthy / falsy check)
  * `is_a?(klass)`, `kind_of?(klass)` : Type check
  * `class` : Returns the object's class
  * `respond_to?(sym)` : Checks if a method exists
  * `object_id`, `__id__` : Object ID
  * `freeze`, `frozen?` : Freezes / checks frozen state (`ruby-compat`)
* **Type Conversion & Stringification**
  * `to_s`, `inspect`
  * `Integer(val)`, `Float(val)`, `String(val)` : Strict type conversions (`ruby-compat`)
* **Control Flow, Procs & Pipelines**
  * `initialize`
  * `raise(msg)` : Raises an exception
  * `block_given?` : Checks whether a block was passed
  * `proc`, `lambda` : Creates a `Proc` object
  * `loop { ... }` : Infinite loop
  * `send(name, *args)`, `__send__(name, *args)`, `public_send(name, *args)` : Dynamic method invocation
  * `method_missing(sym, *args)` : Undefined method hook
  * `extend(mod)` : Includes a module into the singleton class
  * `tap { |x| ... }` : Yields `self` and returns `self` (`ruby-compat`)
  * `then { |x| ... }`, `yield_self { |x| ... }` : Yields `self` and returns the block result (`ruby-compat`)
  * `wasm?` : Returns whether running in a WASM environment
* **Reflection**
  * `instance_variables`, `instance_variable_get(name)`, `instance_variable_set(name, val)`, `instance_variable_defined?(name)` (`ruby-compat`)
  * `global_variables`, `global_variable_get(name)` (Usakame extension)
* **Formatting (`ruby-compat`)**
  * `sprintf(fmt, *args)` / `format(fmt, *args)` : Formatted string creation (`%d`, `%f`, `%s`, `%02d`, etc.)
* **Random Numbers (Usakame extension, supports `--seed` deterministic replay)**
  * `rand()` : Random `Float` in `0.0 <= x < 1.0`
  * `rand(max)` : Random `Integer` in `0 <= x < max`
  * `rand(range)` : Random integer within `range.begin <= x <= range.end` (e.g., `rand(1..6)`)
  * `srand(seed = nil)` : Sets the PRNG seed

---

### 2.2 Array

Array class. Includes `Enumerable`.

#### Available Methods
* **Construction & Element Operations**
  * `Array.new`
  * `arr + other` : Concatenation
  * `arr << item`, `arr.push(item)` : Append to end
  * `arr.concat(other)` : Destructive concatenation (`ruby-compat`)
  * `arr[index]`, `arr.at(index)` : Index access (supports negative indices)
  * `arr[start, len]`, `arr[start..end]`, `arr[start...end]`, `arr.slice(...)` : Subarray slicing (Usakame compatibility extension)
  * `arr[index] = val` : Element assignment
  * `arr.dig(*indices)` : Safe nested array/hash lookup (`ruby-compat`)
  * `arr.values_at(*indices)` : Retrieve elements at multiple indices (`ruby-compat`)
  * `arr.first`, `arr.last` : First / last element
  * `arr.take(n)`, `arr.drop(n)` : Take / drop first `n` elements (`ruby-compat`)
  * `arr.pop` : Remove and return last element
  * `arr.shift` : Remove and return first element
  * `arr.unshift(item)` : Prepend element
  * `arr.insert(idx, *items)` : Insert at index (`ruby-compat`)
  * `arr.fill(val, ...)` : Fill elements (`ruby-compat`)
  * `arr.delete(item)` : Delete matching elements (`ruby-compat`)
  * `arr.delete_at(index)` : Delete element at index
  * `arr.clear` : Remove all elements
* **Iteration & Search**
  * `arr.each { |item| ... }`
  * `arr.reverse_each { |item| ... }` (`ruby-compat`)
  * `arr.each_with_object(obj) { |item, obj| ... }` (`ruby-compat`)
  * `arr.empty?` : Checks if empty
  * `arr.size`, `arr.length` : Number of elements
  * `arr.include?(item)` : Checks element membership
  * `arr.index(item)` / `arr.index { |x| ... }`, `arr.find_index(...)` : First matching index (`ruby-compat`)
  * `arr.rindex(item)` / `arr.rindex { |x| ... }` : Last matching index (`ruby-compat`)
* **Ordering, Randomization & Conversion**
  * `arr.reverse`, `arr.reverse!` : Reversed copy / in-place reverse (`ruby-compat`)
  * `arr.rotate(n = 1)` : Rotate elements (`ruby-compat`)
  * `arr.shuffle` : Returns shuffled copy (`ruby-compat`, linked to `srand`)
  * `arr.sample`, `arr.sample(n)` : Random sampling (`ruby-compat`, linked to `srand`)
  * `arr.zip(*others)`, `arr.product(*others)` : Zip / Cartesian product (`ruby-compat`)
  * `arr <=> other` : Lexicographical comparison (`ruby-compat`)
  * `arr & other` : Intersection; `arr | other` : Union
  * `arr.dup` : Shallow copy
  * `arr.to_s`, `arr.inspect`
  * `arr.join(sep = "")` : Join into string
  * `arr.flatten`, `arr.flatten!` : Flatten nested arrays
  * `arr.pack(template)` : Binary packing
* **In-Place Transformation & Sorting**
  * `arr.map! { |x| ... }`
  * `arr.select! { |x| ... }`
  * `arr.reject! { |x| ... }` (non-destructive `arr.reject { |x| ... }` is also available)
  * `arr.sort!`, `arr.sort_by! { |x| ... }`
  * `arr.uniq!`
* **Methods via `Enumerable`**
  * All methods listed in Section 2.3

---

### 2.3 Enumerable

Collection module included in `Array`, `Hash`, and `Range`.

#### Available Methods
* **Core (prelude)**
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
* **`ruby-compat` Additional Methods**
  * `filter { |x| ... }`, `reject { |x| ... }`
  * `none? { |x| ... }`, `one? { |x| ... }`
  * `flat_map { |x| ... }`, `filter_map { |x| ... }`
  * `group_by { |x| ... }`, `partition { |x| ... }`, `tally`
  * `max_by { |x| ... }`, `min_by { |x| ... }`
  * `each_slice(n) { |slice| ... }`, `each_cons(n) { |slice| ... }`
  * `take_while { |x| ... }`, `drop_while { |x| ... }`

---

### 2.4 Hash

Associative array (Hash) class. Includes `Enumerable`.

#### Available Methods
* `Hash.new`
* `hash[key]`, `hash[key] = val`, `hash.store(key, val)`
* `hash.fetch(key, default = ...)` / `hash.fetch(key) { |k| ... }` (`ruby-compat`)
* `hash.dig(*keys)` : Safe nested hash lookup (`ruby-compat`)
* `hash.values_at(*keys)` (`ruby-compat`)
* `hash.clear`, `hash.dup`
* `hash.delete(key)` : Delete entry by key
* `hash.keep_if { |k, v| ... }` (`ruby-compat`)
* `hash.empty?` : Checks if empty
* `hash.key?(key)`, `hash.has_key?(key)`, `hash.member?(key)` : Checks if key exists (`key?` / `member?` via `ruby-compat`)
* `hash.value?(val)`, `hash.has_value?(val)` : Checks if value exists (`value?` via `ruby-compat`)
* `hash.key(val)` : Reverse lookup key from value
* `hash.keys`, `hash.values` : Array of keys / values
* `hash.each { |k, v| ... }`, `hash.each_pair { |k, v| ... }`
* `hash.size`, `hash.length`, `hash.count`
* `hash.merge(other)`, `hash.merge!(other)`
* `hash.invert` : Swap keys and values (`ruby-compat`)
* `hash.transform_keys { |k| ... }`, `hash.transform_values { |v| ... }` (`ruby-compat`)
* `hash.to_h`, `hash.flatten`
* `hash.to_s`, `hash.inspect`

> [!NOTE]
> `hash.include?(k)` is undefined. Use **`hash.key?(k)`** or **`hash.has_key?(k)`** instead.

---

### 2.5 String

String class. Includes `Comparable` (`ruby-compat`).

#### Available Methods
* **Basics, Slicing & Concatenation**
  * `String.new`
  * `str + other`, `str * n`, `str << other`
  * `str.concat(other)`, `str.prepend(other)`, `str.replace(other)` (`ruby-compat`)
  * `str[idx]`, `str[start, len]`, `str.slice(...)`, `str.slice!(...)`
  * `str.clear`, `str.dup`, `str.empty?`
  * `str.size`, `str.length`, `str.bytesize`
* **Search, Replacement & Transformation**
  * `str.index(sub)`, `str.include?(sub)`
  * `str.start_with?(prefix)`, `str.end_with?(suffix)`
  * `str.split(sep)`, `str.partition(sep)`, `str.lines`
  * `str.sub(pat, rep)`, `str.gsub(pat, rep)` (`ruby-compat`, string patterns)
  * `str.tr(from, to)`, `str.delete(chars)`, `str.squeeze(...)`, `str.count(chars)` (`ruby-compat`)
  * `str.reverse`, `str.chop`, `str.succ` (`ruby-compat`)
  * `str.chomp`, `str.chomp!`
  * `str.strip`, `str.strip!`, `str.lstrip`, `str.lstrip!`, `str.rstrip`, `str.rstrip!`
  * `str.upcase`, `str.upcase!`, `str.downcase`, `str.downcase!`
  * `str.capitalize`, `str.swapcase`, `str.casecmp(other)`, `str.casecmp?(other)` (`ruby-compat`)
  * `str.ljust(w, pad = " ")`, `str.rjust(w, pad = " ")`, `str.center(w, pad = " ")` (`ruby-compat`)
  * `str % args` : Format interpolation (`ruby-compat`)
* **Byte/Char Iteration & Numeric Conversion**
  * `str.bytes`, `str.chars`, `str.each_byte`, `str.each_char`, `str.each_line`
  * `str.getbyte(idx)`, `str.setbyte(idx, byte)`, `str.ord`, `str.b`, `str.unpack(template)`
  * `str.to_i`, `str.to_f`, `str.hex`, `str.oct`, `str.to_sym`, `str.intern`
  * `str.to_s`, `str.inspect`

---

### 2.6 Integer

Integer class. Includes `Comparable` (`ruby-compat`).

#### Available Methods
* **Arithmetic & Bitwise Operations**
  * `+`, `-`, `*`, `/`, `**`, `%`, `-@`
  * `&`, `|`, `^`, `~`, `<<`, `>>`, `[idx]` (bit lookup)
* **Iteration, Predicates & Math Utilities**
  * `times { |i| ... }`
  * `upto(n) { |i| ... }`, `downto(n) { |i| ... }`, `step(limit, by = 1) { |i| ... }` (`ruby-compat`)
  * `even?`, `odd?`, `zero?`, `positive?`, `negative?` (`ruby-compat`)
  * `succ`, `pred` (`ruby-compat`)
  * `abs`, `clamp(min, max)`, `between?(min, max)`
  * `div(n)`, `fdiv(n)`, `modulo(n)`, `divmod(n)`, `pow(n)` (`ruby-compat`)
  * `gcd(n)`, `lcm(n)`, `digits(base = 10)`, `bit_length`, `coerce(n)` (`ruby-compat`)
  * `round` (`ruby-compat`), `floor`, `ceil` (Usakame compatibility extension)
  * `to_i`, `to_f`, `chr`, `to_s`, `inspect`

---

### 2.7 Float

Floating-point class. Includes `Comparable` (`ruby-compat`). Starting from v2.2.0, `f -= 1` (`-=` with an `Integer` literal) works safely.

#### Available Methods
* **Arithmetic Operations**
  * `+`, `-`, `*`, `/`, `**`, `+@`, `-@`
  * `%`, `modulo(n)`, `divmod(n)`, `remainder(n)` (`ruby-compat`)
* **Rounding, Conversion & Predicates**
  * `floor`, `ceil`, `round`, `truncate` (`ruby-compat`)
  * `to_i`, `to_f`, `abs`, `clamp(min, max)`, `between?(min, max)`
  * `zero?`, `positive?`, `negative?`, `step(...)`, `coerce(n)` (`ruby-compat`)
  * `finite?`, `infinite?`, `nan?`
  * `to_s`, `inspect`
* **Constants**
  * `Float::INFINITY`, `Float::NAN`, `Float::EPSILON`

---

### 2.8 Comparable (`ruby-compat`)

Mix in `include Comparable` to any user-defined class that defines `<=>` to automatically derive comparison operators. Also included in `Integer`, `Float`, and `String`.

* `<`, `<=`, `==`, `>`, `>=`
* `between?(min, max)`
* `clamp(min, max)`

---

### 2.9 Range

Range class. Includes `Enumerable`.

#### Available Methods
* `(a..b).include?(val)`, `(a..b).cover?(val)`, `(a..b) === val`
* `(a..b).each { |x| ... }`, `(a..b).step(n = 1) { |x| ... }` (`step` via `ruby-compat`)
* `(a..b).begin`, `(a..b).end`, `(a..b).first`, `(a..b).last`, `(a..b).exclude_end?`, `(a..b).size` (`ruby-compat`)
* **Via `Enumerable`:** `to_a`, `map`, `select`, `filter_map`, etc.

---

### 2.10 Symbol

Symbol class. Interned (identical symbols share the same object) since v2.2.0.

#### Available Methods
* `sym.to_s`, `sym.inspect`, `sym.to_proc`
* `sym.upcase`, `sym.downcase`, `sym.capitalize`, `sym.swapcase`, `sym.casecmp(other)` (`ruby-compat`)
* `sym.empty?`, `sym.length`, `sym.size`, `sym.succ`, `sym[idx]`, `sym <=> other` (`ruby-compat`)

> [!WARNING]
> Dynamic symbol interpolation `:"prefix_#{var}"` panics at runtime because mrubyedge's `OP_INTERN` instruction is not implemented. Use `"prefix_#{var}".to_sym` or manage symbol literals in a Hash table instead.

---

### 2.11 Proc

Procedure object (`proc` / `lambda` / block).

* `Proc.new { ... }`
* `p.call(*args)`, `p === arg` (`ruby-compat`)
* `p.arity`, `p.to_proc` (`ruby-compat`)

---

### 2.12 TrueClass / FalseClass / NilClass

* `TrueClass`: `&`, `|`, `^`, `!`, `to_s`, `inspect`
* `FalseClass`: `&`, `|`, `^`, `!`, `to_s`, `inspect`
* `NilClass`: `nil?` (always `true`), `!`, `to_s`, `inspect`

---

### 2.13 Math Module (`ruby-compat` + Usakame Top-Level Delegation)

The official `ruby-compat` `Math` module is available. Usakame also delegates key math functions to the top level (`Object`) and `include Math`, so both `Math.sin(x)` and `sin(x)` can be called directly.

#### Constants
* `Math::PI` (approx. `3.141592653589793`)
* `Math::E` (approx. `2.718281828459045`)

#### Functions
* **Trigonometric & Hyperbolic:** `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)`, `atan2(y, x)` (all callable at top level), `Math.sinh(x)`, `Math.cosh(x)`, `Math.tanh(x)`
* **Exponential, Logarithmic & Roots:** `sqrt(x)`, `cbrt(x)`, `exp(x)`, `log(x, [base])`, `log2(x)`, `log10(x)`, `hypot(x, y)` (all callable at top level), `Math.pow(x, y)`, `Math.abs(x)`

---

### 2.14 Class & Module / Exception

* **Class / Module**
  * `Class.new`
  * `attr_reader(*syms)`, `attr_writer(*syms)`, `attr_accessor(*syms)` / `attr(*syms)`
  * `include(mod)`, `ancestors`, `name`, `inspect`
  * `method_defined?(name)` (added in v2.2.0)
  * Class inheritance comparisons `<`, `<=`, `>`, `>=`, `<=>` (`ruby-compat`)
* **Exception**
  * `StandardError`, `RuntimeError`, `TypeError`, `ArgumentError`, `RangeError`, `IndexError` (added in v2.2.0), `ZeroDivisionError`, `NoMethodError`, `NameError`, `NotImplementedError`, `NoMatchingPatternError`, etc.
  * `e.message`, `e.backtrace`, `e.to_s`, `e.inspect`

---

### 2.15 Usakame Game Engine API

For engine-specific APIs—graphics drawing (`cls`, `spr`, `rect`, `line`, `blt`, `print_text`, etc.), keyboard/mouse/gamepad input (`btn`, `mouse_x`, etc.), tilemaps (`map`, `mget`, `mset`, `mdel`), and sound (`sfx`, `music`)—see [docs/en/api.md](api.md).
