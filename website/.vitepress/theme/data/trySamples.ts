export interface TrySample {
  id: string
  name: string
  nameEn: string
  description: string
  descriptionEn: string
  code: string
}

export const TRY_SAMPLES: TrySample[] = [
  {
    id: 'star-catch',
    name: '⭐ Star Catch（標準デモ）',
    nameEn: '⭐ Star Catch (Default Demo)',
    description: '2コマ歩行うさぎ・視差宇宙背景・効果音を1ファイルに収めた定番サンプル',
    descriptionEn: 'Classic single-file sample with a 2-frame walking rabbit, parallax space background, and SFX',
    code: `config(width: 256, height: 192, scale: 2.0, title: "Star Catch")

class StarCatch
  def initialize
    @px, @py, @flip, @score, @t = 120.0, 152.0, false, 0, 0
    @stars = []
    5.times { @stars << [rand(232) + 4, rand(120) - 120.0, 1.0 + rand * 1.2] }
  end

  def update
    @t += 1
    if btn(:left);  @px -= 2.5; @flip = true;  end
    if btn(:right); @px += 2.5; @flip = false; end
    @px = @px.clamp(0.0, 240.0)
    @stars.each do |s|
      s[1] += s[2]
      if (s[0] - @px).abs < 14 && (s[1] - @py).abs < 14
        @score += 10; sfx(:get); s[0] = rand(232) + 4; s[1] = -16.0
      elsif s[1] > 192
        s[0] = rand(232) + 4; s[1] = -16.0
      end
    end
  end

  def draw
    cls(1)
    bg(:space, dim: 0.35, scroll_x: @t * 0.2, loop_x: true)
    rectfill(0, 168, 256, 24, 3)
    @stars.each { |s| spr("⭐", s[0], s[1]) }
    spr(spr_id(:rabbit, (@t / 10) % 2), @px, @py, @flip)
    print_text("SCORE: #{@score}", 8, 8, 10, 8, 1.0, :left, 0)
    print_text("<- -> MOVE", 248, 8, 7, 8, 1.0, :right, 0)
  end
end

run StarCatch.new
__END__
@SFX :get
wave:square freq:523->1046 dur:0.10 env:decay vol:0.7

@SPRITE :rabbit
.....77..77.....
.....7E..7E.....
.....777777.....
....77777777....
....70777707....
....777EE777....
.....777777.....
....77777777....
...7777777777...
...77.7777.77...
......7777......
.....77..77.....
.....77..77.....
....77....77....
................
................
---
.....77..77.....
.....7E..7E.....
.....777777.....
....77777777....
....70777707....
....777EE777....
.....777777.....
....77777777....
...7777777777...
...77.7777.77...
......7777......
....77....77....
...77......77...
................
................
................
`,
  },
  {
    id: 'minimal-loop',
    name: '🌱 最小ループ（入門）',
    nameEn: '🌱 Minimal Loop (Starter)',
    description: 'update と draw だけの最小構成。矢印キーと Z ボタンで色と動きを変えられます',
    descriptionEn: 'Minimal update + draw starter. Move with arrow keys and press Z to change color',
    code: `config(width: 256, height: 192, scale: 2.0, title: "Hello Usakame")

class HelloGame
  def initialize
    @x = 120.0
    @y = 88.0
    @col = 12
    @t = 0
  end

  def update
    @t += 1
    @x -= 2.5 if btn(:left)
    @x += 2.5 if btn(:right)
    @y -= 2.5 if btn(:up)
    @y += 2.5 if btn(:down)
    @x = @x.clamp(8.0, 240.0)
    @y = @y.clamp(24.0, 176.0)

    if btnp(1)
      @col = 8 + rand(8)
      sfx(:coin)
    end
  end

  def draw
    cls(1)
    circfill(@x + 8, @y + 8, 12 + sin(@t * 0.1) * 2, @col)
    spr("🐰", @x, @y)
    print_text("HELLO USAKAME!", 128, 10, 10, 8, 1.0, :center, 0)
    print_text("ARROWS: MOVE / Z: COLOR", 128, 176, 7, 8, 1.0, :center, 0)
  end
end

run HelloGame.new
`,
  },
  {
    id: 'emoji-action',
    name: '🚀 絵文字アクション（Emoji Dodge）',
    nameEn: '🚀 Emoji Action (Emoji Dodge)',
    description: '内蔵ドット絵文字だけで作る隕石よけ＆ジェム回収アクション',
    descriptionEn: 'Meteor-dodging and gem-collecting action game built purely with built-in pixel emoji',
    code: `config(width: 256, height: 192, scale: 2.0, title: "Emoji Dodge")

class EmojiDodge
  def initialize
    reset_game
  end

  def reset_game
    @px = 120.0
    @py = 148.0
    @score = 0
    @t = 0
    @over = false
    @meteors = []
    @gems = []
    4.times { @meteors << [rand(236) + 4, -rand(160).to_f, 1.5 + rand * 1.4] }
    2.times { @gems << [rand(236) + 4, -rand(120).to_f, 1.2 + rand * 0.8] }
  end

  def update
    @t += 1
    if @over
      reset_game if btnp(1)
      return
    end

    @px -= 3.0 if btn(:left)
    @px += 3.0 if btn(:right)
    @py -= 2.2 if btn(:up)
    @py += 2.2 if btn(:down)
    @px = @px.clamp(4.0, 236.0)
    @py = @py.clamp(24.0, 172.0)

    speed_boost = 1.0 + (@score / 200.0)
    @meteors.each do |m|
      m[1] += m[2] * speed_boost
      if m[1] > 196
        m[0] = rand(236) + 4
        m[1] = -16.0
        @score += 1
      end
      if (m[0] - @px).abs < 12 && (m[1] - @py).abs < 12
        @over = true
        sfx(:explosion)
      end
    end

    @gems.each do |g|
      g[1] += g[2]
      if (g[0] - @px).abs < 14 && (g[1] - @py).abs < 14
        @score += 20
        sfx(:coin)
        g[0] = rand(236) + 4
        g[1] = -20.0
      elsif g[1] > 196
        g[0] = rand(236) + 4
        g[1] = -20.0
      end
    end
  end

  def draw
    cls(0)
    bg(:space, dim: 0.45, scroll_y: @t * 0.8, loop_y: true)
    @gems.each { |g| spr("💎", g[0], g[1]) }
    @meteors.each { |m| spr("☄️", m[0], m[1]) }
    spr(@over ? "💥" : "🚀", @px, @py)
    print_text("SCORE: #{@score}", 8, 8, 10, 8, 1.0, :left, 0)
    if @over
      rectfill(44, 72, 168, 48, 1)
      rect(44, 72, 168, 48, 8)
      print_text("GAME OVER", 128, 82, 8, 8, 1.0, :center, 0)
      print_text("PRESS Z / BTN 1 TO RETRY", 128, 100, 7, 8, 1.0, :center, 0)
    end
  end
end

run EmojiDodge.new
`,
  },
  {
    id: 'pixel-bgm',
    name: '🎵 ドット絵＋BGM（Carrot Rhythm）',
    nameEn: '🎵 Pixel Art + BGM (Carrot Rhythm)',
    description: '@PALETTE・@SPRITE・@SFX・@MUSIC（MML）を使ったチップチューンサンプル',
    descriptionEn: 'Chiptune sample featuring @PALETTE, @SPRITE, @SFX, and MML @MUSIC',
    code: `config(width: 256, height: 192, scale: 2.0, title: "Carrot Rhythm")

class CarrotRhythm
  def initialize
    @x = 120.0
    @y = 128.0
    @vy = 0.0
    @flip = false
    @t = 0
    @bgm_on = false
  end

  def update
    @t += 1
    if btn(:left);  @x -= 2.4; @flip = true;  end
    if btn(:right); @x += 2.4; @flip = false; end
    @x = @x.clamp(8.0, 232.0)

    if btnp(1) && @y >= 128.0
      @vy = -5.4
      sfx(:jump)
    end

    if btnp(2)
      @bgm_on = !@bgm_on
      if @bgm_on
        music(:theme)
      else
        music_stop
      end
    end

    @vy += 0.28
    @y += @vy
    if @y >= 128.0
      @y = 128.0
      @vy = 0.0
    end
  end

  def draw
    cls(1)
    bg(:sky, dim: 0.5, scroll_x: @t * 0.3, loop_x: true)
    rectfill(0, 144, 256, 48, 3)
    rectfill(0, 144, 256, 4, 11)
    frame = (@t / 10) % 2
    spr(spr_id(:hero, frame), @x, @y, @flip)
    print_text("Z: JUMP   X: BGM #{@bgm_on ? 'ON' : 'OFF'}", 128, 12, 10, 8, 1.0, :center, 0)
    print_text("EDIT @MUSIC BELOW TO COMPOSE!", 128, 168, 7, 8, 1.0, :center, 0)
  end
end

run CarrotRhythm.new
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

@SFX :jump
wave:square freq:260->680 dur:0.12 env:decay vol:0.65

@MUSIC :theme
bpm:136 loop:true
ch1: square   vol:0.45 mml: o5 l8 c e g >c <b g e g a f d f g4 r4
ch2: triangle vol:0.50 mml: o3 l4 c g f g a f g2
`,
  },
  {
    id: 'tilemap-quest',
    name: '🗺️ タイルマップ探検（Mini Quest）',
    nameEn: '🗺️ Tilemap Quest (Mini Quest)',
    description: '@MAP・mget・mdel で壁判定と宝箱回収を行うミニ探索ゲーム',
    descriptionEn: 'Mini exploration game using @MAP, mget, and mdel for wall collisions and coin pickup',
    code: `config(width: 256, height: 192, scale: 2.0, title: "Mini Quest")

class MiniQuest
  def initialize
    @px = 32.0
    @py = 32.0
    @coins = 0
  end

  def solid?(wx, wy)
    tx = (wx / 16).floor
    ty = (wy / 16).floor
    mget(tx, ty) == 1
  end

  def update
    dx = 0.0
    dy = 0.0
    dx -= 2.0 if btn(:left)
    dx += 2.0 if btn(:right)
    dy -= 2.0 if btn(:up)
    dy += 2.0 if btn(:down)

    nx = @px + dx
    unless solid?(nx + 2, @py + 2) || solid?(nx + 13, @py + 2) ||
           solid?(nx + 2, @py + 13) || solid?(nx + 13, @py + 13)
      @px = nx
    end

    ny = @py + dy
    unless solid?(@px + 2, ny + 2) || solid?(@px + 13, ny + 2) ||
           solid?(@px + 2, ny + 13) || solid?(@px + 13, ny + 13)
      @py = ny
    end

    cx = ((@px + 8) / 16).floor
    cy = ((@py + 8) / 16).floor
    if mget(cx, cy) == 2
      mdel(cx, cy)
      @coins += 1
      sfx(:coin)
    end
  end

  def draw
    cls(1)
    map(0, 0, 16, 12, 0, 0)
    spr("🧙", @px, @py)
    print_text("COINS: #{@coins}/5", 8, 4, 10, 8, 1.0, :left, 0)
    if @coins >= 5
      print_text("CLEAR! ALL COINS FOUND!", 128, 92, 10, 8, 1.0, :center, 0)
    end
  end
end

run MiniQuest.new
__END__
@SPRITE 1
5555555555555555
5666666556666665
5666666556666665
5555555555555555
6665566666655666
6665566666655666
5555555555555555
5666666556666665
5666666556666665
5555555555555555
6665566666655666
6665566666655666
5555555555555555
5666666556666665
5666666556666665
5555555555555555

@SPRITE 2
................
.....AAAAAA.....
....AA9999AA....
...AA9AAAA9AA...
...A9A7777A9A...
...A9A7AA7A9A...
...A9A7AA7A9A...
...A9A7777A9A...
...AA9AAAA9AA...
....AA9999AA....
.....AAAAAA.....
................
................
................
................
................

@MAP
1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1
1 . . . . 1 . . . . . . . 2 . 1
1 . . 2 . 1 . 1 1 1 1 . . . . 1
1 . . . . . . 1 . . . . 1 1 . 1
1 1 1 . 1 1 . 1 . 2 . . 1 . . 1
1 . . . . 1 . . . 1 1 . 1 . . 1
1 . 1 1 . 1 1 1 . 1 . . . . 1 1
1 . 1 2 . . . . . 1 . 1 1 . . 1
1 . 1 1 1 1 . 1 . . . 1 2 . . 1
1 . . . . . . 1 1 1 . 1 1 1 . 1
1 . . . . . . . . . . . . . . 1
1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1
`,
  },
]
