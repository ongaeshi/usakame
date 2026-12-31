---
layout: home
title: Usakame (uk) — Ruby 1ファイルで完結するゲームエンジン
titleTemplate: false
description: Ruby 1ファイルにロジック・スプライト・タイルマップ・サウンドを完結できる Rust + mrubyedge 製ゲームエンジン。

hero:
  name: Usakame
  text: Ruby 1ファイルで完結するゲームエンジン
  tagline: ロジック、スプライト、タイルマップ、サウンドを単一の .rb ファイルに収め、デスクトップにもブラウザにもそのまま書き出せます。Rust と mrubyedge で動く 1 バイナリ CLI「uk」だけで開発から配布まで完結します。
  image:
    src: /favicon.svg
    alt: Usakame ロゴ
  actions:
    - theme: brand
      text: Try Usakame（ブラウザで試す）
      link: /try/
    - theme: alt
      text: ブラウザだけでゲームを作る
      link: /guide/browser-gamedev
    - theme: alt
      text: インストール & クイックスタート
      link: /guide/getting-started
    - theme: alt
      text: AI プロンプト作成
      link: /prompt/
    - theme: alt
      text: ブラウザでゲームを遊ぶ
      link: https://usakame-games.ongaeshi.me/
    - theme: alt
      text: GitHub / ダウンロード (v1.0.0)
      link: https://github.com/ongaeshi/usakame/releases/tag/v1.0.0

features:
  - icon: 📄
    title: 1ファイル .rb 完結と分離開発の両立
    details: スクリプト末尾の __END__ 以降にドット絵・マップ・効果音・BGM をテキスト記法で埋め込めます。規模が大きくなれば uk unpack で外部ファイルへ分離し、配布時に uk pack で再び 1 ファイルへ統合できます。
  - icon: 🎨
    title: 多彩なパレットと現代的な 2D 描画表現
    details: 標準 16 色とカスタム @PALETTE、1,400 種の内蔵ドット絵文字、8 種の視差背景 bg()、加算・乗算・消しゴム合成の blend()、破壊可能地形を作れる :pixel サーフェスを備えています。
  - icon: 🎵
    title: 内蔵 8-bit ソフトシンセと 4ch MML
    details: sfx(:coin) のようなプリセット効果音、シンセレシピ記法の @SFX、4 チャンネル同時演奏の @MUSIC を Rust 側で動的合成します。外部音声ファイルなしでチップチューンが鳴ります。
  - icon: ⚡
    title: 状態維持ホットリロードと統合ライブプレビュー
    details: uk run は実行中のシーンや変数を保ったままコードを即座に再読込します。uk preview は SPR・SFX・MAP をタブ切り替えで確認でき、uk edit ではドット絵を直接編集できます。
  - icon: 📦
    title: Rust 不要のマルチターゲット配布
    details: 配布バイナリ uk には release 版の uk.wasm が圧縮同梱されています。Rust 環境を入れなくても、ネイティブ実行、uk export web による静的 Web 出力、uk build による単一実行ファイル生成がすべて動きます。
  - icon: 🤖
    title: AI エージェント自律開発に最適化
    details: uk new で AGENTS.md・仕様書・ワークフロースキルを展開します。uk check --seeds --stats による複数シード並列検証と --strip 連続フレーム撮影により、数値と画面の両面からバランスを検証できます。
    link: /prompt/
    linkText: プロンプトメーカーを試す
---

<section class="uk-lp-section">
<h2>1ファイルの <code>.rb</code> がそのままブラウザで動く</h2>
<p class="uk-lp-lead">
左側のコードは、うさぎの2コマ歩行アニメーション、宇宙の視差背景、星キャッチのロジック、効果音をすべて収めた単一の Ruby スクリプトです。右側のプレイヤーでは、このファイルから <code>uk export web</code> で生成した WebAssembly 版をそのまま操作できます。コードを書き換えて試したい場合は <a href="/try/"><strong>Try Usakame</strong></a> でそのまま編集・実行できます。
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
# (16x16 テキストパターン x 2フレーム)
```

</div>
<LiveDemo />
</div>
</section>

<section class="uk-lp-section">
<h2>80本以上の作品がブラウザで遊べるゲームポータル</h2>
<div class="uk-showcase-card">
<div>
<p style="margin: 0; line-height: 1.75;">
公開ポータル <strong>Usakame Games</strong> では、単一の <code>.rb</code> ファイルから <code>uk export web</code> で生成した 80 本以上のゲームをブラウザ上でそのまま遊べます。フラッグシップ作品『FIND THE USAKAME!』をはじめ、アクション・パズル・シューティング・ローグライクまで、Usakame で実現できる表現と手触りを実機で確認できます。
</p>
<div class="uk-showcase-badges">
<span class="uk-badge">80+ 単一 .rb 作品</span>
<span class="uk-badge uk-badge-accent">FIND THE USAKAME!</span>
<span class="uk-badge">PC / スマホ仮想パッド対応</span>
<span class="uk-badge">インストール不要</span>
</div>
<div class="uk-showcase-actions">
<a class="uk-btn-primary" href="https://usakame-games.ongaeshi.me/" target="_blank" rel="noopener">
Usakame Games を開く ↗
</a>
<a class="uk-btn-secondary" href="/tutorial/">
チュートリアルで作ってみる →
</a>
</div>
</div>
<div>
<img
  src="/images/tutorial/step4_title.png"
  alt="チュートリアル完成作品 Carrot Dash のタイトル画面"
  class="pixel-art"
  style="width: 100%; display: block;"
/>
</div>
</div>
</section>
