---
title: "Step 4: Sound, BGM, UI & Save Data"
description: Add built-in preset SFX, a synth-recipe @SFX, 4-channel MML @MUSIC, a title screen, and persistent high-score saving with save_set / save_get.
sourceSha256: 0aa233097d44b010d61f93fe05e61ed6909342530edfac1117dd84a8f424c720
---

# Step 4: Sound, BGM, UI & Save Data

Time to complete the game! In this step we add sound effects, a 4-channel chiptune BGM, a title screen, stage-clear and game-over states, and persistent high-score saving inside `game.rb`.

## 1. Initialize Save Configuration

Using `save_set` / `save_get` requires both `save_id` and `save_salt` in `config(...)`. You can add them automatically to any existing script with:

```bash
uk save-init game.rb
```

In this tutorial, we include `save_id: "carrot_dash", save_salt: "v1_0001"` directly in the finished script below.

## 2. Write the Complete Game

Update `game.rb` to the finished version:

```ruby
config(
  width: 256,
  height: 192,
  scale: 2.0,
  title: "Carrot Dash",
  save_id: "carrot_dash",
  save_salt: "v1_0001"
)

class TitleScene
  def initialize
    @best = save_get(:high_score, 0)
    @t = 0
  end

  def update
    @t += 1
    if btnp(1)
      sfx(:confirm)
      run GameScene.new
    end
  end

  def draw
    cls(1)
    bg(:mountain, dim: 0.45, scroll_x: @t * 0.3, mirror_x: true)
    spr(spr_id(:hero, (@t / 12) % 2), 120, 48)
    print_text("CARROT DASH", 128, 76, 10, 16, 1.0, :center, 0)
    print_text("BEST: #{@best}", 128, 104, 7, 8, 1.0, :center, 0)
    if (@t % 40) < 30
      print_text("PRESS Z TO START", 128, 132, 11, 8, 1.0, :center, 0)
    end
    print_text("ARROWS: MOVE / Z: JUMP / X: DASH", 128, 168, 6, 8, 1.0, :center, 0)
  end
end

class GameScene
  def initialize
    @x = 32.0
    @y = 144.0
    @vx = 0.0
    @vy = 0.0
    @flip = false
    @on_ground = false
    @dash_timer = 0
    @tick = 0
    @cam_x = 0.0
    @score = 0
    @best = save_get(:high_score, 0)
    @state = :play
    @coins = map_objects(:coin).map { |o| { x: o[:x].to_f, y: o[:y].to_f, got: false } }
    @enemies = map_objects(:enemy).map { |o| { x: o[:x].to_f, y: o[:y].to_f, vx: -1.0 } }
    music(:bgm_main, true, 0.5)
  end

  def solid_at?(px, py)
    !mget((px / 16).floor, (py / 16).floor).nil?
  end

  def solid_box?(x, y)
    solid_at?(x + 2, y + 2) || solid_at?(x + 13, y + 2) ||
      solid_at?(x + 2, y + 15) || solid_at?(x + 13, y + 15)
  end

  def update_score_best
    if @score > @best
      @best = @score
      save_set(:high_score, @best)
    end
  end

  def update
    if @state != :play
      if btnp(1)
        sfx(:confirm)
        run GameScene.new
      end
      return
    end

    @dash_timer -= 1 if @dash_timer > 0
    if btnp(2) && @dash_timer == 0
      @dash_timer = 10
      sfx(:dash)
    end

    spd = @dash_timer > 0 ? 3.8 : 2.2
    @vx = 0.0
    if btn(:left)
      @vx = -spd
      @flip = true
    elsif btn(:right)
      @vx = spd
      @flip = false
    end

    if btnp(1) && @on_ground
      @vy = -5.4
      @on_ground = false
      sfx(:jump)
    end

    @vy = (@vy + 0.28).clamp(-6.0, 6.0)

    nx = @x + @vx
    @x = nx unless solid_box?(nx, @y)

    ny = @y + @vy
    if solid_box?(@x, ny)
      if @vy > 0
        @y = (((ny + 15) / 16).floor * 16 - 16).to_f
        @on_ground = true
      end
      @vy = 0.0
    else
      @y = ny
      @on_ground = false
    end

    @tick += 1 if @vx != 0.0

    @coins.each do |c|
      next if c[:got]
      if (c[:x] - @x).abs < 12 && (c[:y] - @y).abs < 12
        c[:got] = true
        @score += 100
        sfx(:coin)
        update_score_best
      end
    end

    if @coins.all? { |c| c[:got] }
      @state = :clear
      stop_music
      sfx(:clear)
      return
    end

    @enemies.each do |e|
      enx = e[:x] + e[:vx]
      if solid_box?(enx, e[:y]) || !solid_at?(enx + (e[:vx] > 0 ? 14 : 1), e[:y] + 18)
        e[:vx] = -e[:vx]
      else
        e[:x] = enx
      end

      if (e[:x] - @x).abs < 11 && (e[:y] - @y).abs < 11
        @state = :over
        stop_music
        sfx(:gameover)
        return
      end
    end

    mw = map_size[0] * 16
    @cam_x = (@x - 120.0).clamp(0.0, [mw - 256, 0].max.to_f)
  end

  def draw
    cls(1)
    bg(:mountain, dim: 0.35, scroll_x: @cam_x * 0.25, mirror_x: true)

    camera(@cam_x.to_i, 0)
    map(0, 0, 0, 0)

    @coins.each { |c| spr(:coin, c[:x], c[:y]) unless c[:got] }
    @enemies.each { |e| spr(:enemy, e[:x], e[:y], e[:vx] > 0) }

    frame = @vx != 0.0 ? (@tick / 6) % 2 : 0
    spr(spr_id(:hero, frame), @x, @y, @flip)

    camera(0, 0)
    print_text("SCORE: #{@score}", 8, 8, 10, 8, 1.0, :left, 0)
    print_text("BEST: #{@best}", 248, 8, 7, 8, 1.0, :right, 0)

    if @state == :clear
      rectfill(44, 68, 168, 56, 0, 0.8)
      rect(44, 68, 168, 56, 10)
      print_text("STAGE CLEAR!", 128, 80, 10, 8, 1.0, :center)
      print_text("PRESS Z TO RETRY", 128, 104, 7, 8, 1.0, :center)
    elsif @state == :over
      rectfill(44, 68, 168, 56, 0, 0.8)
      rect(44, 68, 168, 56, 8)
      print_text("GAME OVER", 128, 80, 8, 8, 1.0, :center)
      print_text("PRESS Z TO RETRY", 128, 104, 7, 8, 1.0, :center)
    end
  end
end

run TitleScene.new

__END__
@PALETTE 1
0: #181425
7: #FFF8F0
E: #FF88B0
9: #FF9933
B: #38CC66

@SPRITE :hero pal:1
.....00..00.....
....070..070....
....07E..07E....
....07700770....
...0777777770...
...0707777070...
...0777EE7770...
....07777770....
...0999999990...
..0799B99B9970..
..00.099990.00..
.....077770.....
....07700770....
....070..070....
....000..000....
................
---
.....00..00.....
....070..070....
....07E..07E....
....07700770....
...0777777770...
...0707777070...
...0777EE7770...
....07777770....
...0999999990...
..0799B99B9970..
..00.099990.00..
.....077770.....
...0770..0770...
..070......070..
..000......000..
................

@SPRITE :wall 🧱
@SPRITE :grass 🟩
@SPRITE :coin 🥕
@SPRITE :enemy 🐢

@SFX :dash
wave:square freq:330->660 dur:0.10 env:decay vol:0.7

@MUSIC :bgm_main
ch0 wave=pulse12  vol=4 T136 L8 O5 c e g > c < g e d g
ch1 wave=square   vol=3 T136 L4 O4 c e d g
ch2 wave=triangle vol=5 T136 L4 O3 c g d g
ch3 wave=noise    vol=2 T136 L8 O4 c r c r c r c r

@MAP 0 0
W = :wall
G = :grass

W......................W
W......................W
W......................W
W......................W
W......................W
W......................W
W.........GGG..........W
W......................W
W....GGG.......GGG.....W
W......................W
GGGGGGGGGGGGGGGGGGGGGGGG
WWWWWWWWWWWWWWWWWWWWWWWW

@OBJECTS
coin 80 112
coin 160 80
coin 240 112
coin 320 144
enemy 192 144
enemy 288 144
```

![Step 4 title screen](/images/tutorial/step4_title.png)
![Step 4 gameplay screen](/images/tutorial/step4_play.png)

## 3. How It Works

### Preset SFX, Synth Recipes & 4-Channel MML

- **Built-in Presets**: `sfx(:jump)`, `sfx(:coin)`, `sfx(:confirm)`, `sfx(:clear)`, and `sfx(:gameover)` play right out of the box with zero definitions.
- **Synth Recipes (`@SFX :dash`)**: Write `wave:square freq:330->660 dur:0.10 env:decay vol:0.7` to control waveform, pitch sweep, duration, and envelope. When a custom `@SFX` shares a name with a built-in preset, your custom sound takes precedence.
- **4-Channel MML (`@MUSIC :bgm_main`)**: Arrange melody, harmony, bass, and noise drums across `ch0`–`ch3`, then loop with `music(:bgm_main, true, 0.5)`.

Run `uk sfx game.rb --check-only -q` to verify automatically that no tracks are silent, clipping, or misaligned across channels, and run `uk sfx game.rb :bgm_main -s` to render a piano-roll image:

![4-channel piano roll of @MUSIC :bgm_main rendered by uk sfx](/images/tutorial/step4_sfx.png)

### `print_text` Takes Positional Arguments

To avoid per-frame Hash allocation overhead, `print_text` takes **positional arguments only**:

```ruby
# (text, x, y, col, size, alpha, align, outline, shadow)
print_text("CARROT DASH", 128, 76, 10, 16, 1.0, :center, 0)
```

Passing `16` as the 5th argument selects the 16px Shinonome Gothic font, `:center` centers the text at `x = 128`, and `0` adds a crisp black outline.

### Pre-Release Automated Checks

If both commands below pass with zero warnings, your syntax, runtime execution, UI bounds, asset usage, and audio quality are all verified:

```bash
uk check game.rb --strict -g --frames 120
uk sfx game.rb --check-only -q
```

In the final step, we'll publish `game.rb` to the web and build a standalone desktop executable.

→ [Step 5: Export to Web & Desktop](/en/tutorial/step5-export-and-publish)
