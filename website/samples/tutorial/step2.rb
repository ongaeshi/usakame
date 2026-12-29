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
