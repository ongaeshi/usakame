---
title: 手で書いて学ぶ実践チュートリアル
description: AI を使わず自分の手で Ruby を書き、うさぎがにんじんを集めて敵を避けるミニアクションゲーム「Carrot Dash」をゼロから完成・Web公開する全5ステップのチュートリアル。
---

# 手で書いて学ぶ実践チュートリアル

このチュートリアルでは、うさぎのキャラクターがステージ内のにんじんを集めながら、巡回する亀を避けてクリアを目指すミニアクションゲーム **「Carrot Dash」** をゼロから作成し、ブラウザで遊べる静的サイトとデスクトップ実行ファイルとして配布するまでを進めます。

すべてのロジック・ドット絵・タイルマップ・効果音・BGM を 1 つの `game.rb` に書き上げるため、ファイル管理に迷わずエンジンの仕組みを順を追って理解できます。

![完成版 Carrot Dash のタイトル画面](/images/tutorial/step4_title.png)

## 各ステップで学ぶこと

| ステップ | 内容 | 主に使う機能 |
| :--- | :--- | :--- |
| [Step 1: 最小のゲームループと入力](/tutorial/step1-loop-and-input) | 画面サイズを決め、内蔵絵文字のうさぎをキーボードで動かす | `config`, `run`, `cls`, `spr`, `btn`, `btnp` |
| [Step 2: ドット絵とアニメーションを描く](/tutorial/step2-sprites-and-animation) | `__END__` にカスタムパレットと 2 コマ歩行アニメーションを描く | `@PALETTE`, `@SPRITE`, `spr_id`, `uk preview`, `uk edit` |
| [Step 3: タイルマップと視差背景](/tutorial/step3-tilemap-and-camera) | ステージと当たり判定を作り、敵・にんじんの配置とカメラ追従を加える | `@MAP`, `mget`, `@OBJECTS`, `map_objects`, `bg`, `camera` |
| [Step 4: 音・BGM・UI・ハイスコア保存](/tutorial/step4-sound-ui-and-save) | 効果音・4ch BGM・タイトル画面・ハイスコア永続保存を組み込む | `sfx`, `@SFX`, `@MUSIC`, `print_text`, `uk save-init`, `save_set` |
| [Step 5: Web とデスクトップへ配布する](/tutorial/step5-export-and-publish) | ブラウザ確認、静的サイト書き出し（GitHub Pages）、単一バイナリ出力を行う | `uk browser`, `uk export web`, `uk build`, `THIRD_PARTY_NOTICES.txt` |

## 事前準備

まだ `uk` コマンドを導入していない場合は、[インストール & クイックスタート](/guide/getting-started) の手順を済ませておいてください。

作業用のフォルダを作り、`game.rb` を空ファイルとして用意するところから始めます。

```bash
mkdir carrot_dash
cd carrot_dash
```

準備ができたら [Step 1: 最小のゲームループと入力](/tutorial/step1-loop-and-input) へ進んでください。
