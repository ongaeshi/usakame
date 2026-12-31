<!-- source-sha256: 8619ae7d54b56fa3bd5e81cf0f78b56cb811648ea129b4e8a57ecd2d8446f629 -->
# 🐰 usakame (Usakame) 🐢

🌐 **日本語**: **[README.md](README.md)** | **[Official Website & Docs (English)](https://usakame.ongaeshi.me/en/)**

- 🌐 **Official Website, Tutorials & API Docs**: **[https://usakame.ongaeshi.me/en/](https://usakame.ongaeshi.me/en/)**
- 🎮 **Browser Game Portal (80+ playable games)**: **[https://usakame-games.ongaeshi.me/](https://usakame-games.ongaeshi.me/)**

**Usakame** is a game engine where you write game logic in Ruby (mruby) and bundle every asset—sprites, tilemaps, sound effects, and BGM—into a **self-contained single-file script**.

Built with Rust (`macroquad` + `mrubyedge`), Usakame provides everything through a single CLI binary `uk`: fast hot-reload development on native desktops (Windows / macOS / Linux), WebAssembly browser execution, static web export, and standalone single-binary builds.

---

## ✨ Features

- **Self-Contained Single-File Scripts**:
  - Embed pixel-art sprites, tilemaps, sound effects, and BGM directly as text or Base64 after `__END__` in your script.
  - Share or run a single `.rb` file and the entire game works out of the box.
- **Retro-Modern Spec**:
  - **Virtual Resolution**: `256x256` pixels by default (configurable via `config` to any resolution and window scale; resizable with aspect-ratio preservation).
  - **Color Palettes**: Standard 16-color palette (PICO-8 compatible) + custom palettes (`@PALETTE` / `pal_bank`), palette swapping (`pal`), transparency (`palt`), translucency (`alpha`), and blend modes (`blend`).
  - **Japanese Fonts & Emoji**: Built-in Misaki Gothic (8x8), Shinonome Gothic (16x16), and a downscaled 16x16 pixel-art Twemoji sprite atlas.
- **Retro Sound System**:
  - **Built-in 8-bit Software Synth**: **9 waveforms** — square, pulse (25% / 12.5%), triangle, sawtooth, noise, organ, phaser, and sine.
  - **Text Notation**: Hand-editable synth recipes (`wave:square freq:440->880 dur:0.15 env:decay`) and MML / note sequences (`T140 L8 O4 c e g > c`).
  - **Preset Sound Effects**: Play classic retro SEs in one line, such as `sfx(:jump)` or `sfx(:coin)`.
  - **Pattern-Sequencer BGM**: Multi-track simultaneous playback (`ch0`–`ch3`) with automatic looping via `@MUSIC`.
  - **External Audio Embedding**: Embed Base64 audio files with `@WAV` / `@OGG`.
- **Ultra-Fast Hot Reload**:
  - `uk run` detects file saves immediately and reloads code, graphics, and sound while preserving the active scene instance and global variables (`$x`, `$y`, `$hp`, etc.).
  - Currently playing BGM continues seamlessly unless its track definition changes.
- **Multi-Target Deployment**:
  - Native desktop execution (`uk run`)
  - Standalone single executable builds (`uk build`)
  - Local browser server with live reload (`uk browser`)
  - Static HTML / WASM site and multi-game portal export (`uk export web`)
- **AI Agent Autonomous Development Foundation**:
  - Headless parallel multi-seed verification (`uk check --seeds --jobs auto --no-draw --stats --stop-on-event`), built-in invariant hooks (`uk_verify_once` / `uk_verify` / `check_balance`), event-triggered contact-sheet captures (`--capture-on --strip`), and bundled workflow skills (`usakame-gamedev`).
  - See **[docs/en/autonomous_gamedev.md](docs/en/autonomous_gamedev.md)** for details.

---

## 🚀 Quick Start

### Requirements
- **Using official prebuilt binaries (`uk` / `uk.exe`)**: **No extra tools or runtimes required.** Official binaries bundle a compressed release build of `uk.wasm`, so `uk run`, `uk browser`, `uk export web`, and `uk build` all work standalone without installing Rust or `wasm32-unknown-unknown`.
- **Only when building the Usakame engine itself from source**:
  - Rust 1.85+ (2024 edition)
  - (For browser execution / Web export on a source build) `rustup target add wasm32-unknown-unknown`

### Install (One-Liner / GitHub Releases)

You can install prebuilt stable binaries (`v1.0.0`) for your OS without setting up a Rust toolchain via the official installer or GitHub Releases.

#### One-Liner Install (Recommended)

**Windows (PowerShell)**:
```powershell
irm https://usakame.ongaeshi.me/install.ps1 | iex
```

**macOS (Apple Silicon) / Linux (x64)**:
```sh
curl -fsSL https://usakame.ongaeshi.me/install.sh | sh
```

By default, the installer fetches the stable `v1.0.0` release. You can optionally set `UK_VERSION` (e.g., `UK_VERSION=v1.0.0`) to install another release tag, or `UK_INSTALL_DIR` to customize the installation directory.

#### Manual Download (GitHub Releases)

- 📦 **[Download from GitHub Releases (v1.0.0)](https://github.com/ongaeshi/usakame/releases/tag/v1.0.0)**
  - **Windows (x64)**: [`uk-windows-x86_64.zip`](https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-windows-x86_64.zip)
  - **macOS (Apple Silicon)**: [`uk-macos-arm64.tar.gz`](https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-macos-arm64.tar.gz)
  - **Linux (x64)**: [`uk-linux-x86_64.tar.gz`](https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-linux-x86_64.tar.gz)

Extract the archive and place `uk` (or `uk.exe` on Windows) in a directory on your `PATH`.

> To try the bleeding-edge development build (Nightly), use [Latest Development Build](https://github.com/ongaeshi/usakame/releases/tag/latest) (or set `UK_VERSION=latest` when running the installer).

### Build & Install from Source
```bash
cargo build --release
# Place the generated target/release/uk somewhere on your PATH
```

To embed a compressed `uk.wasm` inside your native binary just like the official release builds, build `uk.wasm` for `wasm32-unknown-unknown` first and pass its path via `UK_EMBED_WASM_PATH` (when unset, the embedded buffer stays empty so regular dev builds have zero overhead; it is automatically ignored when targeting `wasm32`):

```bash
cargo build --release --target wasm32-unknown-unknown --bin uk
UK_EMBED_WASM_PATH=target/wasm32-unknown-unknown/release/uk.wasm cargo build --release
```

### Create a New Project (`uk new`) & Run
```bash
# 1. Create a new project (also generates AGENTS.md & docs/ for AI agents)
uk new myapp
cd myapp

# 2. Run the game (with hot reload)
uk run

# 3. Launch the integrated live preview (SPR / SFX / MAP) or built-in sprite editor
uk preview game.rb
uk edit game.rb

# 4. Create a project with options
uk new myapp --split          # Split game.rb and game.spr / game.map / game.sfx
uk new myapp --with-refs      # Extract all example scripts into refs/examples/ (great reference for AI)
uk new myapp --minimal        # Minimal setup without AGENTS.md or docs/
uk new myapp -t demo          # Start from an example inside examples/

# 5. 🤖 One-shot LLM prototype generation (with automatic compile, 60-frame check & self-repair)
# Set GEMINI_API_KEY (or OPENAI_API_KEY / ANTHROPIC_API_KEY) and run:
uk new moon_rabbit -p "An action game where a rabbit pounds mochi on the moon while dodging meteors"

# 6. 🤖 Fast headless verification (syntax + 60-frame runtime check, supports gacha key mashing)
uk check game.rb
uk check game.rb -g --frames 120   # -g (--gacha) simulates directional/button mashing

# 7. Extract bundled sample games into any directory (similar to Pyxel's copy_examples)
uk examples ./examples

# 8. Update AGENTS.md and docs/ in an existing project to the latest version
uk update-docs

# 9. Run in the browser (with automatic Server-Sent Events live reload)
uk browser game.rb

# 10. Export as a static website / multi-game portal (ready to publish on GitHub Pages, etc.)
uk export web dist/ game.rb --release

# 11. Build a standalone single executable
uk build game.rb -o my_game.exe

# 12. Initialize persistent save config / output third-party license notices
uk save-init game.rb
uk licenses -o THIRD_PARTY_NOTICES.txt
```

---

## 🎵 Sound System Specification

### 1. Ruby Playback API
| Method | Description |
|---|---|
| `sfx(id_or_spec, channel = -1, volume = 1.0, pitch = 1.0)` | Plays a sound effect. Accepts an integer ID or symbol name from `@SFX` (e.g., `:explode`), a built-in preset (`:jump`, etc.), or an inline string (synth recipe `"wave:square freq:440->880 dur:0.15 env:decay"` or MML). `channel = -1` auto-allocates from 8 channels; `pitch` scales playback pitch (`0.25..4.0`). |
| `tone(freq, dur = 0.1, wave = :square, vol = 0.5, slide = 0.0)` | Directly plays a single tone with frequency (Hz), duration (seconds), waveform, volume, and pitch slide. |
| `stop_sfx(channel = -1)` | Stops sound effects (`channel = -1` stops all channels). |
| `music(id_or_name, loop = true, volume = 1.0)` | Plays BGM defined in `@MUSIC` (integer ID or symbol name such as `:bgm_main`). Pass `nil` or `-1` to stop. |
| `stop_music()` | Stops currently playing BGM. |
| `master_vol(v = nil)` / `sfx_vol(v = nil)` / `music_vol(v = nil)` | Gets or sets master, SFX, and BGM volume (`0.0..=1.0`). Returns the current value as a `Float` when called with no arguments. |

### 2. Built-in Sound Effect Presets (`:preset`)
Trigger crisp retro sound effects immediately without designing waveforms from scratch:
- `:jump` : Rising jump sound
- `:coin` / `:pickup` : Coin / item pickup chime
- `:laser` / `:shoot` : Laser / shot fire sound
- `:explode` / `:explosion` / `:boom` : Explosion / deep noise rumble
- `:hit` / `:damage` / `:hurt` : Impact / damage sound
- `:powerup` : Power-up arpeggio
- `:select` / `:blip` / `:cursor` : UI selection / cursor move
- `:confirm` / `:ok` / `:decide` : Confirm sound
- `:cancel` / `:back` / `:no` : Cancel sound
- `:click` : Ultra-short percussive click
- `:slash` / `:sword` / `:swing` / `:cut` : Sword slash / swing
- `:splash` / `:water` / `:bubble` : Water splash / bubble
- `:clear` / `:win` / `:victory` / `:stage_clear` : Stage clear / victory jingle
- `:gameover` / `:lose` : Defeat / game-over descending chord
- `:heal` / `:recover` / `:potion` : Recovery / heal chime
- `:miss` / `:error` / `:ng` / `:buzzer` : Miss / buzzer sound
- `:pause` : Pause sound
- `:dash` / `:boost` / `:warp` : Dash / warp sound
- `:bell` / `:chime` / `:ring` : Bell / chime sound
- `:step` / `:walk` / `:footstep` : Footstep sound

You can also adjust pitch (`sfx(:coin, -1, 1.0, 1.25)`) or tweak inline:
```ruby
sfx("jump pitch=1.5")
sfx("wave:square freq:440->880 dur:0.15 env:decay")
```

### 3. Resource Definitions (after `__END__`)

#### ① `@SFX <id_or_symbol>` (Sound Effects & Phrases)
Define sound effects by integer ID or named symbol (such as `@SFX :explode`):

```ruby
__END__
# Synth recipe notation (Key-Value)
@SFX :laser
wave:square freq:880->220 dur:0.12 env:decay vol:0.8

# MML / note sequence notation (multi-line or single-line)
@SFX :fanfare
wave=pulse speed=4
c3 e3 g3 c4 g3 e3 c3:fade

@SFX 1 wave=pulse speed=3 c2 c4:slide

# Named definition customizing a built-in preset
@SFX :high_jump :jump pitch=1.2 speed=1.0
```

- **Waveforms (`wave:` / `wave=`)**: All 9 waveforms — `square`, `pulse` (25% duty), `pulse12` (12.5% duty), `triangle` / `tri`, `saw`, `noise`, `organ`, `phaser`, `sine`.
- **Synth recipe fields**: `wave:`, `freq:` (single frequency or `440->880` sweep), `dur:` (seconds or `150ms`), `env:` (`decay`, `attack`, `flat`, `punch`, `drop`, `vibrato`, `arp`), `vol:`, `slide:`.
- **MML note effects**: `:fade` (decay), `:slide` (portamento from previous note), `:vib` (vibrato), `:drop` (rapid pitch drop), `:arp` (fast arpeggio).

#### ② `@MUSIC <id_or_symbol>` (BGM & Pattern Sequencer)
**Multi-track MML notation**:
```ruby
@MUSIC :bgm_main
ch0 wave=square vol=4 T140 L8 O4 c e g > c < g e c e
ch1 wave=tri    vol=6 T140 L4 O3 c c g g
ch2 wave=noise  vol=2 T140 L8 O2 c r >>> c r <<<
```
- `T<bpm>`: Tempo in BPM
- `L<len>`: Default note length (`4` = quarter note, `8` = eighth note, etc.)
- `O<oct>` / `<` / `>`: Octave setting and octave down/up

**Tracker-style pattern notation**:
You can also list `@SFX` IDs to play simultaneously on each channel per row (`.` or `-` for rest):
```ruby
@MUSIC 1
# ch0 ch1 ch2 ch3
10  11  12  .
13  11  14  .
```

#### ③ `@WAV <id>` / `@OGG <id>` (Embedded External Audio)
Use `uk encode` to Base64-encode external `.wav` or `.ogg` files and embed them directly in your script.

---

## 🎨 Graphics & API Reference Overview

For full parameter specifications and every API method, see **[docs/en/api.md](docs/en/api.md)**. For the Ruby standard classes and methods available in mrubyedge, see **[docs/en/mrubyedge_api.md](docs/en/mrubyedge_api.md)**.

### Scene Management (Class-based / Top-level)
- `run(scene_obj, reset_state: true)` / `scene(...)` : Safely transitions at frame boundaries to any duck-typed object implementing `update` / `draw`.
- `current_scene` : Returns the currently active scene object.

### Drawing Primitives & State (Positional arguments, supports translucent `alpha`)
- `cls(col = 0, alpha = 1.0)` : Clears the screen or active surface (`cls(nil)` clears to full transparency).
- `pset(x, y, col = 7, alpha = 1.0)` : Draws a pixel.
- `line(x0, y0, x1, y1, col = 7, width = 1, alpha = 1.0)` / `polyline(points, col = 7, width = 1, alpha = 1.0)` : Lines and polylines.
- `rect(x, y, w, h, col = 7, width = 1, alpha = 1.0)` / `rectfill(x, y, w, h, col = 7, alpha = 1.0)` : Outlined and filled rectangles.
- `circ(x, y, r, col = 7, alpha = 1.0)` / `circfill(...)` : Outlined and filled circles (aliases `circle` / `circlefill`).
- `oval(x, y, rx, ry, col = 7, alpha = 1.0)` / `ovalfill(...)` : Outlined and filled ellipses (aliases `ellipse` / `ellipsefill`).
- `tri(...)` / `trifill(...)` / `quad(...)` / `quadfill(...)` / `poly(...)` / `polyfill(...)` : Triangles, quads, and polygons.
- `spr(id, x = 0, y = 0, flip_x = false, pal = nil, rotate = 0.0, scale = 1.0, alpha = 1.0)` : Draws a sprite (accepts integer ID, `:name` symbol, or built-in emoji string; `pal` performs a temporary palette swap).
- `spr_ex` / `spr_ext` / `spr_rot` : Extended sprite drawing with vertical flip (`flip_y`) and independent horizontal/vertical scale (`scale_x`, `scale_y`).
- `spr_clip(id, x, y, u, v, w, h, ...)` / `blt(...)` : Draws a clipped rectangle from a sprite or bank.
- `spr_id(name, frame = 0, loop = true)` : Resolves a slot ID from a named sprite and animation frame.
- `map([layer,] cel_x, cel_y, sx, sy, cel_w, cel_h)` / `map_use(:name)` / `map_reset` / `map_size` : Multi-layer, named `@MAP` tilemap drawing and management.
- `mget(cel_x, cel_y)` / `mset(cel_x, cel_y, val)` / `mdel(cel_x, cel_y)` / `mfind(tile)` / `map_objects(filter_type = nil)` (alias `objects`): Cell read/write/delete, tile search, and placed object lookup.
- `print_text(text, x, y, col = 7, size = nil, alpha = 1.0, align = :left, outline = nil, shadow = nil)` : Draws Japanese (Misaki / Shinonome) + ASCII + emoji text (with `text_width` / `text_height`).
- `camera(x = 0, y = 0)` / `clip(x, y, w, h)` / `blend(mode = :normal)` : Camera offset, clipping rectangle, and blend modes (`:normal` / `:add` / `:mul` / `:erase`).
- `pal(c0, c1)` / `palt(col, transparent)` / `pal_bank(id = 0)` / `spr_bank(id = 0)` / `map_bank(id = 0)` : Palette swapping, transparency, custom palettes (`@PALETTE`), and bank switching.

### High-Resolution & Parallax Backgrounds (`bg` / `@BG`)
- `bg(id_or_name, x = 0, y = 0, dim: 0.0, scroll_x: 0.0, loop_x: false, mirror_x: false, ...)` : Draws 8 built-in presets (`:sky`, `:mountain`, `:forest`, `:cave`, `:city`, `:space`, `:cyber`, `:training`) or external `@BG` images.

### Offscreen Rendering & Destructible Pixel Terrain (`Surface`)
- `create_surface(w, h, mode = :gpu)` / `free_surface(surf)` / `clear_surface(surf, col = nil)` / `render_to(surf) { ... }` / `draw_surface(surf, x, y, ...)` : Offscreen buffers for lightmaps, shadows, trails, and decals.
- `:pixel` mode queries: `pget(x, y)` / `surface_pget` / `surface_pset` / `surface_swap` / `surface_solid?` / `surface_circle_solid?` / `surface_raycast` / `surface_count`.

### Persistent Save Data (Desktop JSON / Web `localStorage`)
- Configure `config(save_id: "my_game", save_salt: "a3f8c21d")` (or run `uk save-init`), then persist high scores and progress with `save_set(key, val)` / `save_get(key, default = nil)` / `save_del` / `save_has?` / `save_keys` / `save_clear`.

### Input & System
- `btn(id, player = 0)` : Returns `true` while held (raises `ArgumentError` for undefined inputs).
  - Directional: `:left`, `:right`, `:up`, `:down` (arrow keys / gamepad)
  - Action buttons: `1` (`Z` / gamepad button 1), `2` (`X` / gamepad button 2)
  - Mouse: `:mouse_l` (left click), `:mouse_r` (right click), `:mouse_m` (middle click)
  - Full keyboard: `:tab`, `:ctrl`, `:shift`, `:alt`, `:space`, `:enter`, `:escape`, `:backspace`, `:del`, `:key_a`..`:key_z`, `:key_0`..`:key_9`, `:f1`..`:f12`, etc.
- `btnp(id, player = 0)` : Returns `true` only on the frame newly pressed (ideal for clicks and single-trigger actions).
- `gamepad_count` : Number of connected physical gamepads (`0..4`).
- `mouse_x` / `mouse_y` / `mouse_wheel` / `show_mouse(visible = true)` : Virtual-screen mouse coordinates and cursor visibility.
- `fps` / `wasm?` / `arg(key, default = nil)` / `restart` (alias `reset`) : Frame rate, WASM detection, runtime CLI arguments, and full restart.

### Debug Features & Shortcuts
- **`F3`**: Toggle the live **FPS** counter in the bottom-right corner at any time.
- **`F5` or `Ctrl+R` (macOS: `Cmd+R`)**: **Restart** the game from the beginning. While saving a file hot-reloads without discarding scene or variable state, this shortcut (or calling `restart`) resets everything cleanly.
- **`F8`**: **Reset GIF recording start point**. Clears the ring buffer and starts recording up to 10 seconds from that moment.
- **`F9` (or `Shift+F12`)**: **Save animated GIF**. Saves the last up to 10 seconds (or since pressing `F8`) as a 30 FPS animated GIF to `screenshots/screenshot_XXX.gif`.
- **`F12`**: **Take screenshot**. Saves a pixel-perfect PNG (scaled to the configured window scale) to `screenshots/screenshot_XXX.png`.

---

## 🖥️ Screen Resolution, Scale, Fonts & Save Config (`config`)

Call `config` at the top level of your script to customize virtual resolution, window scale, sprite scaling, default font size, palette, and save settings.

```ruby
config(
  width: 640,            # Virtual screen width in pixels (default: 256)
  height: 480,           # Virtual screen height in pixels (default: 256)
  scale: 1.5,            # Initial window display scale (default: 2.0)
  sprite_scale: 2.0,     # Global scaling factor for spr / map (default: 1.0)
  text_size: 16,         # Default font size (8 when omitted; 16 selects 16px Shinonome Gothic)
  title: "My Game",      # Window title
  show_fps: true,        # Always display FPS in the bottom-right (also toggleable via F3)
  palette: 0,            # Default color palette bank at startup (@PALETTE id, default: 0)
  save_id: "my_game",    # Game identifier for persistent saves (paired with save_salt)
  save_salt: "a3f8c21d"  # Collision prevention & save-version salt
)
```

### Font System (Misaki Font, Shinonome Gothic 16 & Twemoji)
- **8x8 Misaki Font**: Ultra-compact Kanji & Kana pixel font ideal for handheld-style or `256x256` screens (default).
- **16x16 Shinonome Gothic**: Crisp retro-PC 16x16 Kanji, Kana, and ASCII font (Public Domain) with JIS Level 1 & Level 2 built in.
- **16x16 Twemoji Emoji**: Emoji inside strings (🐰🐢⭐, etc.) automatically render inline at the matching text size.
- **Per-call size override**: Pass the size as a positional argument like `print_text("STATUS", x, y, col, 8)` to mix 8px and 16px text on the same screen.

### `sprite_scale`
- Setting `sprite_scale: 2.0` automatically renders `16x16` sprites and tilemaps at `32x32` pixels (the modern-retro style of games like *Stardew Valley* or *Enter the Gungeon*). Individual `spr` calls can still override the scale.

---

## 🎨 Development Workflow (Live Preview, Editor & Pack System)

Usakame combines the **simplicity of single-file distribution** with **ergonomic asset authoring and real-time previews**.

```
          [ Code Editor (VS Code) / AI Agent ]
                            │
                       Edit & Save
                            ▼
                         game.rb  ◄── [ Built-in Sprite Editor (uk edit) ]
             (+ optional game.spr / .map / .sfx)
                            │
            ┌───────────────┴───────────────┐
            ▼                               ▼
     [ uk run game.rb ]          [ uk preview game.rb ]
   (Auto-merge & Hot Reload)   (Integrated SPR / SFX / MAP Preview)
```

### 1. Integrated Live Preview (`uk preview` / `uk spr` / `uk sfx` / `uk map`)
- Running `uk preview game.rb` opens a hot-reloading preview window with **`SPR` / `SFX` / `MAP` tabs (`Ctrl+Tab`)**.
- Every time you save changes to code or text resources (`@SPRITE`, `@SFX`, `@MUSIC`, `@MAP`), the preview updates instantly; click **`[ > RUN ]`** in the header to launch the game directly.

### 2. Built-in Sprite Editor (`uk edit`)
- Use `uk edit game.rb` to draw and inspect `@SPRITE` pixel art visually in a GUI editor.
- Even on a single-file `game.rb`, `uk edit` performs **non-destructive in-place saves**, rewriting only the targeted `@SPRITE` block inside `__END__` without touching Ruby code or other sections (or saving to `.spr` in split mode).

### 3. Split Development & Single-File Packing (`uk pack` / `uk unpack`)
Even when assets are split across `.spr` / `.map` / `.sfx` files during development, `uk run` merges and hot-reloads them automatically. For distribution, you can pack everything back into one file at any time:
- **Pack**:
  ```bash
  uk pack game.rb -o my_game_packed.rb
  ```
  Merges external `.spr` / `.map` / `.sfx` resources after `__END__` into a distributable single-file script.
- **Unpack**:
  ```bash
  uk unpack my_game_packed.rb
  ```
  Safely extracts resources from a packed single-file script into `.spr` / `.map` / `.sfx` files.

---

## 🛠️ CLI Tool (`uk`)

```bash
# Run natively (multi-file external resources + hot reload)
uk run game.rb

# Launch integrated live asset preview (SPR / SFX / MAP tab switching)
uk preview game.rb

# Launch built-in sprite editor
uk edit game.rb

# Pack external resources into a single-file script
uk pack game.rb -o standalone_game.rb

# Unpack resources from a single-file script
uk unpack standalone_game.rb

# Generate a static HTML / WASM site or multi-game portal
uk export web dist/ game.rb --release

# Build a standalone single executable (no external assets required)
uk build game.rb -o my_game.exe

# Serve locally in a browser (with live reload)
uk browser game.rb

# Automatically append persistent save config (save_id / save_salt) to config(...)
uk save-init game.rb

# Output third-party license notices (THIRD_PARTY_NOTICES.txt)
uk licenses -o THIRD_PARTY_NOTICES.txt

# Encode external images (PNG) or audio (WAV/OGG) as Base64 resource blocks
uk encode my_icon.png --id 0
uk encode se.wav --id 10
```

---

## 📂 Sample Scripts

Usakame ships with practical game samples covering action, puzzle, and card genres, alongside visual effects, algorithms, and feature demos.

See **[examples/README.md](examples/README.md)** for the full catalog and usage notes.

```bash
# Extract the bundled sample collection
uk examples

# Run featured game samples
uk run examples/platformer.rb     # 2D side-scrolling platformer
uk run examples/rabbit_knight.rb  # Top-down action RPG
uk run examples/survivors.rb      # Bullet-heaven survivor
```

---

## 📜 License & Commercial Distribution

- **Engine**: **MIT License** (see [LICENSE](LICENSE)).
- **Your Games (`.rb` scripts & original assets)**:
  - You retain **100% copyright** over the `.rb` scripts and original assets (`@SPRITE`, `@MAP`, `@SFX`, `@MUSIC`, `@BG`, etc.) you create.
  - **Commercial and non-commercial use, paid sales (Steam / itch.io / BOOTH / GitHub Pages, etc.), modification, and redistribution are completely free**, with zero royalties or fees.
- **Distributing with the Runtime via `uk export web` / `uk build`**:
  - Exported web builds (`uk.wasm`) and standalone single executables include the MIT-licensed Usakame engine, Rust dependencies, the Twemoji emoji atlas (CC-BY 4.0), and built-in fonts.
  - Both `uk export web` and `uk build` automatically generate **`THIRD_PARTY_NOTICES.txt`** containing all required copyright and attribution notices (you can regenerate it anytime via `uk licenses -o THIRD_PARTY_NOTICES.txt`).
  - For web exports, publishing the output directory as-is satisfies attribution requirements; for standalone desktop binaries, simply ship the generated `THIRD_PARTY_NOTICES.txt` alongside your executable.
- **Third-Party & Bundled Asset Notices**: See **[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)** for full details.
  - [mrubyedge](https://github.com/mrubyedge/mrubyedge) — MIT License
  - [mruby-compiler2](https://github.com/hasumikin/mruby-compiler2) (HASUMI Hitoshi) — MIT License
  - [mruby-compiler2-sys](https://github.com/mruby/mruby-compiler2-sys) (Uchio Kondo) — MIT License
  - [Prism](https://github.com/ruby/prism) (Ruby Core Team) — MIT License
  - [macroquad](https://github.com/not-fl3/macroquad) / [miniquad](https://github.com/not-fl3/miniquad) — MIT OR Apache-2.0
  - [agentic-gamedev-skills](https://github.com/abagames/agentic-gamedev-skills) (abagames) — MIT License (adapted as the basis for the bundled `usakame-gamedev` skill)
  - Built-in Fonts:
    - Misaki Gothic 2nd (8x8): M+ FONTS License (Num Kadoma)
    - Shinonome Gothic (16x16 / 8x16): Public Domain (Yasuyuki Furukawa / `/efont/`)
  - Built-in Emoji: Twemoji (Copyright 2020 Twitter, Inc and other contributors, CC-BY 4.0 — adapted into a 16×16 RGB555 pixel atlas)
