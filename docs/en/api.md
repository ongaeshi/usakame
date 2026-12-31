<!-- source-sha256: 092e571f427c83e2b73920f0944360f00dbb4b1788842d1943ee725c2c488ca6 -->
# Usakame Engine API, Graphics & Sound Specification

This document describes the complete API list, graphics rendering specification, and sound features of the **Usakame** game engine.

---

### 1. Core Engine Specifications

| Item | Specification |
| :--- | :--- |
| **Virtual Screen Resolution** | Default `256 × 256` pixels (configurable via `config(width:, height:)`) |
| **Initial Window Size** | Default `512 × 512` pixels (configurable via `config(scale:)`, resizable with aspect-ratio preservation) |
| **Color Palette** | Standard 16-color palette (PICO-8 compatible) + custom palettes (`@PALETTE` / `pal_bank`) + full-color RGBA / 15-bit RGB555 (for PNG, emoji, and `@BG` backgrounds) |
| **Sprite Size** | Base `16 × 16` pixels (variable sizes such as `8x8`–`48x48`, `@PALETTE` custom palettes, `config(sprite_scale:)`, 1,400 built-in pixel emoji, text patterns, and Base64 PNG) |
| **Built-in Fonts** | 8px Misaki Gothic (default) / 16px Shinonome Gothic (selectable via `config(text_size: 16)` or the 5th argument of `print_text`) + Twemoji emoji |
| **Frame Rate** | Approx. 60 FPS |
| **Scripting Language** | Ruby (bytecode execution via mrubyedge / mruby-compiler2) |

---

## 2. Current API Reference

All engine APIs are defined at the Ruby top level (methods on `Object`) and can be called directly from anywhere.

### 2.1 Lifecycle Callbacks & Scene Management (`run` / `scene`)

In addition to simple top-level loop functions, Usakame provides a clean, object-oriented (duck-typed) **scene management API (`run` / `scene`)**.

#### ① Class-Based Scenes (Recommended)

Pass any Ruby object implementing `update` and `draw` to `run(scene_obj)` (or its alias `scene(scene_obj)`) to structure your game loop in an object-oriented style.

* **Duck Typing**:
  * Scene objects do not need to inherit from any base class. If they define `update` and/or `draw`, the engine invokes them automatically every frame.
  * Defining only `update` or only `draw` is valid—only the defined method(s) will be called.
* **Deferred Switching (Safe Frame-Boundary Transitions)**:
  * Calling `run(new_scene)` does not swap scenes mid-frame; it transitions safely at the start of the next frame (right before `update`).
* **Automatic Draw-State Reset (`reset_state: true`)**:
  * By default (`reset_state: true`), transitioning scenes resets engine draw state (`camera()`, `clip()`, `pal()`).
  * To preserve the previous scene's draw state (such as camera offset or palette swaps), pass `run(new_scene, reset_state: false)`.
* **Active Scene Reference (`current_scene`)**:
  * Calling `current_scene` returns the currently active scene object (or `nil` if no scene is set / running in top-level mode). Handy for verification hooks and shared helpers.

```ruby
class TitleScene
  def update
    if btnp(1) # Start game with Z key (Button 1)
      run GameScene.new
    end
  end

  def draw
    cls(1)
    print_text("TITLE SCREEN", 88, 100, 7)
    print_text("PRESS Z TO START", 76, 130, 10)
  end
end

class GameScene
  def initialize
    @x = 120
    @y = 120
  end

  def update
    @x -= 1 if btn(:left)
    @x += 1 if btn(:right)
    @y -= 1 if btn(:up)
    @y += 1 if btn(:down)

    if btnp(2) # Open pause screen with X key (Button 2)
      run PauseScene.new(self)
    end
  end

  def draw
    cls(3)
    rectfill(@x, @y, 16, 16, 11)
    print_text("GAME SCENE - PRESS X TO PAUSE", 36, 16, 7)
  end
end

# Pause screen (wrapper scene pattern: keeps the previous scene, draws it underneath, and restores it on resume)
class PauseScene
  def initialize(prev_scene)
    @prev_scene = prev_scene
  end

  def update
    if btnp(2) # Press X again to return to GameScene
      run @prev_scene, reset_state: false
    end
  end

  def draw
    @prev_scene.draw # Render the paused game screen underneath
    rectfill(64, 80, 128, 64, 0)
    rect(64, 80, 128, 64, 7)
    print_text("PAUSED", 110, 96, 10)
    print_text("PRESS X TO RESUME", 78, 120, 7)
  end
end

# Start the initial scene
run TitleScene.new
```

#### ② Top-Level Functions (Legacy / Backward Compatible)

If `run` (or `scene`) has not been called by the end of initial script evaluation, the engine automatically calls top-level `update` and `draw` methods every frame.

```ruby
def update
  # Per-frame logic update
end

def draw
  # Per-frame rendering
end
```

### 2.2 Drawing API

> **⚠️ Argument Passing (Positional Arguments Only — No Keyword Arguments)**
>
> Drawing APIs (`pset`, `line`, `polyline`, `rect`, `rectfill`, `circ`, `circfill`, `oval`, `ovalfill`, `tri`, `trifill`, `quad`, `quadfill`, `poly`, `polyfill`, `spr`, `spr_ext`, `spr_clip`, `blt`, `print_text`, etc.) are called at high frequency every frame, so **they do not accept keyword arguments** in order to avoid per-call Hash allocation and GC overhead (only select APIs such as `bg()` and `run()` accept keyword arguments).
> Always pass optional arguments such as `width`, `alpha`, and `size` as **positional arguments** in the exact order shown below.
>
> ```ruby
> # ❌ Keyword arguments are ignored and defaults (1px, opaque, etc.) are used
> line(x0, y0, x1, y1, col, width: 6, alpha: 0.42)
>
> # ⭕ Pass positional arguments
> line(x0, y0, x1, y1, col, 6, 0.42)
> rect(x, y, w, h, col, 2, 0.8)
> print_text("HP", 4, 4, 7, 8, 0.8)
> ```

| Method | Arguments & Defaults | Return Value | Description |
| :--- | :--- | :--- | :--- |
| **`cls`** | `(col = 0, alpha = 1.0)` | `nil` | Clears the entire virtual screen or active surface (or the active `clip` region) with palette color `col` and opacity `alpha`. Passing `cls(nil)` or `alpha = 0.0` clears to full transparency `(0, 0, 0, 0)` (ideal for initializing lightmaps or destructible terrain inside `render_to`). |
| **`camera`** | `(x = 0, y = 0)` | `nil` | Sets the camera offset to `(x, y)`, subtracting `(x, y)` from all subsequent draw coordinates. Calling `camera()` with no arguments resets to `(0, 0)`. |
| **`clip`** | `(x = nil, y = nil, w = nil, h = nil)` | `nil` | Restricts rendering to the screen-space rectangle `(x, y, w, h)`. Calling `clip()` with no arguments disables clipping. |
| **`blend`** | `(mode = :normal)` | `nil` | Sets the blend mode for subsequent drawing: `:normal` (default), `:add` (additive: light, fire, sparks), `:mul` / `:multiply` (multiplicative: shadows, darkness, ambient light), or `:erase` (cutout/eraser: `Dst * (1 - SrcAlpha)` on `:gpu` surfaces; erases pixels where `alpha >= 0.5` on `:pixel` surfaces). Passing no argument or `nil` resets to `:normal`. |
| **`pal`** | `(c0 = nil, c1 = nil)` | `nil` | Remaps palette color `c0` to `c1` for subsequent shapes, text, and sprites. Also supports bulk mapping via a 16-element array `pal([c0, c1, ...])`, or dynamic RGB overrides via `pal(c0, "#RRGGBB")` / `pal(c0, r, g, b)`. Calling `pal()` with no arguments resets all palette swaps, `palt`, and dynamic RGB overrides. |
| **`pal_bank`** | `(id = 0)` | `nil` | Switches the active palette bank for shapes and text to `id` (using the RGB table defined by `@PALETTE <id>`). Calling `pal_bank()` or `pal_bank(0)` restores the standard PICO-8 16-color palette. Calling `spr_bank(id)` also automatically activates `@PALETTE id` if defined. |
| **`spr_bank`** | `(id = 0)` | `nil` | Switches the sprite bank used by `spr` / `spr_ext` / `spr_clip` to `id` (default `0`). If `@PALETTE <id>` with the same number is defined, the active palette bank switches automatically as well. |
| **`map_bank`** | `(id = 0)` | `nil` | Switches the sprite bank referenced for tile IDs when drawing with `map` to `id` (default `0`). |
| **`palt`** | `(col = nil, t = true)` | `nil` | Configures whether palette color `col` is treated as transparent (`t = true`) or opaque (`t = false`) when drawing sprites. Calling `palt()` with no arguments resets transparency (pixels defined as `.` are always transparent). |
| **`pset`** | `(x = 0, y = 0, col = 7, alpha = 1.0)` | `nil` | Draws a `1 × 1` pixel at `(x, y)` in color `col` with opacity `alpha` (`0.0`–`1.0`). |
| **`line`** | `(x0 = 0, y0 = 0, x1 = 0, y1 = 0, col = 7, width = 1, alpha = 1.0)` | `nil` | Draws a line from `(x0, y0)` to `(x1, y1)` in color `col`. `width <= 1` draws a `1px` Bresenham line; `width >= 2` draws a rounded-cap capsule stroke without overlapping pixels. `alpha` (`0.0`–`1.0`) sets opacity. |
| **`polyline`** | `(points, col = 7, width = 1, alpha = 1.0)` | `nil` | Draws connected line segments through `points` (`[[x0, y0], [x1, y1], ...]` or flat `[x0, y0, x1, y1, ...]`) with thickness `width` and color `col` without overlapping pixels. |
| **`rect`** | `(x = 0, y = 0, w = 16, h = 16, col = 7, width = 1, alpha = 1.0)` | `nil` | Draws an outlined rectangle at top-left `(x, y)` with width `w`, height `h`, inner-aligned stroke `width` (sharp corners, no overdraw), color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`rectfill`** | `(x = 0, y = 0, w = 16, h = 16, col = 7, alpha = 1.0)` | `nil` | Draws a filled rectangle at top-left `(x, y)` with width `w`, height `h`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`circ`** / **`circle`** | `(x = 0, y = 0, r = 4, col = 7, alpha = 1.0)` | `nil` | Draws a `1px` pixel-symmetric circle outline centered at `(x, y)` with radius `r`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`circfill`** / **`circlefill`** | `(x = 0, y = 0, r = 4, col = 7, alpha = 1.0)` | `nil` | Draws a filled circle centered at `(x, y)` with radius `r`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`oval`** / **`ellipse`** | `(x = 0, y = 0, rx = 6, ry = 4, col = 7, alpha = 1.0)` | `nil` | Draws a `1px` pixel-symmetric ellipse outline centered at `(x, y)` with horizontal radius `rx`, vertical radius `ry`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`ovalfill`** / **`ellipsefill`** | `(x = 0, y = 0, rx = 6, ry = 4, col = 7, alpha = 1.0)` | `nil` | Draws a filled ellipse centered at `(x, y)` with horizontal radius `rx`, vertical radius `ry`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`tri`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 4, y2 = 8, col = 7, width = 1, alpha = 1.0)` | `nil` | Draws an outlined triangle connecting `(x0, y0)`, `(x1, y1)`, `(x2, y2)` with thickness `width`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`trifill`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 4, y2 = 8, col = 7, alpha = 1.0)` | `nil` | Draws a filled triangle bounded by `(x0, y0)`, `(x1, y1)`, `(x2, y2)` in color `col` with opacity `alpha` (`0.0`–`1.0`). |
| **`quad`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 8, y2 = 8, x3 = 0, y3 = 8, col = 7, width = 1, alpha = 1.0)` | `nil` | Draws an outlined quadrilateral connecting 4 vertices with thickness `width`, color `col`, and opacity `alpha` (`0.0`–`1.0`). |
| **`quadfill`** | `(x0 = 0, y0 = 0, x1 = 8, y1 = 0, x2 = 8, y2 = 8, x3 = 0, y3 = 8, col = 7, alpha = 1.0)` | `nil` | Draws a filled quadrilateral (supports both convex and concave quads with no seams or overdraw) in color `col` with opacity `alpha` (`0.0`–`1.0`). |
| **`poly`** / **`polygon`** | `(points, col = 7, width = 1, alpha = 1.0)` | `nil` | Draws a closed polygon outline through `points` (`[[x0, y0], ...]` or `[x0, y0, ...]`) with thickness `width` and color `col`. |
| **`polyfill`** / **`polygonfill`** | `(points, col = 7, alpha = 1.0)` | `nil` | Draws a filled polygon (supports convex and concave shapes without overdraw) bounded by `points` (`[[x0, y0], ...]` or `[x0, y0, ...]`) in color `col`. |
| **`spr_id`** | `(name, frame = 0, loop = true)` | `Integer` | Resolves the assigned slot ID from a sprite name (`Symbol`, `String`, or integer ID) and animation `frame` (integer or float). When `loop = true` (default), frames wrap around; when `loop = false`, frames clamp at the final frame. |
| **`spr`** | `(id, x = 0, y = 0, flip_x = false, pal = nil, rotate = 0.0, scale = 1.0, alpha = 1.0)` | `nil` | Draws sprite `id` (integer, return value of `spr_id`, `Symbol` name, or emoji/sprite-name `String`) at `(x, y)`. Supports horizontal flip (`flip_x`), temporary palette swap (`pal` integer or `nil`), rotation in degrees (`rotate`), scaling (`scale`), and opacity (`alpha`, `0.0`–`1.0`). Use `spr_ex` if vertical flip (`flip_y`) is needed. |
| **`spr_ext`** / **`spr_ex`** / **`spr_rot`** | `(id, x = 0, y = 0, rot = 0, scale_x = 1.0, scale_y = nil, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)` | `nil` | Draws a sprite with rotation, scaling, horizontal/vertical flipping, palette swap, and opacity. Omitting `scale_y` (`nil`) scales uniformly; passing both enables independent squash-and-stretch scaling. Rotation and scaling pivot around the sprite center. |
| **`spr_clip`** | `(id, x, y, u, v, w, h, flip_x = false, flip_y = false, pal = nil, alpha = 1.0)` | `nil` | Treats the top-left of sprite `id` (integer, `Symbol`, or `String`) as `(0, 0)`, clips a `w × h` rectangle starting at local `(u, v)`, and draws it at `(x, y)` with opacity `alpha` (`0.0`–`1.0`). |
| **`blt`** | `(x = 0, y = 0, bank = 0, u = 0, v = 0, w = 16, h = 16, rotate = 0, scale = 1.0, pal = nil, alpha = 1.0)` | `nil` | Blits rectangle `(u, v, w, h)` from sprite bank `bank` to screen coordinates `(x, y)`. The 3rd argument `bank` also accepts a sprite name `Symbol` (e.g., `:hero`) for local cropping from that sprite's top-left origin. Negative `w` or `h` flips the image. Supports temporary palette swap (`pal`) and opacity (`alpha`, `0.0`–`1.0`). |
| **`map`** | `([layer,] cel_x = 0, cel_y = 0, sx = 0, sy = 0, cel_w = map.width, cel_h = map.height, bank = nil)` | `nil` | Draws a `cel_w × cel_h` tile region starting at cell `(cel_x, cel_y)` onto world/screen coordinates `(sx, sy)` (`1 cell = 16 × 16`px; empty cells are skipped; tile ID `0` is drawn as a valid tile). Passing a map name (`Symbol` or `String`, e.g., `map(:bg_layer)`) as the first argument draws that layer directly without switching the current map (undefined map names raise `ArgumentError`). Off-screen cells are pre-culled. |
| **`map_use`** / **`use_map`** | `(name = :default)` | `nil` | Switches the current map operated on by `mget` / `mset` / `mdel` / `mclear` / `map` (`Symbol` or `String`; `nil` selects `:default`). Undefined map names raise `ArgumentError` (`:default` can always be selected as an empty map even without `@MAP`). |
| **`map_reset`** | `(name = nil)` | `nil` | Restores cells modified at runtime via `mset` / `mdel` back to the initial `@MAP` definition. `name = nil` (default) resets the current map, `:all` resets all maps, or a specific map name resets only that map (undefined map names raise `ArgumentError`). |
| **`map_size`** | `(name = nil)` | `[width, height]` | Returns `[width, height]` in cells for the specified map (`nil` for the current map; `[0, 0]` for empty maps; undefined map names raise `ArgumentError`). |
| **`mget`** | `(cel_x = 0, cel_y = 0)` | `Integer` / `nil` | Returns the tile number (sprite ID) at cell `(cel_x, cel_y)` on the current map. Empty or cleared cells return **`nil`** (e.g., check `if mget(x, y) == spr_id(:wall)`). |
| **`mset`** | `(cel_x = 0, cel_y = 0, val = nil)` | `nil` | Sets the tile at `(cel_x, cel_y)` on the current map. `val` accepts an integer ID, a sprite name `Symbol` (e.g., `:wall`), or a single-character alias (e.g., `"#"`). Passing `nil` (or omitting the 3rd argument) clears the cell. |
| **`mdel`** / **`mclear`** | `(cel_x = 0, cel_y = 0)` | `nil` | Clears the tile at `(cel_x, cel_y)` on the current map (equivalent to `mset(cel_x, cel_y, nil)`). |
| **`mfind`** | `(tile_or_sym, name = nil)` | `Array` | Searches the specified map (`nil` for current map) for all cells matching the integer tile ID, sprite name `Symbol` (`:wall`, `:spawn`, etc.), or 1-character alias, returning coordinates `[[x, y], ...]` sorted by `y` ascending then `x` ascending. |
| **`map_objects`** / **`objects`** | `(filter_type = nil, name = nil)` | `Array` | Returns an array of `@OBJECTS` associated with the specified map (`nil` for current map). Each element is a Hash `{type: :enemy, x: 64, y: 80, ...}` whose `:type` value is a **`Symbol`**. Pass `filter_type` (`Symbol` or `String`, `nil` for all) to filter by type. |
| **`print_text`** | `(text = "", x = 0, y = 0, col = 7, size = nil, alpha = 1.0, align = :left, outline = nil, shadow = nil)` | `nil` | Renders crisp 1-bit pixel-art text at `(x, y)` in color `col` (ASCII: `6×8`px, full-width Japanese/Kanji: Misaki `8×8`px, half-width Kana: `4×8`px). When `size` is omitted (`nil`), defaults to `8`px regardless of resolution (change globally via `config(text_size: 16)`). Positional options: `size` (`8` or `16`), `alpha` (`0.0`–`1.0`, `nil` = `1.0`), `align` (`:left` / `:center` / `:right`, per-line on multiline strings), `outline` (4-neighbor outline palette index, `nil` = off), `shadow` (bottom-right `(+1, +1)` drop-shadow palette index, `nil` = off). |
| **`text_width`** | `(text = "", size = nil)` | `Integer` | Returns the rendered width of `text` in pixels (supports mixed ASCII, full-width Japanese, half-width Kana, emoji, and multiline `\n` returning max line width; follows `config(text_size: ...)` when `size` is omitted). |
| **`text_height`** | `(text = "", size = nil)` | `Integer` | Returns the rendered height of `text` in pixels (`lines × 8` or `lines × 16`; `0` for an empty string). |

### 2.3 Input API

| Method | Arguments & Defaults | Return Value | Description |
| :--- | :--- | :--- | :--- |
| **`btn`** | `(id, player = 0)` | `true` / `false` | Returns whether button `id` (directional `:left`/`:right`/`:up`/`:down`, action `1`/`2`, mouse `:mouse_l`/`:mouse_r`/`:mouse_m`, or raw key `:key_a`, etc.) is currently held. Passing no argument, an undefined symbol, or an integer other than `1`/`2` raises `ArgumentError`. The 2nd argument `player` (`0`–`3`, default `0`) selects the player: with 2+ gamepads, `0` maps to 1P keyboard + Pad 1, `1` maps to 2P keyboard (`I/J/K/L` + `U/O`) + Pad 2, and `2`–`3` map to Pads 3–4. When **exactly 1 gamepad** is connected and `player >= 1` is queried, whichever input source (1P keyboard Arrows + `Z`/`X` or Pad 1) is pressed first is automatically assigned to `player 0` and the other to `player 1`. |
| **`btnp`** | `(id, player = 0)` | `true` / `false` | Returns `true` only on the single frame when button `id` (for `player`) transitions from released to pressed (rising edge). Ideal for scene transitions, menu selection, and preventing pause-toggle chatter. |
| **`gamepad_count`** | `()` | `Integer` | Returns the number of currently connected physical gamepads (`0`–`4`). |
| **`mouse_x`** | `()` | `Integer` | Returns the current mouse X coordinate in virtual screen space. |
| **`mouse_y`** | `()` | `Integer` | Returns the current mouse Y coordinate in virtual screen space. |
| **`mouse_wheel`** | `()` | `Float` | Returns vertical mouse-wheel scroll delta for the current frame (positive = scroll up, negative = scroll down, `0.0` = idle). |
| **`show_mouse`** / **`show_cursor`** | `(visible = true)` | `nil` | Shows (`true`) or hides (`false`) the OS mouse cursor. |

#### Button IDs & Key Bindings

| Specifier (`id`) | Category | Purpose | Keyboard / Gamepad / Mouse Mapping |
| :---: | :---: | :--- | :--- |
| **`:left`** | Direction | Left | `← (Left)` / 2P: `J` / Gamepad D-Pad Left & Left Stick |
| **`:right`** | Direction | Right | `→ (Right)` / 2P: `L` / Gamepad D-Pad Right & Left Stick |
| **`:up`** | Direction | Up | `↑ (Up)` / 2P: `I` / Gamepad D-Pad Up & Left Stick |
| **`:down`** | Direction | Down | `↓ (Down)` / 2P: `K` / Gamepad D-Pad Down & Left Stick |
| **`1`** | Action | Button 1 (Action 1) | `Z` / 2P: `U` / Gamepad `South` (XInput `A`) / Web `buttons[0]` |
| **`2`** | Action | Button 2 (Action 2) | `X` / 2P: `O` / Gamepad `East` (XInput `B`) / Web `buttons[1]` |
| **`:mouse_l`** | Mouse | Left Mouse Button | Left click (aliases: `:mouse_left`, `:mouse_1`, `:click`, `:lclick`) |
| **`:mouse_r`** | Mouse | Right Mouse Button | Right click (aliases: `:mouse_right`, `:mouse_2`, `:rclick`) |
| **`:mouse_m`** | Mouse | Middle Mouse Button | Middle click (aliases: `:mouse_middle`, `:mouse_3`, `:mclick`) |
| **`:key_a`–`:key_z` / `:key_0`–`:key_9`** | Raw Key | Editor / Debug | Individual alphanumeric keys (single-letter `:a` or string `"1"` is invalid; `:key_` prefix required) |
| **`:space`, `:enter`, `:ctrl`, etc.** | Special Key | UI / Utility | `Space` (`:space` / `:key_space`), `Enter` (`:enter` / `:return` / `:key_enter`), `Tab`, `Esc`, `F1`–`F12`, etc. |

> [!NOTE]
> Future expansion to 4 action buttons reserves integers `3` and `4`. Currently, passing any integer other than `1` or `2` (such as `0` or `3+`) raises `ArgumentError`.

### 2.4 System Config (`config`), Runtime Arguments & Restart API

| Method / Constant | Arguments & Defaults | Return Value / Type | Description |
| :--- | :--- | :--- | :--- |
| **`config`** | `(opts)` | `nil` | Configures virtual resolution, display scale, default font size, window title, default palette, save ID, etc. (typically called at top level at the start of the script). See supported keys below. |
| **`fps`** | `()` | `Integer` | Returns the current frame rate (FPS). |
| **`wasm?`** | `()` | `true` / `false` | Returns `true` when running in WebAssembly (browser), `false` on native desktop. |
| **`restart`** / **`reset`** | `()` | `nil` | Restarts the game from the beginning, resetting scene state, global variables, tilemaps, and playing audio (runtime CLI arguments are preserved). |
| **`arg`** | `(key, default = nil)` | Typed to match `default` | Retrieves CLI arguments passed via `-a key=val` / `--arg key=val` (`"1"` if `=val` is omitted) or trailing `key=val` after `<script.rb>`. `key` accepts either `:stage` or `"stage"`, returning `default` if unset. |
| **`ARGS`** | Constant | `Hash` (`Symbol => String`) | Parsed runtime arguments Hash (e.g., `{ stage: "4", god: "1" }`). |
| **`ARGV`** / **`$ARGV`** | Constant / Global | `Array<String>` | Array of positional string arguments passed after `<script.rb>`. |
| **`rand`** | `(max_or_range = nil)` | `Float` / `Integer` | Generates a random number (no args: `0.0...1.0`; integer `max`: `0...max`; range `min..max`: integer in range; `Random.rand` also works and supports deterministic `--seed` replay). |
| **`srand`** | `(seed = nil)` | `nil` | Sets the random seed (`Random.srand` also works; `nil` seeds from current time). |
| **`trace`** | `(hash)` | `nil` | Records an arbitrary `Hash` snapshot for the current frame only when `--trace` is active (zero-overhead no-op during normal execution). |
| **`trace_event`** | `(name, data = nil)` | `nil` | Records a named event (such as `:clear` or `:hit`) and optional payload when `--trace` / `--stats` / `--stop-on-event` / `--capture-on` is active (zero-overhead no-op during normal execution). |

#### Supported `config(opts)` Keys

| Key | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| **`width`** | `Integer` | `256` | Virtual screen width in pixels. |
| **`height`** | `Integer` | `256` | Virtual screen height in pixels. |
| **`scale`** | `Float` | `2.0` | Initial window display scale (window size = `width * scale` × `height * scale`). |
| **`sprite_scale`** | `Float` | `1.0` | Global default draw scale for `spr` / `spr_ext` / `map`. |
| **`text_size`** | `Integer` | `8` (internal `0`) | Default font size for `print_text` / `text_width` / `text_height`. `16` selects 16px Shinonome Gothic; any other value (including omitted) uses 8px Misaki Gothic. |
| **`title`** | `String` | `"Usakame Retro Engine"` | Window title and HTML page title for Web export. |
| **`show_fps`** / **`fps`** | `Boolean` | `false` | When `true`, displays live FPS in the bottom-right corner (also toggleable via `F3`). |
| **`palette`** / **`pal`** | `Integer` | `0` | Initial color palette bank applied at startup (`@PALETTE <id>`; `0` = standard PICO-8 16 colors). |
| **`save_id`** | `String` / `Symbol` / `nil` | `nil` | Game identifier for persistent save data (`save_set` / `save_get`). Must be paired with `save_salt`. |
| **`save_salt`** | `String` / `Symbol` / `nil` | `nil` | Collision-prevention and save-version salt string. Must be paired with `save_id`. |
| **`pad`** | `Boolean` / `nil` | `nil` | Initial virtual gamepad visibility hint for Web builds (`uk browser` / `uk export web`). `false` hides the pad by default even on touch devices (for tap/mouse-only games; users can still toggle via `[PAD]`), `true` always shows it, and `nil` (default) auto-shows only on touch devices (CLI `--pad` or URL query `?pad=1` / `?pad=0` takes precedence). |

```ruby
config(
  width: 320,
  height: 240,
  scale: 2.0,
  sprite_scale: 1.0,
  text_size: 8,
  title: "My Game",
  show_fps: false,
  palette: 0,
  save_id: "my_game",
  save_salt: "a3f8c21d"
)
```

#### Automatic Type Conversion Rules for `arg(key, default = nil)`
When an argument is provided, `arg` automatically converts the string value to match the type of `default` (arguments persist across hot reloads and `restart`):
* `Integer` (e.g., `arg(:stage, 1)`) → converts to `Integer` (falls back to `default` if invalid)
* `Float` (e.g., `arg(:speed, 1.5)`) → converts to `Float` (falls back to `default` if invalid)
* `Symbol` (e.g., `arg(:scene, :title)`) → strips leading `:` and converts to `Symbol` (`scene=boss` → `:boss`)
* `true` / `false` (e.g., `arg(:god, false)`) → `"1"`, `"true"`, `"yes"`, `"on"` become `true`; `"0"`, `"false"`, `"no"`, `"off"`, `""` become `false` (otherwise `default`)
* `String` or `default == nil` (e.g., `arg(:name, "P1")`, `arg(:mode)`) → returns `String` (or `default` / `nil` if unset)

```ruby
# CLI examples:
#   uk run game.rb --arg stage=4 --arg god
#   uk run game.rb stage=4 scene=boss -s -f 60
#   uk check game.rb stage=4 -a god
$start_stage = arg(:stage, 1)       # => 4 (Integer)
$god_mode    = arg(:god, false)     # => true (Boolean)
$init_scene  = arg(:scene, :title)  # => :boss (Symbol)
```

### 2.5 Hot Reload & Restart

* Saving your script while `uk run` or `uk browser` is active automatically triggers a hot reload.
* **Hot Reload for Class-Based Scenes (`run Scene.new`)**:
  * Saving preserves the currently running scene instance and all of its instance variables (`@x`, `@y`, etc.).
  * Top-level initialization `run(Scene.new)` calls encountered during script re-evaluation are automatically ignored, while updated class methods (`update`, `draw`, etc.) are seamlessly rebound to the live instance.
  * Calling `run(NextScene.new)` inside a normal frame's `update` transitions to the new scene as usual.
* **Global Variables & Tilemaps**:
  * Global variables (`$x`, `$y`, `$score`, etc.) and runtime `mset` tilemap changes also survive hot reload.
  * However, if you edit the initial assignment of a global variable at the top of the script or modify the `@MAP` block inside `__END__`, those updated definitions take effect on reload.
* **Full Restart**:
  * Press **`F5`** or **`Ctrl+R`** (macOS: **`Cmd+R`**) to discard the active scene, global variables, tilemaps, and playing audio and restart from scratch.
  * You can also invoke **`restart`** (or **`reset`**) from Ruby code.

### 2.6 Debug Features & Shortcuts

* **`F3`**: Toggle the **FPS** counter in the bottom-right corner.
* **`F5` / `Ctrl+R` (macOS: `Cmd+R`)**: **Restart** the game from scratch.
* **`F8`**: **Reset GIF recording start point**. Clears the ring buffer and records up to 10 seconds from that moment.
* **`F9` (or `Shift+F12`)**: **Save animated GIF**. Saves the last up to 10 seconds (or from `F8` to now) as a 30 FPS animated GIF to `screenshots/screenshot_XXX.gif`.
* **`F12`**: **Save screenshot**. Saves a pixel-perfect PNG (scaled to the window scale) to `screenshots/screenshot_XXX.png`.
* **Automated CLI Capture & Verification**:
  * `uk run game.rb -s [out.png] -f 60` captures a PNG screenshot after the given frame count and exits (defaults to `screenshots/screenshot_001.png` with auto-numbering).
  * `uk run game.rb --gif [out.gif] -f 180 --start-frame 30 -g` records a 30 FPS animated GIF over the given frame range and exits (defaults to `screenshots/screenshot_001.gif`; combinable with `-g` gacha inputs).
  * `uk run game.rb --strip [out.png] --frames 60..240 --step 15` captures frames across the range every `--step` frames (default `15`; `--frames` defaults to `120`) and composites them into a labeled grid contact-sheet PNG (`#60`, `#75`, etc.) saved to `screenshots/<stem>_strip_001.png` by default.
  * `uk run game.rb --capture-on boss_spawn,upgrade [-f 600] [--strip [out.png] [--capture-pad 2]]` automatically captures the virtual screen on the first frame each listed `trace_event(:name)` fires (saves to `screenshots/<stem>_event_<name>_f<frame>.png`, or with `--strip` composites each trigger frame plus `--capture-pad` frames before and after—default `2`, total `2N+1` frames, `0` for trigger frame only—into one contact-sheet PNG). Exits automatically once all events (and trailing pad frames) are captured or the frame limit (default `600`) is reached.
  * Both `uk check` and `uk run` accept `--inputs <play.json>` (deterministic replay of per-`frame` / `frames` `btns`, `mouse`, and `click`), `--seed <N>` (fixed PRNG seed; automatically fixed when `--inputs` is provided), and `--trace <trace.json>` (outputs per-frame JSON history of `trace()`, `trace_event()`, and `--trace-vars px,py,hp` / `--trace-vars @px,@py,@hp`, where `@`-prefixed names automatically sample instance variables on `current_scene`).
  * `uk run game.rb --record [play.json] [--seed <N>]` records human button/mouse inputs and seed with automatic run-length encoding (`"frames": "12..28"` for held ranges, `"frame": 10` for single frames, idle frames omitted) as JSON directly replayable via `--inputs` (defaults to `screenshots/<stem>_record_001.json`; saves on window close or `F10`; mutually exclusive with `--inputs`).
  * `uk check game.rb --stats` (combinable with `--gacha` / `--inputs` / `--arg`) outputs a summary of per-scene/stage frames, `trace_event` counts, `time_to_first_death` (first `trace_event(:dead)` frame), per-frame `spr` draw count, SFX triggers, and Idle ratio. If the script defines `def uk_verify_once` / `def uk_verify` / `def check_balance`, `uk check` executes them automatically and fails on exception or `false` (`uk_verify_once` runs only once on the first seed under `--seeds`, avoiding redundant heavy static checks like BFS solvers). One-argument forms (`def uk_verify(scene)` / `def check_balance(scene)` / `def uk_verify_once(scene)`) automatically receive `current_scene` (or `nil`).
  * `uk check game.rb --seeds <spec> [--jobs <N|auto>] [--no-draw] [--stats] [--stop-on-event <ev1,ev2,...>]` compiles the script once in a single process, executes multiple seeds (`1..20`, `1..=20`, or `1,2,5`; mutually exclusive with `--seed`), and aggregates **mean / min / max / median** across all seeds for frame counts, Idle ratio, `time_to_first_death` (with `dead_seeds` ratio), `trace_event` counts, and numeric Hash fields returned by verification hooks. `--jobs N` (`-j N` / `--jobs auto`) parallelizes across threads with per-thread deterministic PRNG guaranteeing identical results to `--jobs 1`. `--no-draw` skips `draw` for maximum speed (draw-dependent metrics show `N/A (no-draw)`). `--stop-on-event clear,dead` (also supported in single-run `uk check`) stops each run/seed immediately on the frame a matching `trace_event(:name)` fires (while still running hooks and `--trace` / `--stats`), recording the actual frames to resolution in `frames` stats.

### 2.7 Background Rendering API (`bg` / `@BG`)

High-resolution and built-in preset background rendering designed to make foreground pixel-art sprites pop.

* **`bg(id_or_name, x = 0, y = 0, **opts)`**:
  * Draws a built-in preset background (e.g., `:sky`) or a `@BG` image defined after `__END__`.
  * Supports keyword arguments (with or without `{}`) for rich parallax and tinting effects.

| Option | Type / Default | Description |
| :--- | :--- | :--- |
| `x`, `y` | `Float` / `0.0` | Draw offset position |
| `scale` | `Float` / `1.0` | Scale factor (takes priority over automatic scaling when `fit` is omitted) |
| `fit` | `Symbol` / `:auto` | Automatic scaling mode:<br>• `:auto` (default): `1.0` scale at `256x256`; behaves like `:screen` at other virtual resolutions such as `640x480`<br>• `:screen` (or `true`): scales to cover the entire screen without gaps (height-based with `loop_x`/`mirror_x`; width-based with only `loop_y`/`mirror_y`)<br>• `:cover`: always covers the entire screen regardless of looping (`max(screen_w / tex_w, screen_h / tex_h)`)<br>• `:contain`: fits inside the screen preserving aspect ratio (`min(screen_w / tex_w, screen_h / tex_h)`)<br>• `:height` / `:width`: scales to match screen height or width<br>• `:none` (or `false`): disables automatic scaling and uses `scale` directly |
| `dim` | `Float` / `0.0` | Darkening factor (`0.0`–`1.0`). Values of `0.3`–`0.5` make foreground sprites stand out clearly |
| `alpha` | `Float` / `1.0` | Opacity (`0.0`–`1.0`) |
| `tint` | `String` / `Array` / `Integer` | Multiplicative tint color (`"#FFB078"`, `[255, 180, 120]`, or palette index) |
| `filter` | `Symbol` / `:linear` | Texture filtering (`:linear` or `:nearest`) |
| `scroll_x`, `scroll_y` | `Float` / `0.0` | Scroll offset (for parallax scrolling) |
| `loop_x`, `loop_y` | `Bool` / `false` | Seamless horizontal / vertical tiling loop |
| `mirror_x`, `mirror_y` | `Bool` / `false` | Mirrored horizontal / vertical loop (avoids hard seams even on non-tileable images) |

* **Built-in Presets (8 curated presets, ready without any definition)**:
  * `:sky` — Blue sky and clouds (pair with `tint` for sunset or twilight)
  * `:mountain` — Layered mountain range
  * `:forest` — Deep forest with dappled sunlight
  * `:cave` — Underground cavern and stalactites
  * `:city` — Nighttime city skyline
  * `:space` — Deep space, nebulae, and starfields (4-way seamless for both vertical and horizontal shooters)
  * `:cyber` — Perspective neon grid (great for sci-fi and boss battles)
  * `:training` (alias `:checker`) — Training-stage checkerboard grid (4-way seamless)

* **External Images (`@BG`)**:
  * Declare `@BG :name path/to/image.png` (PNG/JPEG, etc.) after `__END__` to load custom background art.
  * Automatically Base64-inlined during `uk bundle` / `uk browser` builds so standalone binaries and browser exports work seamlessly.

```ruby
def draw
  cls(0)
  # Dim the preset background so foreground sprites pop, with parallax scrolling
  bg(:mountain, dim: 0.35, scroll_x: $cam_x * 0.25, mirror_x: true)
  camera($cam_x, 0)
  spr(:player, $px, $py)
end
```

---

### 2.8 Persistent Save Data API (`save_set` / `save_get`)

Persists high scores, progression, settings, or ghost coordinate arrays to JSON files in the OS standard data directory on desktop, and to browser `localStorage` on Web.

#### Required Setup
Both **`save_id`** and **`save_salt`** must be set in `config(...)` before using the save API. Calling `save_set` / `save_get` without them raises a runtime error.

* `save_id`: Game identifier string (e.g., `"my_game"`)
* `save_salt`: Salt string for collision prevention and save-format versioning (e.g., `"a3f8c21d"`)

Run `uk save-init [script.rb]` to automatically add `save_id` and a random `save_salt` to `config(...)`, or pass `--rotate` to rotate the salt.

```ruby
config(
  title: "My Game",
  save_id: "my_game",
  save_salt: "a3f8c21d"
)
```

#### API Reference
* **`save_set(key, val)`**: Stores `val` under `key` (`String` or `Symbol`).
  * Supported types: `Integer`, `Float`, `String`, `Symbol`, `true` / `false`, `nil`, `Array`, `Hash` (nestable).
  * Automatically persisted at frame end only when values change.
* **`save_get(key, default = nil)`**: Retrieves the value for `key`, or returns `default` (`nil` if omitted) when unset (`Hash` keys are restored as `String`).
* **`save_del(key)`**: Deletes `key` and returns `true` if it existed.
* **`save_has?(key)`**: Returns `true` if `key` exists.
* **`save_keys()`**: Returns all stored keys (`Array<String>`).
* **`save_clear()`**: Clears all saved data for the current `save_id` + `save_salt`.

> **Storage Locations**
> * **When `USAKAME_SAVE_DIR` env var is set (highest priority)**: `<USAKAME_SAVE_DIR>/<save_id>_<save_salt>.json` (empty/whitespace-only values are ignored and fall back to the OS default; useful for CI and sandboxed tests)
> * **Windows**: `%APPDATA%\usakame\saves\<save_id>_<save_salt>.json`
> * **macOS**: `~/Library/Application Support/usakame/saves/<save_id>_<save_salt>.json`
> * **Linux**: `~/.local/share/usakame/saves/<save_id>_<save_salt>.json`
> * **WASM (Browser)**: `localStorage` key `usakame_save:<save_id>:<save_salt>`
> * **Headless check (`uk check`)**: Always runs strictly in memory and never touches real save files.
> * **Auto-capture exit mode (`uk run -s` / `--screenshot` / `--gif`)**: Runs in memory like `uk check` when `USAKAME_SAVE_DIR` is unset (set `USAKAME_SAVE_DIR` if you want persistence).

### 2.9 Offscreen Surfaces & Destructible Terrain API (`Surface`)

Provides a unified API for two surface modes: **`:gpu` mode** for offscreen lightmaps, persistent decals, and visibility masks, and **`:pixel` mode** for fast CPU pixel read/write, destructible terrain, falling sand, and raycast queries.

#### Surface Creation & Render Target Control
| Method | Arguments & Defaults | Return Value | Description |
| :--- | :--- | :--- | :--- |
| **`create_surface`** | `(w = nil, h = nil, mode = :gpu)` | `Integer` | Creates a transparent `w × h` offscreen surface and returns its handle ID (`w`, `h` default to virtual screen dimensions). `mode` is `:gpu` (default) or `:pixel` (up to 64 surfaces, max `2048×2048`). |
| **`free_surface`** | `(surf)` | `Boolean` | Destroys the specified surface and frees its memory. |
| **`clear_surface`** | `(surf, col = nil, alpha = 1.0)` | `nil` | Clears the specified surface without switching render targets (`col = nil` clears to full transparency). |
| **`surface_size`** | `(surf)` | `[w, h]` / `nil` | Returns `[width, height]` of the surface (or `nil` for an invalid ID). |
| **`render_to`** | `(surf) { ... }` | `nil` | Redirects all draw calls inside the block to `surf` (nestable; automatically restores the previous target and `camera` / `clip` / `blend` / `pal` even on exceptions or `break`). |
| **`set_target`** | `(surf = nil)` | `nil` | Switches the render target without a block (`nil` returns to the main virtual screen; also resets automatically at frame end). |
| **`draw_surface`** | `(surf, x = 0, y = 0, alpha = 1.0, blend_mode = nil, **opts)` | `nil` | Composites `surf` at top-left `(x, y)` (nearest-neighbor filtering; `rot:` rotates around the drawn rectangle center). Accepts positional arguments as well as trailing keyword arguments (`alpha:`, `blend:`, `u:`, `v:`, `w:`, `h:`, `scale:`, `scale_x:`, `scale_y:`, `rot:`, `flip_x:`, `flip_y:`, `pal:`). |

#### Pixel Read & Destructible Terrain Queries (for `:pixel` Surfaces)
> Just like `mget`, transparent and out-of-bounds pixels return **`nil`**, while opaque pixels return palette index **`0`–`15`** (so black `0` is truthy).

| Method | Arguments & Defaults | Return Value | Description |
| :--- | :--- | :--- | :--- |
| **`pget`** | `(x, y, surf = nil)` | `0..15` / `nil` | Reads the palette index at `(x, y)` in `O(1)` when `surf` is specified (or inside `render_to` / `set_target` on a `:pixel` surface). Calling on the main screen or a `:gpu` surface raises `RuntimeError`. |
| **`surface_pget`** | `(surf, x, y)` | `0..15` / `nil` | Reads the palette index at local `(x, y)` on `:pixel` surface `surf`. |
| **`surface_pset`** | `(surf, x, y, col = nil)` | `nil` | Directly sets a single pixel on `:pixel` surface `surf` (`col = nil` makes it transparent). |
| **`surface_swap`** | `(surf, x0, y0, x1, y1)` | `nil` | Swaps two pixels on `:pixel` surface `surf` in one call (ideal for falling-sand simulations). |
| **`surface_solid?`** | `(surf, x, y, w = 1, h = 1)` | `Boolean` | Returns `true` if rectangle `[x, y, w, h)` contains at least one non-transparent pixel. |
| **`surface_circle_solid?`** | `(surf, cx, cy, r)` | `Boolean` | Returns `true` if the circle centered at `(cx, cy)` with radius `r` contains any non-transparent pixel. |
| **`surface_raycast`** | `(surf, x0, y0, x1, y1)` | `[hx, hy, col]` / `nil` | Walks from `(x0, y0)` to `(x1, y1)` and returns `[x, y, col]` of the first non-transparent pixel hit (or `nil`). |
| **`surface_count`** | `(surf, col = nil, x = 0, y = 0, w = nil, h = nil)` | `Integer` | Counts pixels inside the specified rectangle (`col = nil` counts all non-transparent pixels; specifying a color index counts pixels of that color). |

---

## 3. Graphics Specification

### 3.1 Virtual Screen & Rendering Pipeline

1. **Offscreen Rendering**:
   * All commands in `draw` render to an offscreen render target (`FilterMode::Nearest`) sized to `config(width:, height:)` (default `256 × 256`).
2. **Pixel-Perfect Scaling**:
   * At the end of each frame, the actual window size (default `512 × 512`, configurable via `config(scale:)`) is queried, and the virtual screen is scaled by `scale = min(window_width / screen_width, window_height / screen_height)` centered with black letterbox/pillarbox bars while preserving aspect ratio.

### 3.2 Standard 16-Color Palette

If an out-of-range integer (negative or `>= 16`) is passed as `col`, it wraps via Euclidean modulo `col % 16` into `0`–`15`.

| Index | Hex (Sprites) | Name | HEX Code | RGB |
| :---: | :---: | :--- | :---: | :--- |
| **0** | `0` | Black | `#000000` | `(0, 0, 0)` |
| **1** | `1` | Dark Blue | `#1D2B53` | `(29, 43, 83)` |
| **2** | `2` | Dark Purple | `#7E2553` | `(126, 37, 83)` |
| **3** | `3` | Dark Green | `#008751` | `(0, 135, 81)` |
| **4** | `4` | Brown | `#AB5236` | `(171, 82, 54)` |
| **5** | `5` | Dark Grey | `#5F574F` | `(95, 87, 79)` |
| **6** | `6` | Light Grey | `#C2C3C7` | `(194, 195, 199)` |
| **7** | `7` | White | `#FFF1E8` | `(255, 241, 232)` |
| **8** | `8` | Red | `#FF004D` | `(255, 0, 77)` |
| **9** | `9` | Orange | `#FFA300` | `(255, 163, 0)` |
| **10** | `A` | Yellow | `#FFEC27` | `(255, 236, 39)` |
| **11** | `B` | Green | `#00E436` | `(0, 228, 54)` |
| **12** | `C` | Blue | `#29ADFF` | `(41, 173, 255)` |
| **13** | `D` | Indigo | `#83769C` | `(131, 118, 156)` |
| **14** | `E` | Pink | `#FF77A8` | `(255, 119, 168)` |
| **15** | `F` | Peach | `#FFCCAA` | `(255, 204, 170)` |

### 3.2.1 Custom Palette Definitions (`@PALETTE <id>`)

Define custom 16-color palettes inside `__END__` or `.spr` files with `@PALETTE <id>` (`id >= 1`). Any unspecified color slots inherit from the standard PICO-8 palette (`PALETTE_RGBA`).
Note: **Palette `0` is reserved as the immutable system palette** (standard PICO-8 16 colors) and cannot be overwritten.

```ruby
__END__
# ① Green-themed palette (Palette 1)
# Pinpoint override syntax (indices 0..15 or 0..F, colon or space separated)
@PALETTE 1
0: #000000  # Black outline
1: #006838  # Deep shadow green
3: #00B858  # Midtone green
B: #78F878  # Highlight lime
8: #F83800  # Saddle red
2: #A81000  # Saddle shadow
7: #F8F8F8  # White

# ② Full 16-color bulk syntax (assigned sequentially from 0 to 15)
@PALETTE 2
#000000 #1D2B53 #7E2553 #008751 #AB5236 #5F574F #C2C3C7 #FFF1E8
#FF004D #FFA300 #FFEC27 #00E436 #29ADFF #83769C #FF77A8 #FFCCAA
```

* Color codes support `#RRGGBB`, `#RGB`, and `0xRRGGBB`.
* To make a custom palette the startup default, pass `config(palette: 1)` or call `pal_bank(1)` during initialization.
* Attach a specific palette to any sprite via `@SPRITE <id> pal:<pal_id>`.
* Call `pal_bank(0)` or `pal_bank()` at any time to revert to the standard PICO-8 palette.

### 3.3 Sprite Definition Formats (Emoji, Text & Base64 PNG)

Usakame supports four ways to specify or define sprites depending on your workflow:

#### Method 1: Built-in `16 × 16` Emoji Sprites (Zero Setup)

The engine includes a built-in atlas of 1,400 pixel-art `16 × 16` emoji (quantized to 15-bit RGB555 with 1-bit transparency). Pass emoji directly to `spr` without any `__END__` definition, or bind one to a slot via `@SPRITE <id> <emoji>`.

```ruby
# Draw directly
spr("🐰", $x, $y, $flip_x)
spr("🐢", 100, 208)
spr("⚔️", 120, 208, false, nil, 45, 1.5) # 45° rotation, 1.5x scale (5th arg is temporary pal)

__END__
# Bind an emoji to a sprite slot
@SPRITE 10 🍎
```

#### Method 2: Base64-Encoded PNG / Sprite Sheets (`@SHEET` / `@PNG` / `@B64`)

Encode PNG sprites or sprite sheets created in external paint tools into Base64 blocks with `uk encode` and append them after `__END__`. Lossless PNG compression keeps dozens of sprites to just a few dozen lines.

```bash
# Output a 16x16 tiled @SHEET (or @PNG for a single 16x16 image)
uk encode assets/sheet.png --id 0 --tile 16x16 >> game.rb
```

```ruby
__END__
# Slice a sprite sheet into 16x16 tiles registered at IDs 0, 1, 2...
@SHEET 0 16x16
iVBORw0KGgoAAAANSUhEUgAAAIAAAACACAYAAADDPmHL...

# Register a single PNG or compressed 16x16 palette sprite
@PNG 100
iVBORw0KGgoAAAANSUhEUgAAABAAAAAQ...
```

#### Method 3: Named Sprites, 2D Auto-Packing & Animations in `__END__` (`@SPRITE`)

`@SPRITE` headers support declarative **`:name` labels, multi-frame animations, and 2D auto-packing**, in addition to explicit integer IDs:

* **Syntax**:
  ```ruby
  # 1. Explicit integer ID (backward compatible)
  @SPRITE 4 32x32 pal:1

  # 2. Named symbol + emoji
  @SPRITE :wall 🧱
  @SPRITE :apple 🍎

  # 3. Animation (space-separated emoji frames)
  @SPRITE :enemy 👾 💣

  # 4. Variable size + named symbol + custom palette (auto-packed slot)
  @SPRITE :boss 32x32 pal:1

  # 5. Animation (text patterns separated by '---')
  @SPRITE :hero pal:1
  ...(frame 1 text pattern)...
  ---
  ...(frame 2 text pattern)...
  ```
* **Sizes & Hybrid 2D Auto-Packing**:
  * Bank 0 is organized as a `16 × 16` grid of slots (`16 × 16`px each).
  * Smaller sprites (`8x8`, etc.) and larger variable-size sprites (`16x32`, `32x32`, etc.) occupy the required grid cells (`ceil(w/16.0) × ceil(h/16.0)`) while preserving their exact `(w, h)` dimensions for drawing and center-pivot calculations.
  * Sprites with explicit integer IDs are placed first; named sprites (`:hero`, etc.) and ID-omitted sprites are automatically packed into free slot rectangles (searching from slot `1`).
* **Automatic Animation Frame Padding**:
  * When frames separated by `---` have differing widths or heights, all frames are automatically right- and bottom-padded with transparent pixels (`.`) to `max_w × max_h` (or the declared dimensions) so pivots remain consistent.

#### Method 4: Global Variable `$SPRITES`

You can also assign text patterns (arrays of strings), emoji, or Base64 strings to `$SPRITES` in Ruby code:

```ruby
$SPRITES = [
  "🐰",
  "🐢"
]
```

### 3.4 Tilemap Definition Format (`@MAP` / `@OBJECTS` / `$MAP`)

Define tilemaps inside `__END__` using `@MAP [:name] [offset_x] [offset_y]` blocks.

* **Multiple Named Maps (`@MAP :name`)**:
  * Omitting the name (`@MAP` or `@MAP 0 0`) defines the default map `:default`.
  * Naming maps (`@MAP :stage1`, `@MAP :boss_room 0 0`, `@MAP bg_layer`) stores independent maps/layers. Repeating the same name appends/overwrites cells on that map.
  * At runtime, switch maps with `map_use(:stage1)` or overlay layers directly without switching via `map(:bg_layer)`.
* **Binding `@OBJECTS [:name]` to Maps**:
  * `@OBJECTS` (without a name) binds to the immediately preceding `@MAP` (or `:default` if none). You may also specify a map name explicitly, e.g., `@OBJECTS :stage1`.
  * At runtime, retrieve objects with `map_objects(filter_type = nil, name = nil)` (alias `objects`); each item is a Hash like `{type: :enemy, x: 64, y: 80, ...}` where `:type` is a **`Symbol`**.
* **Single-Character Aliases (Legend)**:
  * At the top of a `@MAP` section, declare aliases as `<1 char> = <sprite name or integer ID>` (e.g., `W = :wall`, `$ = :coin`, `C = :chest`; `W=:wall`, `W: :wall`, and multiple declarations per line are also supported).
  * Avoid using `#` as an alias character because editors like VS Code highlight `#` as a Ruby comment—prefer letters or symbols like `W`, `X`, or `+`.
  * **Inheritance & Partial Overrides**: Alias declarations carry forward top-to-bottom within a file, so common aliases declared in the first `@MAP` remain usable in subsequent `@MAP` blocks and can be selectively overridden (e.g., `W = :ice_wall`).
  * **External `.map` Files**: Declare aliases at the top of split `.map` files to keep each file self-contained.
* **Single-Character-Per-Tile Notation (No Spaces/Commas)**:
  * `1`–`F` map to sprite IDs `1`–`15`, `.` or `0` represent empty tiles, and any declared 1-character alias (`W`, `@`, etc.) can be placed directly.
* **Space / Comma-Separated Notation**:
  * Accepts numeric IDs (`1 2 10 100 .`) as well as sprite names directly (`wall . apple`, with or without leading `:`).
* You can also assign `$MAP` (array of strings or 2D integer array) in Ruby code.

```ruby
__END__
@SPRITE :wall 🧱
@SPRITE :apple 🍎
@SPRITE :player 🏃

@MAP 0 0
# Single-character alias declarations (= or :)
W = :wall
@ = :apple
P = :player

# Grid using single-character aliases
WWWWWW
W....W
W.P@.W
WWWWWW

# Or space/comma-separated notation (direct symbol names)
# wall wall   wall wall
# wall player .    wall
# wall .      apple wall
# wall wall   wall wall
```

---

## 4. Sound Specification

### 4.1 Overview
* Both native desktop and Web (WASM) support dynamic 8-bit software synthesis (square, pulse, triangle, sawtooth, noise, etc.) and playback of `@SFX`, `@MUSIC`, `@WAV`, and `@OGG`.
* During headless runs like `uk check`, audio safely no-ops without opening an audio device, and `uk sfx --check-only` verifies silence, clipping, and 4-channel beat alignment.

### 4.2 Sound API Specification

Waveforms are synthesized dynamically in Rust and played via `macroquad::audio`, enabling complete chiptune audio inside a single `.rb` script (and standalone `uk build` executables) with zero external audio files. Headless runs like `uk check` run safely as no-ops without opening an audio device.

* **`sfx(id_or_spec, channel = -1, volume = 1.0, pitch = 1.0)`**
  * Plays a sound effect. `id_or_spec` accepts an integer ID or named symbol from `@SFX` (e.g., `:explode`), a built-in preset symbol, or an inline string (MML or synth recipe `"wave:square freq:440->880 dur:0.15 env:decay"`). Pass `-1` to stop.
  * When a user-defined `@SFX :name` shares a name with a built-in preset, the user definition takes precedence (allowing preset overrides).
  * Built-in presets (including aliases):
    * `:jump` (rising jump)
    * `:coin` / `:pickup` (coin / item pickup)
    * `:laser` / `:shoot` (laser / shot)
    * `:explode` / `:explosion` / `:boom` (explosion)
    * `:hit` / `:damage` / `:hurt` (hit / damage)
    * `:powerup` (power-up)
    * `:select` / `:blip` / `:cursor` (cursor / select)
    * `:confirm` / `:ok` / `:decide` (confirm)
    * `:cancel` / `:back` / `:no` (cancel)
    * `:click` (short percussive click)
    * `:slash` / `:sword` / `:swing` / `:cut` (slash / sword swing)
    * `:splash` / `:water` / `:bubble` (water splash / bubble)
    * `:clear` / `:win` / `:victory` / `:stage_clear` (stage clear / victory)
    * `:gameover` / `:lose` (game over / defeat)
    * `:heal` / `:recover` / `:potion` (heal / recovery)
    * `:miss` / `:error` / `:ng` / `:buzzer` (miss / buzzer)
    * `:pause` (pause)
    * `:dash` / `:boost` / `:warp` (dash / warp)
    * `:bell` / `:chime` / `:ring` (bell / chime)
    * `:step` / `:walk` / `:footstep` (footstep)
  * `channel`: `-1` auto-allocates across 8 channels (voice-stealing the oldest active slot when full); `0..7` targets a specific channel.
  * `volume`: Playback gain (`0.0..=2.0`).
  * `pitch`: Pitch multiplier (`0.25..=4.0`), ideal for rising pitch during coin streaks or combos.
  * Back-to-back retriggers of the same ID/spec are throttled with a 2-frame cooldown to prevent clipping.
* **`tone(freq, dur = 0.1, wave = :square, vol = 0.5, slide = 0.0)`**
  * Directly plays a single synthesized tone.
  * `freq`: Starting frequency in Hz (`20.0..=20000.0`; `<= 0` is silent).
  * `dur`: Duration in seconds (`0.005..=10.0`).
  * `wave`: `:square` / `:pulse` / `:pulse12` / `:triangle` / `:saw` / `:noise` / `:organ` / `:phaser` / `:sine` (or `0..=8`).
  * `vol`: Volume (`0.0..=2.0`).
  * `slide`: Total frequency change (Hz) by the end of the tone (`0.0` = flat, positive = rising, negative = falling).
* **`stop_sfx(channel = -1)`**
  * Stops sound effects on the given channel (`-1` or omitted stops all channels).
* **`music(id_or_name, loop = true, volume = 1.0)`**
  * Plays a `@MUSIC` track (integer ID or symbol such as `:boss_theme`). Pass `nil` or `-1` to stop BGM.
* **`stop_music()`**
  * Stops currently playing BGM.
* **`master_vol(v = nil)` / `sfx_vol(v = nil)` / `music_vol(v = nil)`**
  * Gets or sets master, SFX, and BGM volume (clamped to `0.0..=1.0`). When omitted or `nil`, returns the current volume as a `Float`. Updates apply immediately to playing BGM and SFX.

#### Defining `@SFX` & `@MUSIC` in `__END__` and Synth Recipe Syntax
* **`@SFX <id_or_symbol>`**: Define sound effects by integer ID (`@SFX 0`) or symbol (`@SFX :explode`).
  * **Synth Recipe (Key-Value)**: `wave:square freq:440->880 dur:0.15 env:decay vol:0.8`
    * `wave:` (`square`, `pulse`, `pulse12`, `triangle`, `saw`, `noise`, `organ`, `phaser`, `sine`)
    * `freq:` single frequency or `->` sweep (e.g., `440`, `440->880`, `330->660->440`)
    * `dur:` duration (seconds or `150ms`)
    * `env:` envelope (`decay`, `attack`, `flat`, `punch`, `drop`, `vibrato`, `arp`)
    * `vol:` volume (`0.0..=1.0`), `slide:` frequency slide (Hz)
  * **MML-Style Notation**: `wave=pulse speed=2 c3 e3 g3 c4:fade` is also supported.
* **`@MUSIC <id_or_symbol>`**: Define multi-track BGM (`ch0`–`ch3`) or SFX pattern rows by integer ID (`@MUSIC 0`) or symbol (`@MUSIC :boss_theme`).
  * **4-Channel MML Example**:
    ```ruby
    __END__
    @MUSIC :bgm_main
    # Write waveform, volume, tempo, and MML per channel ch0..ch3 (multiple lines per channel concatenate)
    ch0 wave=pulse12 vol=4 T132 L8 O5 e8 g8 > c4 < b8 g8 e4 r4 d8 e8 g4. r8
    ch1 wave=square  vol=3 T132 L8 O4 c4 g4 e4 g4 d4 a4 g4 r4
    ch2 wave=triangle vol=5 T132 L4 O3 c g e g d a g r
    ch3 wave=noise   vol=2 T132 L8 O4 c r c r c r c r c r c r c r c r
    ```
  * **Key MML Commands & Parameters**:
    * Channel selector: `ch0`–`ch3` (colon optional; `ch0:` also accepted; omitted defaults to `ch0`)
    * Waveform & volume: `wave=<square|pulse|pulse12|triangle|saw|noise|organ|phaser|sine>`, `vol=<0..7 or 0.0..1.0>`
    * Tempo, default note length & octave: `T<bpm>` (e.g., `T132`), `L<len>` (e.g., `L8` = eighth note), `O<0..7>` (e.g., `O5`), `>` / `<` (octave up / down)
    * Notes & rests: `c d e f g a b` (`#` / `+` sharp, `-` flat), `r` (rest). Attach note lengths **directly with no space** (e.g., `d8`, `c4.`, `r2`; writing `d 8` with a space produces unintended beat counts). Dotted notes `.` multiply duration by 1.5x; per-note effects `:fade`, `:vib`, `:slide`, `:drop`, `:arp` are supported.
    * Verification: Run `uk sfx game.rb --check-only -q` to automatically check 4-channel beat/duration alignment, silence, and clipping.
* During `uk check`, `@SFX` / `@MUSIC` syntax errors and undefined symbol/ID calls (e.g., `sfx(:typo)`) are checked statically, and the following `[WARNING]` diagnostics are emitted to stderr (passing `--strict` treats any warning as exit code `1`):
  * **Text overflow detection**: Warns with text, coordinates, and overflow pixel count when `print_text` overflows the screen (at `camera(0, 0)`) or active `clip` rect (deduplicated).
  * **Unused resource detection**: Warns if a named `@SPRITE :name` or `@OBJECTS` type is never referenced by `@MAP` aliases, script symbols, or runtime draw/query calls.
* **Asset Inspection & Hot-Reload Live Preview CLI (`uk preview [spr|sfx|map] [script.rb]` / `uk spr` / `uk sfx` / `uk map`)**:
  * **Mode Selection Rules**:
    * **Non-interactive (headless, exits immediately)**: Activated when passing `-s` / `-o` / `--output` (with or without path), `--wav` (with or without path), `--check-only` (`--check`), or `uk sfx --no-play` (`--headless` / `--silent`). Omitting `<kind>` (e.g., `uk preview foo.rb -s`) defaults to `spr`.
    * **Live Preview Window (GUI with hot reload)**: Activated when none of the above flags are given (e.g., `uk preview`, `uk preview foo.rb`, `uk preview spr :hero`, `uk spr`, `uk preview sfx`, `uk map :stage1`). Defaults to `SPR` tab when `<kind>` is omitted; switch between **`[ SPR ]` `[ SFX ]` `[ MAP ]`** tabs via click or **`Ctrl+Tab` / `Ctrl+Shift+Tab`**. Click **`[ > RUN ]`** in the top-right header to launch the target script (`.rb`) in a separate `uk run` window. Watches `.rb` and `.spr` / `.map` / `.sfx` files and keeps the last valid view with an error/warning banner if edits temporarily break syntax. Press `F12` or `S` to save an auto-numbered PNG (and `W` in `sfx` mode to save WAV).
  * **Auto-Numbered Output When Path Is Omitted**: Omitting the path after `-s` or `--wav` (or passing a directory) writes to the next unused numbered filename without overwriting existing files (passing `-s game.rb` or `--wav :bgm` safely recognizes source files/symbols and treats the output path as omitted).
  * `uk spr [game.rb] [target] [-s [out.png]] [--scale N] [--check-only] [-q|--quiet]`:
    * With `-s`: Exports all sprites (or single `target`) onto a labeled checkerboard PNG (`screenshots/<stem>_sprites_001.png` or `screenshots/<stem>_<target>_001.png`). `--check-only` only validates (skips cleanly if 0 sprites defined).
    * Live window: Single-target zoomed view with frame strip (`Space`: play/pause, `Left`/`Right`: step frames, `Up`/`Down`: FPS, `B`: checkerboard/black/white background, `G`: 1px grid, mouse wheel: zoom); card grid when target omitted (click/`Enter` to focus, `Esc` to return).
  * `uk sfx [game.rb] [target] [-s [out.png]] [--wav [out.wav]] [--no-play] [--check-only] [-q|--quiet]`:
    * Non-interactive: Reports duration, Peak, RMS, clipping, silence, and `@MUSIC` 4-channel beat/duration mismatch `[WARNING]`. `-s` exports waveform/piano-roll PNG (`screenshots/<stem>_sfx_001.png` / `<stem>_<target>_001.png`); `--wav` exports synthesized WAV (`screenshots/<stem>_<target>_001.wav`, `screenshots/sfx_inline_001.wav` for inline specs, or batch export for all definitions). `--check-only` exits non-zero on silence or clipping.
    * Live window: Interactive waveform & 4ch piano-roll audition (`Space`/click: play/stop, `L`: loop, `W`: save WAV, `S`/`F12`: save PNG). When no target is given, lists all `@SFX` / `@MUSIC` and **auto-selects and plays any newly added or modified sound on hot reload** (`@MUSIC` prioritized when multiple change).
  * `uk map [game.rb] [:stage1] [-s [out.png]] [--scale N] [--grid <CxR>] [--check-only] [-q|--quiet]`:
    * With `-s`: Exports all `@MAP` definitions (or a specific map) with coordinate rulers, empty cells, undefined-tile warning frames, and `@OBJECTS` overlays (`screenshots/<stem>_map_001.png` / `<stem>_<target>_001.png`). `--grid 3x2` composites multiple maps into a `C × R` grid PNG and warns if `@OBJECTS` overlap non-empty tiles or if `#` / `@` aliases are misused. `--check-only` exits non-zero on undefined tile references.
    * Live window: Mouse wheel zoom, drag/arrow pan (preserved across hot reload), `G` grid toggle, `O` `@OBJECTS` overlay toggle, and tab clicks / `Tab` / `1`–`9` keys to switch between multiple `@MAP` blocks.

---

## 5. Web Export CLI (`uk export web`)

Exports one or more game scripts as a static HTML / WASM site ready for GitHub Pages and similar hosts. Passing multiple scripts (or a directory / glob) automatically generates a multi-game portal sharing one `uk.wasm` (`index.html`, per-game OGP pages `play/<slug>.html`, backward-compatible `play.html`, and `games.json`).

### 5.1 Basic Commands & Options

```sh
# Export a single game as a static site (with absolute OGP URLs)
uk export web dist/ game.rb --base-url https://example.com/mygame --release

# Export multiple games as a static portal (with OGP & custom JS/CSS injection)
uk export web dist/ games/ --title "My Arcade" --base-url https://example.com/arcade \
  --description "Retro mini-games built with Usakame" --thumb auto --release \
  --portal-css portal/style.css --portal-script portal/badges.js
```

| Option | Description |
| :--- | :--- |
| `--thumb <auto\|manual\|none>` | Thumbnail & OGP image generation mode (applies to single & multi export; default: `auto`).<br>`auto`: uses matching image if present, otherwise auto-captures / `manual`: uses only matching image or `thumbs/<stem>.*` / `none`: no thumbnails. PNGs smaller than `512px` in both dimensions are integer nearest-neighbor upscaled to `>= 512px` on the long edge to prevent blur on SNS cards. |
| `--thumb-frame <N>` | Frame number captured under `--thumb auto` (default: `60`). |
| `--title <text>` | Page title for multi-game portals (default: `Usakame Games`). |
| `--base-url <url>` | Public site base URL (trailing `/` normalized automatically; falls back to `UK_EXPORT_BASE_URL` env var). Emits full absolute URLs for `og:image`, `twitter:image`, `og:url`, and `<link rel="canonical">`. When unset, omits `og:url`/`canonical` and emits relative `og:image`. |
| `--description <text>` | Site/game description (`description` / `og:description` / `twitter:description`). Auto-generates a default description based on title or game count when omitted. |
| `--pad` | Enables the on-screen virtual gamepad by default (overrides `config(pad: false)`). |
| `--release` | Prefers/builds release `uk.wasm` for smaller download size (official release binaries already bundle release `uk.wasm`, so this works without Rust regardless of `--release`). |
| `--portal-script <path>` | Copies a JS file into `output_dir/` and injects `<script src="..."></script>` before `</body>` in multi-game portal `index.html` (repeatable; filename collisions are disambiguated like `name_2.js`). |
| `--portal-css <path>` | Copies a CSS file into `output_dir/` and injects `<link rel="stylesheet" href="...">` before `</head>` in multi-game portal `index.html` (repeatable; collisions disambiguated safely). |

### 5.2 `uk.wasm` Runtime Resolution Priority & Environment Variables

`uk browser` and `uk export web` (including with `--release`) resolve `uk.wasm` in the following priority order:

1. **`UK_WASM_PATH` environment variable** (highest override; fails immediately without fallback if the specified file does not exist)
2. **Side-by-side `<exe_dir>/uk.wasm`** next to the `uk` executable (used regardless of `--release`)
3. **Compressed `uk.wasm` embedded in the binary** (official release binaries, or source builds compiled with `UK_EMBED_WASM_PATH`)
4. **Local source-tree build cache & automatic `cargo build --target wasm32-unknown-unknown`** (only in source-build environments without 1–3; automatically rebuilds if older than `src/**/*.rs` or `Cargo.toml`)

### 5.3 Multi-Game Portal Metadata (`data-save-key` / `data-slug` / `games.json`)

Multi-game exports emit the following attributes and metadata so custom portal JS/CSS can inspect games and browser `localStorage` saves generically:

* **`data-*` attributes on each game card (`<a class="card">`)**:
  * `data-slug="<slug>"`: Unique slug for each game (always present).
  * `data-save-key="usakame_save:<save_id>:<save_salt>"`: Present only when both `save_id` and `save_salt` are set in `config(...)`. Generated with the exact same sanitization rules as the WASM runtime so `localStorage.getItem(card.dataset.saveKey)` reads the save JSON directly (attribute omitted if unset).
* **`output_dir/play/<slug>.html`**:
  Per-game static player page with dedicated OGP / Twitter Card meta tags (title, description, thumbnail), sharing root `../uk.wasm` and `../mq_js_bundle.js` (portal cards link to `play/<slug>.html`). Root `play.html` (`?game=games/<slug>.bin...`) is also emitted for backward compatibility.
* **`output_dir/games.json`**:
  JSON array summarizing metadata for all exported games:

```json
[
  {
    "slug": "alpha",
    "title": "Alpha Quest",
    "filename": "alpha.rb",
    "url": "play/alpha.html",
    "thumb": "thumbs/alpha.png",
    "width": 480,
    "height": 270,
    "save_key": "usakame_save:alpha_1:v1_0"
  }
]
```

> `thumb` and `save_key` are `null` when unavailable. The engine imposes no schema on keys inside the save JSON, so portal progress badges, clear marks, or high-score aggregations can be freely customized via `--portal-script` / `--portal-css`.
