---
title: "Step 2: Pixel Art & Animation"
description: Define a custom @PALETTE and multi-frame @SPRITE animation after __END__, and inspect or edit sprites live with uk preview and uk edit.
sourceSha256: 07a7d783a756736edd8e1b87398dba7651ce82c8d59839214f269b07cd7d688b
---

# Step 2: Pixel Art & Animation

Built-in emoji are great for prototyping, and when you're ready for an original hero with animation frames, define your pixel art right at the bottom of `game.rb` after `__END__`.

## 1. Add a Custom Palette and 2-Frame Walk Cycle

Replace `game.rb` with the code below and save. If `uk run` is still open, hot reload updates the window automatically!

```ruby
config(width: 256, height: 192, scale: 2.0, title: "Carrot Dash - Step 2")

class GameScene
  def initialize
    @x = 120.0
    @y = 88.0
    @flip = false
    @dash_timer = 0
    @tick = 0
    @moving = false
  end

  def update
    speed = @dash_timer > 0 ? 4.0 : 2.0
    @dash_timer -= 1 if @dash_timer > 0
    @moving = false

    if btn(:left)
      @x -= speed
      @flip = true
      @moving = true
    end
    if btn(:right)
      @x += speed
      @flip = false
      @moving = true
    end
    if btn(:up)
      @y -= speed
      @moving = true
    end
    if btn(:down)
      @y += speed
      @moving = true
    end

    @dash_timer = 10 if btnp(1)
    @tick += 1 if @moving

    @x = @x.clamp(0.0, 240.0)
    @y = @y.clamp(0.0, 176.0)
  end

  def draw
    cls(1)
    frame = @moving ? (@tick / 6) % 2 : 0
    spr(spr_id(:hero, frame), @x, @y, @flip)
    print_text("ARROWS: MOVE / Z: DASH", 8, 8, 7)
  end
end

run GameScene.new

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
```

![Step 2 running screenshot](/images/tutorial/step2.png)

## 2. How It Works

### Pinpoint Color Overrides with `@PALETTE 1`

Palette `0` is reserved for the immutable standard 16-color palette (PICO-8 compatible). Defining `@PALETTE 1` (or any ID `>= 1`) lets you override only the specific hex indices (`0`–`F`) you want using `#RRGGBB`, while every untouched index inherits from the standard palette.

### `@SPRITE :hero pal:1` and `---` Animation Frames

Giving `@SPRITE` a symbol name `:hero` and `pal:1` automatically packs it into a free slot using palette 1. Each character represents one pixel: `.` is transparent, and `0`–`F` index into the palette.

Separating frames with `---` registers a multi-frame animation that you can switch between in Ruby via `spr_id(:hero, frame)`.

## 3. Preview and Edit with `uk preview` and `uk edit`

When iterating on text pixel art, open the live preview in a second terminal so every save refreshes immediately:

```bash
uk preview game.rb
```

![Sprite sheet preview rendered by uk spr](/images/tutorial/step2_spr.png)

Prefer drawing pixels with your mouse? Launch the built-in sprite editor:

```bash
uk edit game.rb
```

`uk edit` edits `game.rb` directly and performs non-destructive saves, updating only the selected `@SPRITE` block inside `__END__` without touching your Ruby code or other asset sections.

Next, we'll build a side-scrolling stage with tilemaps, collisions, and a parallax background.

→ [Step 3: Tilemaps & Parallax Backgrounds](/en/tutorial/step3-tilemap-and-camera)
