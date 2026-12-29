---
title: CLI コマンド早見表
description: Usakame CLI ツール uk の全サブコマンドと主要オプションの一覧。
---

# CLI コマンド早見表

`uk` はプロジェクト作成・ネイティブ実行・アセットプレビュー・ヘッドレス検証・Web / 単一バイナリ配布までを 1 つのバイナリで担うコマンドラインツールです。

## プロジェクト作成とドキュメント管理

| コマンド | 説明 |
| :--- | :--- |
| `uk new <dir>` | 新規プロジェクトを作成（`game.rb`、`AGENTS.md`、`docs/`、AI スキルを展開） |
| `uk new <dir> --split` | `game.rb` と `.spr` / `.map` / `.sfx` を分離した構成で作成 |
| `uk new <dir> --with-refs` | `refs/examples/` に全サンプルコードを展開して作成 |
| `uk new <dir> --minimal` | `AGENTS.md` や `docs/` を省いた最小構成で作成 |
| `uk new <dir> -t <sample>` | 内蔵サンプル（例: `demo`）をベースに作成 |
| `uk new <dir> -p "<prompt>"` | LLM API を使って初期プロトタイプを自動生成（自動検証・自己修復付き） |
| `uk examples [dir]` | 内蔵サンプルゲーム一式を指定ディレクトリへ展開 |
| `uk update-docs` | 既存プロジェクトの `AGENTS.md`・`docs/`・同梱スキルを最新版へ更新 |

## 実行・ライブプレビュー・エディタ

| コマンド | 説明 |
| :--- | :--- |
| `uk run [game.rb] [key=val]` | ネイティブウィンドウで実行（状態維持ホットリロード対応）。`stage=4` などの実行時引数も指定可能 |
| `uk run game.rb -s [out.png] -f 60` | 指定フレーム経過後に PNG スクリーンショットを自動保存して終了 |
| `uk run game.rb --gif [out.gif] -f 180` | 指定区間のアニメーション GIF を自動録画して終了（`--start-frame`、`-g` 併用可） |
| `uk run game.rb --strip --frames 60..240 --step 15` | 連続フレームをフレーム番号付き 1 枚 PNG（コンタクトシート）へ合成 |
| `uk run game.rb --capture-on ev1,ev2 --strip` | `trace_event(:ev1)` 発火の前後フレームを自動収録 |
| `uk run game.rb --record [play.json]` | 人間プレイの操作と乱数シードを `--inputs` 互換 JSON へ録画（終了時または `F10`） |
| `uk preview [spr\|sfx\|map] [game.rb]` | ホットリロード対応の統合ライブプレビューを起動（`Ctrl+Tab` でタブ切替、`[ > RUN ]` で実行） |
| `uk spr [game.rb] [target] [-s]` | スプライトのプレビュー起動、または `-s` で市松背景・ラベル付き PNG をヘッドレス出力 |
| `uk sfx [game.rb] [target] [-s\|--wav\|--check-only]` | サウンドの試聴、波形/ピアノロール PNG 出力、WAV 書き出し、無音・音割れ・拍数検証 |
| `uk map [game.rb] [:name] [-s] [--grid CxR]` | タイルマップのプレビュー起動、または `-s` で座標ルーラー・`@OBJECTS` 付き PNG 出力 |
| `uk edit [game.rb]` | 内蔵スプライトエディタを起動（単一 `.rb` 内の `@SPRITE` ブロックを非破壊保存） |

## ヘッドレス検証と自動テスト

| コマンド | 説明 |
| :--- | :--- |
| `uk check <game.rb>` | GUI を開かず構文と 60 フレームの実行時エラーを検証 |
| `uk check <game.rb> -g --frames 120` | ガチャキー擬似連打モードで操作分岐の例外まで検証 |
| `uk check <game.rb> --strict` | テキストはみ出し・未使用リソース・未定義参照の `[WARNING]` を失敗扱いにする |
| `uk check <game.rb> --stats` | シーン滞在フレーム・`spr` 描画数・SFX 発火数・`time_to_first_death`・検証フック結果を集計 |
| `uk check <game.rb> --seeds 1..20 --jobs auto --no-draw --stats` | 複数シードを並列実行し mean / min / max / median を集約出力（`--stop-on-event` 併用可） |
| `uk check <game.rb> --inputs play.json --seed 42 --trace trace.json` | 決定論的入力再生と `--trace-vars @x,@y` の状態履歴 JSON 出力 |

## 配布・パッケージング・ユーティリティ

| コマンド | 説明 |
| :--- | :--- |
| `uk browser [game.rb]` | ローカル Web サーバーを起動し、ブラウザ上で WASM 実行（ライブリロード・`--pad` 対応） |
| `uk export web <out_dir> <target> [--base-url URL] [--release]` | 静的 HTML / WASM サイトまたは複数ゲームのマルチゲームポータルを生成（`THIRD_PARTY_NOTICES.txt` 自動同梱） |
| `uk build <game.rb> -o <out_bin>` | 外部アセット不要のスタンドアロン単一実行バイナリを生成（`THIRD_PARTY_NOTICES.txt` 自動出力） |
| `uk pack <game.rb> -o <out.rb>` | 分離した `.spr` / `.map` / `.sfx` / `@BG` を単一 `.rb` ファイルへ統合（`--resize-bg` 対応） |
| `uk unpack <game.rb>` | 単一 `.rb` ファイルからリソースを `.spr` / `.map` / `.sfx` へ分離展開 |
| `uk encode <file.png\|.wav\|.ogg> --id <N>` | 外部画像や音声を `__END__` 用の Base64 ブロック（`@PNG` / `@SHEET` / `@WAV` / `@OGG`）へ変換 |
| `uk save-init <game.rb>` | `config(...)` へ永続セーブ用の `save_id` / `save_salt` を自動追記 |
| `uk licenses -o THIRD_PARTY_NOTICES.txt` | 配布用のサードパーティ著作権・帰属表記ファイルを出力 |

## 詳細仕様書

- [エンジン API 仕様書](/reference/api)
- [mrubyedge Ruby 対応表](/reference/mrubyedge-api)
- [自律ゲーム開発ガイド](/reference/autonomous-gamedev)
- [ライセンスと権利表記](/reference/licenses)
