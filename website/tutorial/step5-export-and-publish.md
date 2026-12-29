---
title: "Step 5: Web とデスクトップへ配布する"
description: uk browser での確認、uk export web による静的 Web サイト生成と GitHub Pages 公開、uk build による単一バイナリ配布と THIRD_PARTY_NOTICES.txt の扱いを解説するステップ。
---

# Step 5: Web とデスクトップへ配布する

完成した `game.rb` を、ブラウザでそのまま遊べる Web 版と、単一の実行ファイルで動くデスクトップ版へ書き出します。公式バイナリの `uk` には release 版の `uk.wasm` が内蔵されているため、Rust の開発環境を入れずにすべての手順を実行できます。

---

## 1. ローカルのブラウザで動作を確認する

公開前に、`uk browser` でローカル Web サーバーを立ち上げてブラウザ上の表示と音声・操作を確認します。

```bash
uk browser game.rb
```

自動でブラウザが開き、WebAssembly 上で `Carrot Dash` が起動します。`uk run` と同様にホットリロードに対応しており、ファイルを保存するとブラウザ側も再読み込みされます。スマートフォン向けの仮想ゲームパッド表示を PC ブラウザ上で試したい場合は `--pad` を付けます。

```bash
uk browser game.rb --pad
```

---

## 2. 静的 Web サイトへ書き出して GitHub Pages で公開する

`uk export web` を使うと、HTML・JS・WASM・サムネイル画像・OGP メタタグ一式を指定ディレクトリへ出力できます。

```bash
uk export web dist/ game.rb \
  --base-url https://<your-name>.github.io/carrot-dash \
  --description "うさぎがにんじんを集めてゴールを目指すアクションゲーム" \
  --release
```

`dist/` に次のファイルが生成されます。

| ファイル | 役割 |
| :--- | :--- |
| `index.html` | ゲームプレイヤー本体（OGP・X Card メタタグ付き） |
| `uk.wasm` / `mq_js_bundle.js` | WebAssembly ランタイムと JS ローダー |
| `__uk_bundle.bin` | `game.rb` とアセットをまとめたバンドル |
| `thumb.png` | 自動撮影された OGP / サムネイル画像 |
| `THIRD_PARTY_NOTICES.txt` | エンジン・内蔵フォント・絵文字のライセンス表記 |

この `dist/` フォルダの中身をそのまま GitHub Pages・Cloudflare Pages・Netlify・itch.io（HTML5 ゲーム）へアップロードすれば公開完了です。複数の `.rb` ゲームが入ったフォルダを指定すると、共有 `uk.wasm` を使ったマルチゲームポータルも自動生成されます。

---

## 3. デスクトップ向け単一実行ファイルを生成する

Web だけでなく、Windows・macOS・Linux 向けのスタンドアロン実行ファイルとして配布したい場合は `uk build` を使います。

```bash
# Windows の場合
uk build game.rb -o carrot_dash.exe

# macOS / Linux の場合
uk build game.rb -o carrot_dash
```

スクリプトとアセットがバイナリに埋め込まれ、外部ファイル不要で起動できる実行ファイルが出力されます。同時に同じディレクトリへ **`THIRD_PARTY_NOTICES.txt`** が自動生成されます。

### 配布・商用利用と `THIRD_PARTY_NOTICES.txt` の扱い

開発者が記述した `.rb` スクリプトと独自アセットの著作権は 100% 作者に帰属します。Steam・itch.io・BOOTH・GitHub Pages での有償販売を含め、商用・非商用を問わずロイヤリティなしで自由に配布できます。

ただし、`uk export web` や `uk build` で生成されるランタイムには MIT ライセンスのエンジン本体に加え、Twemoji 絵文字アトラス（CC-BY 4.0）や内蔵フォントが含まれます。

- **Web 配布 (`uk export web`)**: `dist/` に `THIRD_PARTY_NOTICES.txt` が自動同梱されるため、そのままアップロードすれば帰属表記の要件を満たします。
- **デスクトップ配布 (`uk build`)**: 自動生成された `THIRD_PARTY_NOTICES.txt` を実行ファイルと一緒に ZIP 等へ添えて配布してください（`uk licenses -o THIRD_PARTY_NOTICES.txt` でいつでも再出力できます）。

詳細は [ライセンスと権利表記](/reference/licenses) を参照してください。

---

## チュートリアル完了後の次のステップ

- 描画・入力・マップ・サーフェス・サウンドの全仕様は [エンジン API 仕様書](/reference/api) で確認できます。
- AI エージェントと組んで次の作品を高速に作りたい場合は [AI エージェント開発ガイド](/guide/ai-agents) を参照してください。
- 80 本以上の実例は [Usakame Games](https://usakame-games.ongaeshi.me/) でブラウザからそのまま遊べます。
