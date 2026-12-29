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
