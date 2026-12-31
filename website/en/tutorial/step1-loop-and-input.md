---
title: "Step 1: Minimal Game Loop & Input"
description: Set up config, a class-based scene with run, built-in emoji sprites with spr, and btn / btnp controls to move your first character.
sourceSha256: 9f90ed2a0e1ca9c3990397f7a470ff68e5019dc7884790c2b0cc947b336bd4e9
---

# Step 1: Minimal Game Loop & Input

In this first step, we configure the virtual screen resolution and move a built-in pixel-art emoji rabbit (`🐰`) using directional keys and a dash button.

## 1. Write the Code

Create `game.rb` in your working folder with the following code:

```ruby
config(width: 256, height: 192, scale: 2.0, title: "Carrot Dash - Step 1")

class GameScene
  def initialize
    @x = 120.0
    @y = 88.0
    @flip = false
    @dash_timer = 0
  end

  def update
    speed = @dash_timer > 0 ? 4.0 : 2.0
    @dash_timer -= 1 if @dash_timer > 0

    if btn(:left)
      @x -= speed
      @flip = true
    end
    if btn(:right)
      @x += speed
      @flip = false
    end
    @y -= speed if btn(:up)
    @y += speed if btn(:down)

    @dash_timer = 10 if btnp(1)

    @x = @x.clamp(0.0, 240.0)
    @y = @y.clamp(0.0, 176.0)
  end

  def draw
    cls(1)
    spr("🐰", @x, @y, @flip)
    print_text("ARROWS: MOVE / Z: DASH", 8, 8, 7)
  end
end

run GameScene.new
```

## 2. Run It

Run the following command in your terminal:

```bash
uk run game.rb
```

A dark-blue window opens with your rabbit. Move in all four directions with the arrow keys and press `Z` for a short dash!

![Step 1 running screenshot](/images/tutorial/step1.png)

## 3. How It Works

### `config(...)` and Class-Based Scenes (`run`)

At the top, `config` sets the virtual screen resolution (`256 × 192`) and initial window scale (`2.0` → `512 × 384` pixels).

Calling `run GameScene.new` tells the engine to invoke `update` (game logic) and `draw` (rendering) on that object 60 times per second. You don't need to inherit from any base class—any Ruby object with `update` and `draw` works as a scene.

### `btn` vs. `btnp`

Usakame offers two input queries: `btn` returns `true` continuously while held, while `btnp` returns `true` only on the frame newly pressed.

- Directions use the symbols `:left`, `:right`, `:up`, and `:down`. Because movement should respond while held, we use `btn`.
- Action buttons use integers `1` (keyboard `Z` / gamepad South button) and `2` (keyboard `X` / gamepad East button). Because a dash should trigger once per press, we use `btnp(1)`.

### Fast Prototyping with Built-in Emoji

Passing an emoji string directly to `spr("🐰", @x, @y, @flip)` renders from the engine's built-in 1,400-icon `16 × 16` pixel-art emoji atlas. Passing `true` as the 4th argument `@flip` flips the sprite horizontally.

In the next step, we replace the emoji with custom pixel art and a 2-frame walk cycle.

→ [Step 2: Pixel Art & Animation](/en/tutorial/step2-sprites-and-animation)
