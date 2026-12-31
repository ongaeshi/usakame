# Changelog

All notable changes to Usakame (`uk`) will be documented in this file.

## [1.0.0] - 2026-12-31

Usakame (`uk`) の初の正式リリースです。Rust（`macroquad`）と軽量 Ruby VM（`mrubyedge`）により、ゲームロジックからグラフィック・サウンドまでを単一の `.rb` ファイルで完結させ、ネイティブ・WebAssembly へ一貫して配布できるゲームエンジンとしてリリースします。

### Highlights

- **リソース込み単一 `.rb` スクリプト実行 & パックシステム**:
  - スクリプト末尾（`__END__` 以降）にスプライト・マップ・効果音・BGM・背景画像をテキスト記法で埋め込み、1ファイルで実行・共有可能。
  - `uk unpack` / `uk pack` による外部ファイル分離開発と1ファイル集約の両立。
- **グラフィック・パレット・背景・サーフェス**:
  - 標準16色（PICO-8 準拠）に加え、ピンポイント差分定義対応のカスタム `@PALETTE` と `pal_bank` / `pal` / `palt` / `alpha` / `blend`（`:normal`, `:add`, `:mul`, `:erase`）。
  - 1,400種以上の内蔵16x16ピクセル Twemoji 絵文字アトラス、8x8 美咲ゴシック & 16x16 東雲ゴシック日本語フォント内蔵。
  - テキスト記法 `@SPRITE`（名前付き・アニメーション・任意サイズ）と複数名前付き `@MAP` / `@OBJECTS` レイヤー描画。
  - 8種の内蔵視差スクロール背景プリセット（`bg(:sky)` 〜 `bg(:training)`）と外部画像 `@BG`。
  - オフスクリーン描画サーフェス（`:gpu`）およびピクセル破壊可能地形・衝突判定対応サーフェス（`:pixel`）。
- **レトロサウンドシステム**:
  - 9波形内蔵 8-bit ソフトシンセ（`square`, `pulse`, `pulse12`, `triangle`, `saw`, `noise`, `organ`, `phaser`, `sine`）。
  - 定番プリセット効果音（`sfx(:jump)`, `sfx(:coin)` 等）、シンセレシピ記法 `@SFX`、4チャンネル同時演奏・自動ループ対応 `@MUSIC`（MML / トラッカー記法）、および `@WAV` / `@OGG` 埋め込み対応。
- **開発体験（DX）**:
  - シーンやグローバル変数を維持したまま即座にコード・アセットを再読込する状態維持ホットリロード（`uk run`）。
  - `SPR` / `SFX` / `MAP` をタブ切替で確認できる統合ライブプレビュー（`uk preview`）と非破壊インプレース保存対応の内蔵スプライトエディタ（`uk edit`）。
  - 永続セーブ API（デスクトップ JSON / Web `localStorage`）と `uk save-init`。
- **Rust 不要のマルチターゲット配布**:
  - 公式バイナリに release 版 `uk.wasm` を圧縮内蔵。Rust 環境なしで `uk browser`、`uk export web`（OGP・スマホ仮想ゲームパッド・マルチゲームポータル対応）、`uk build`（スタンドアロン単一実行ファイル生成）が動作。
  - 配布時ライセンス表記 `THIRD_PARTY_NOTICES.txt` の自動生成および `uk licenses` コマンド。
- **AI エージェント自律開発基盤**:
  - ヘッドレス並列多シード検証・統計集計（`uk check --seeds --jobs --no-draw --stats --strict`）、組み込み検証フック（`uk_verify_once` / `uk_verify` / `check_balance`）、および連続フレーム撮影（`uk run --strip` / `--capture-on`）。
  - `uk new` による `AGENTS.md`・仕様書・ワークフロースキル（`usakame-gamedev`, `usakame-sprite` 等）の自動展開。
