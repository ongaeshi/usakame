---
layout: home
title: Usakame (uk) — Single-File Ruby Game Engine
titleTemplate: false
description: A Rust + mrubyedge game engine where logic, sprites, tilemaps, and sound live in a single Ruby file.
sourceSha256: 885527f90409a61df3b2c2968bff6fbe02e1ca68763417b3da559558a6b259ee

hero:
  name: Usakame
  text: Single-File Ruby Game Engine
  tagline: Keep logic, pixel-art sprites, tilemaps, and chiptune sound inside a single .rb file—and ship to desktop or the browser with one Rust + mrubyedge CLI binary, `uk`.
  image:
    src: /favicon.svg
    alt: Usakame Logo
  actions:
    - theme: brand
      text: Try Usakame (In Browser)
      link: /en/try/
    - theme: alt
      text: Make Games in Browser
      link: /en/guide/browser-gamedev
    - theme: alt
      text: Install & Quick Start
      link: /en/guide/getting-started
    - theme: alt
      text: AI Prompt Maker
      link: /en/prompt/
    - theme: alt
      text: Play 80+ Games
      link: https://usakame-games.ongaeshi.me/
    - theme: alt
      text: GitHub / Download (v1.0.0)
      link: https://github.com/ongaeshi/usakame/releases/tag/v1.0.0

features:
  - icon: 📄
    title: Single-File .rb & Split-Asset Workflow
    details: Embed sprites, maps, SFX, and BGM as readable text after __END__. As your game grows, split assets with uk unpack and merge back into one distributable file anytime with uk pack.
  - icon: 🎨
    title: Rich Palettes & Modern 2D Rendering
    details: Standard 16 colors plus custom @PALETTE banks, 1,400 built-in pixel emoji, 8 parallax backgrounds via bg(), additive/multiply/erase blend(), and :pixel surfaces for destructible terrain.
  - icon: 🎵
    title: Built-in 8-bit Synth & 4ch MML
    details: Dynamically synthesize preset SFX like sfx(:coin), key-value synth recipes in @SFX, and 4-channel chiptune BGM in @MUSIC directly in Rust—no external audio files needed.
  - icon: ⚡
    title: State-Preserving Hot Reload & Live Preview
    details: uk run reloads code instantly while keeping your active scene and variables intact. uk preview inspects SPR, SFX, and MAP live in tabs, and uk edit edits pixel art directly inside game.rb.
  - icon: 📦
    title: Zero-Rust Multi-Target Distribution
    details: Official uk binaries bundle a compressed release uk.wasm. Run natively, export static web sites with uk export web, or build standalone desktop executables with uk build—no Rust toolchain required.
  - icon: 🤖
    title: Built for Autonomous AI Game Dev
    details: uk new scaffolds AGENTS.md, API specs, and workflow skills. Parallel multi-seed stats (uk check --seeds --stats) and contact-sheet captures (--strip) let agents verify both balance and visuals.
    link: /en/prompt/
    linkText: Open Prompt Maker
---

<section class="uk-lp-section">
<h2>One <code>.rb</code> File Runs Straight in Your Browser</h2>
<p class="uk-lp-lead">
The single Ruby script on the left contains a 2-frame walking rabbit, a parallax space background, star-catching logic, and a synthesized sound effect. On the right, play the WebAssembly version exported directly from that file via <code>uk export web</code>—or edit and run it live in <a href="/en/try/"><strong>Try Usakame</strong></a>.
</p>

<div class="uk-demo-grid">
<div class="uk-demo-code">

```ruby
config(width: 256, height: 192, scale: 2.0, title: "Star Catch")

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
# (16x16 text pattern x 2 frames)
```

</div>
<LiveDemo />
</div>
</section>

<section class="uk-lp-section">
<h2>Play 80+ Single-File Games in the Browser Portal</h2>
<div class="uk-showcase-card">
<div>
<p style="margin: 0; line-height: 1.75;">
On <strong>Usakame Games</strong>, you can play over 80 games exported directly from single <code>.rb</code> files via <code>uk export web</code>. From the flagship title <em>FIND THE USAKAME!</em> to platformers, puzzles, shooters, and roguelikes, experience firsthand what Usakame can build.
</p>
<div class="uk-showcase-badges">
<span class="uk-badge">80+ Single-.rb Games</span>
<span class="uk-badge uk-badge-accent">FIND THE USAKAME!</span>
<span class="uk-badge">Desktop &amp; Mobile Virtual Pad</span>
<span class="uk-badge">No Install Needed</span>
</div>
<div class="uk-showcase-actions">
<a class="uk-btn-primary" href="https://usakame-games.ongaeshi.me/" target="_blank" rel="noopener">
Open Usakame Games ↗
</a>
<a class="uk-btn-secondary" href="/en/tutorial/">
Build One in the Tutorial →
</a>
</div>
</div>
<div>
<img
  src="/images/tutorial/step4_title.png"
  alt="Title screen of Carrot Dash, the completed tutorial game"
  class="pixel-art"
  style="width: 100%; display: block;"
/>
</div>
</div>
</section>
