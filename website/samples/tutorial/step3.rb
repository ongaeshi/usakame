config(width: 256, height: 192, scale: 2.0, title: "Carrot Dash - Step 3")

class GameScene
  def initialize
    @x = 32.0
    @y = 112.0
    @vx = 0.0
    @vy = 0.0
    @flip = false
    @on_ground = false
    @tick = 0
    @cam_x = 0.0
    @score = 0

    @coins = map_objects(:coin).map { |o| { x: o[:x].to_f, y: o[:y].to_f, got: false } }
    @enemies = map_objects(:enemy).map { |o| { x: o[:x].to_f, y: o[:y].to_f, vx: -1.0 } }
  end

  def solid_at?(px, py)
    tx = (px / 16).floor
    ty = (py / 16).floor
    !mget(tx, ty).nil?
  end

  def solid_box?(x, y)
    solid_at?(x + 2, y + 2) || solid_at?(x + 13, y + 2) ||
      solid_at?(x + 2, y + 15) || solid_at?(x + 13, y + 15)
  end

  def update
    @vx = 0.0
    if btn(:left)
      @vx = -2.2
      @flip = true
    elsif btn(:right)
      @vx = 2.2
      @flip = false
    end

    if btnp(1) && @on_ground
      @vy = -5.4
      @on_ground = false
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
      end
    end

    @enemies.each do |e|
      enx = e[:x] + e[:vx]
      if solid_box?(enx, e[:y]) || !solid_at?(enx + (e[:vx] > 0 ? 14 : 1), e[:y] + 18)
        e[:vx] = -e[:vx]
      else
        e[:x] = enx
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

@SPRITE :wall 🧱
@SPRITE :grass 🟩
@SPRITE :coin 🥕
@SPRITE :enemy 🐢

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
