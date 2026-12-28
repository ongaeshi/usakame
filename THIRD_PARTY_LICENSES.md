# Third-Party Licenses and Attributions

Usakame (`uk`) itself is licensed under the **MIT License** (see [LICENSE](LICENSE)).
The Usakame native binary (`uk` / `uk.exe`), WebAssembly runtime (`uk.wasm`), and repository include or link against the following bundled assets, skills, and third-party libraries.

---

## 1. Bundled Assets (Fonts, Emoji, Backgrounds, Samples)

### 1.1 Twemoji (Built-in 16×16 Emoji Sprite Atlas)
- **File**: `assets/emoji_atlas.png` (details: [assets/LICENSE-EMOJI.md](assets/LICENSE-EMOJI.md))
- **Copyright**: Copyright 2020 Twitter, Inc and other contributors
- **Source**: [https://github.com/twitter/twemoji](https://github.com/twitter/twemoji) (via [https://github.com/mozilla/twemoji-colr](https://github.com/mozilla/twemoji-colr))
- **License**: **Creative Commons Attribution 4.0 International (CC-BY 4.0)** — [https://creativecommons.org/licenses/by/4.0/](https://creativecommons.org/licenses/by/4.0/)
- **Modifications**: In accordance with CC-BY 4.0, the original vector color emoji glyphs (`COLR`/`CPAL`) have been modified by rasterizing them into a `16 × 16` pixel-art sprite atlas quantized to 15-bit RGB555 colors with 1-bit transparency for use in the Usakame game engine.

### 1.2 Misaki Font / 美咲フォント（美咲ゴシック第2）
- **File**: `assets/misaki_font.bin` (details: [assets/LICENSE-FONT.md](assets/LICENSE-FONT.md))
- **Copyright**: Copyright (C) 2002-2021 Num Kadoma (門真 なむ / Little Limit)
- **Source**: [https://littlelimit.net/misaki.htm](https://littlelimit.net/misaki.htm)
- **License**: **M+ FONTS License** (Free Software)

```text
These fonts are free softwares.
Unlimited permission is granted to use, copy, and distribute them, with or without modification, either commercially or noncommercially.
THESE FONTS ARE PROVIDED "AS IS" WITHOUT WARRANTY.

これらのフォントはフリー（自由な）ソフトウエアです。
あらゆる改変の有無に関わらず、また商業的な利用であっても、自由にご利用、複製、再配布することができますが、全て無保証とさせていただきます。
```

### 1.3 Shinonome Font / 東雲フォント（16×16 / 8×16）
- **File**: `assets/shinonome_font.bin` (details: [assets/LICENSE-SHINONOME.md](assets/LICENSE-SHINONOME.md))
- **Author / Maintainer**: 古川泰人 (Yasuyuki Furukawa) / `/efont/` -- Efont Open Laboratory (2001)
- **License**: **Public Domain** (commercial use, modification, redistribution, and binary embedding permitted without restriction)

### 1.4 Built-in Preset Backgrounds, 5×7 ASCII Font, and Bundled Samples
- **Files**:
  - `assets/bg/*.jpg` (`cave.jpg`, `city.jpg`, `forest.jpg`, `mountain.jpg`, `sky.jpg`)
  - `src/bg.rs`
  - `src/font.rs` (5×7 ASCII bitmap font)
  - `examples/`
- **Copyright**: Copyright (c) 2026 ongaeshi (Usakame Project)
- **License**: **MIT License** (same as the Usakame engine; see [LICENSE](LICENSE))

---

## 2. Bundled AI Skills

### 2.1 `usakame-gamedev` (based on `agentic-gamedev-skills`)
- **File**: `.agents/skills/usakame-gamedev/` (full license: [.agents/skills/usakame-gamedev/LICENSE](.agents/skills/usakame-gamedev/LICENSE))
- **Copyright**: Copyright (c) 2026 abagames
- **Source**: [https://github.com/abagames/agentic-gamedev-skills](https://github.com/abagames/agentic-gamedev-skills)
- **License**: **MIT License**
- **Note**: Adapted and customized for the Usakame (`uk`) game engine.

---

## 3. Embedded Runtime & Vendored Dependencies

### 3.1 `mrubyedge`
- **Repository**: [https://github.com/mrubyedge/mrubyedge](https://github.com/mrubyedge/mrubyedge)
- **License**: **MIT License**

### 3.2 `mruby-compiler2-sys` (Vendored)
- **Path**: `vendor/mruby-compiler2-sys/` (full license: [vendor/mruby-compiler2-sys/LICENSE](vendor/mruby-compiler2-sys/LICENSE))
- **Copyright**: Copyright (c) Uchio Kondo 2025 -
- **Repository**: [https://github.com/mruby/mruby-compiler2-sys](https://github.com/mruby/mruby-compiler2-sys)
- **License**: **MIT License**

### 3.3 `mruby-compiler2` (Vendored)
- **Path**: `vendor/mruby-compiler2-sys/vendor/mruby-compiler2/` (full license: [vendor/mruby-compiler2-sys/vendor/mruby-compiler2/LICENSE](vendor/mruby-compiler2-sys/vendor/mruby-compiler2/LICENSE))
- **Copyright**: Copyright (c) HASUMI Hitoshi 2024
- **Repository**: [https://github.com/hasumikin/mruby-compiler2](https://github.com/hasumikin/mruby-compiler2)
- **License**: **MIT License**

### 3.4 `prism` (Ruby Parser, bundled via `mruby-compiler2`)
- **Repository**: [https://github.com/ruby/prism](https://github.com/ruby/prism)
- **Copyright**: Ruby Core Team / Shopify and contributors
- **License**: **MIT License**

### 3.5 `macroquad` / `miniquad` / `web/mq_js_bundle.js`
- **Repositories**:
  - [https://github.com/not-fl3/macroquad](https://github.com/not-fl3/macroquad)
  - [https://github.com/not-fl3/miniquad](https://github.com/not-fl3/miniquad)
- **Copyright**: Fedor Logachev (`not-fl3`) and contributors
- **License**: **MIT OR Apache-2.0**

### 3.6 Other Major Rust Crate Dependencies
- **`png`**: MIT OR Apache-2.0 ([https://github.com/image-rs/image-png](https://github.com/image-rs/image-png))
- **`gif`**: MIT OR Apache-2.0 ([https://github.com/image-rs/image-gif](https://github.com/image-rs/image-gif))
- **`image`**: MIT OR Apache-2.0 ([https://github.com/image-rs/image](https://github.com/image-rs/image))
- **`flate2`**: MIT OR Apache-2.0 ([https://github.com/rust-lang/flate2-rs](https://github.com/rust-lang/flate2-rs))
- **`gilrs`**: MIT OR Apache-2.0 ([https://gitlab.com/gilrs-project/gilrs](https://gitlab.com/gilrs-project/gilrs))

---

## 4. Standard MIT License Text

The MIT License applies to Usakame itself and to the MIT-licensed components listed above (with their respective copyright holders):

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
