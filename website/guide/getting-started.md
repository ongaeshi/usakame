---
title: インストール & クイックスタート
description: Rust 環境なしで始められる Usakame (uk) の導入手順と、新規プロジェクト作成・ホットリロード体験までの最短ガイド。
---

# インストール & クイックスタート

Usakame を動かすために、Rust や Ruby の開発環境を事前にインストールする必要はありません。GitHub Releases で配布している実行ファイル `uk`（Windows では `uk.exe`）を 1 つ配置すれば、ネイティブ実行・ライブプレビュー・WebAssembly 書き出し・単一実行ファイル生成まですべて単体で動作します。

配布バイナリには release ビルド済みの `uk.wasm` が圧縮同梱されているため、`uk browser` や `uk export web` も追加ツールなしで実行できます。

## 1. バイナリをインストールする

### ワンライナーインストール（推奨）

各 OS 向けの公式インストーラスクリプトを使うと、安定版リリース（`v1.0.0`）バイナリの取得・配置・PATH 設定まで 1 コマンドで完了します。

#### Windows (x64 / PowerShell)

```powershell
irm https://usakame.ongaeshi.me/install.ps1 | iex
```

`%LOCALAPPDATA%\Programs\usakame` に `uk.exe` を配置し、ユーザー環境変数 `Path` と現在の PowerShell セッションの `$env:Path` へ即座に反映します。同じウィンドウのまま `uk --version` や `uk new hello_game` をすぐ実行できます。

#### macOS (Apple Silicon) / Linux (x64)

```sh
curl -fsSL https://usakame.ongaeshi.me/install.sh | sh
```

`$HOME/.local/bin/uk` にバイナリを配置します（macOS では Gatekeeper の隔離属性も自動で解除します）。`$HOME/.local/bin` が `PATH` に含まれていない場合は、使用シェルに応じた設定コマンドが最後に案内されます。

::: tip バージョンや配置先の指定
デフォルトでは安定版 `v1.0.0` が導入されます。特定タグや開発版を導入したい場合は環境変数 `UK_VERSION`（例: `UK_VERSION=v1.0.0`、開発中の最新ビルドを試したい場合は `UK_VERSION=latest`）、配置先を変えたい場合は `UK_INSTALL_DIR` を指定できます。
:::

---

### 手動ダウンロード（GitHub Releases）

インストーラを使わず手動で配置したい場合は、[GitHub Releases (v1.0.0)](https://github.com/ongaeshi/usakame/releases/tag/v1.0.0) から利用中の OS に合うアーカイブを取得し、展開した `uk`（または `uk.exe`）を `PATH` の通ったディレクトリに置きます。

::: info 開発中の最新ビルド（Nightly）
開発中の最新ビルドを試したい場合は [Latest Development Build](https://github.com/ongaeshi/usakame/releases/tag/latest)（インストーラ実行時に `UK_VERSION=latest` を指定）も利用できます。
:::

### Windows (x64 / PowerShell)

```powershell
# インストール先フォルダを作成し、v1.0.0 ZIP を展開
$dir = "$HOME\bin"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Invoke-WebRequest -Uri "https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-windows-x86_64.zip" -OutFile "$dir\uk.zip"
Expand-Archive -Path "$dir\uk.zip" -DestinationPath $dir -Force
Remove-Item "$dir\uk.zip"

# ユーザー環境変数 PATH に追加（すでに含まれていなければ）
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath -notlike "*$dir*") {
  [Environment]::SetEnvironmentVariable("Path", "$userPath;$dir", "User")
}
```

新しい PowerShell ウィンドウを開き、`uk --help` が表示されれば導入完了です。

### macOS (Apple Silicon)

```bash
mkdir -p "$HOME/.local/bin"
curl -fsSL https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-macos-arm64.tar.gz \
  | tar -xz -C "$HOME/.local/bin" uk
chmod +x "$HOME/.local/bin/uk"
```

macOS の配布バイナリは未署名のため、初回実行時に Gatekeeper でブロックされる場合があります。その場合は隔離属性を外してから実行します。

```bash
xattr -d com.apple.quarantine "$HOME/.local/bin/uk"
```

`$HOME/.local/bin` が `PATH` に入っていない場合は `~/.zshrc` へ `export PATH="$HOME/.local/bin:$PATH"` を追記してください。

### Linux (x64)

```bash
mkdir -p "$HOME/.local/bin"
curl -fsSL https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-linux-x86_64.tar.gz \
  | tar -xz -C "$HOME/.local/bin" uk
chmod +x "$HOME/.local/bin/uk"
```

### ソースコードからビルドする場合（任意）

エンジン本体の開発やカスタムビルドを行う場合のみ、Rust 1.85 以降（2024 edition）が必要です。

```bash
git clone https://github.com/ongaeshi/usakame.git
cd usakame
cargo build --release
# 生成された target/release/uk を PATH の通った場所へ配置
```

公式配布版と同じく `uk.wasm` を内蔵した単一バイナリをビルドする場合は、`wasm32-unknown-unknown` ターゲットを追加したうえで環境変数 `UK_EMBED_WASM_PATH` を渡します。

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --bin uk
UK_EMBED_WASM_PATH=target/wasm32-unknown-unknown/release/uk.wasm cargo build --release
```

---

## 2. 最初のプロジェクトを作って動かす

導入が終わったら、`uk new` でテンプレートプロジェクトを作成し、`uk run` で起動します。

```bash
uk new hello_game
cd hello_game
uk run
```

ウィンドウが開き、テンプレートのゲームが 60 FPS で動作します。ここで `game.rb` を開いたまま、別ターミナルからアセットプレビューも試せます。

```bash
uk preview game.rb
```

`uk preview` は 1 つのウィンドウ内で `SPR`・`SFX`・`MAP` の各リソースをタブ切り替え（`Ctrl+Tab`）で確認できるライブプレビューです。ファイルを保存するとプレビューも即座に更新されます。

---

## 3. ホットリロードを体験する

`uk run` のウィンドウを開いたまま、エディタで `game.rb` の色番号や移動速度、表示テキストを 1 行書き換えて保存してください。

ウィンドウを閉じなくても、数ミリ秒で新しいコードが反映されます。その際、実行中のシーンオブジェクトや変数（キャラクターの位置やスコアなど）は破棄されず維持されるため、ステージ途中の挙動を調整しながらそのまま確認できます。

最初から初期化してやり直したいときは、実行ウィンドウ上で `F5` または `Ctrl+R`（macOS では `Cmd+R`）を押します。

### よく使うデバッグショートカット

| キー | 動作 |
| :--- | :--- |
| `F3` | 右下の FPS 表示を切り替え |
| `F5` / `Ctrl+R` (`Cmd+R`) | ゲームを先頭からリスタート |
| `F12` | ピクセルパーフェクトな PNG スクリーンショットを `screenshots/` へ保存 |
| `F8` / `F9` | `F8` で GIF 録画起点をリセット、`F9` で直近最大 10 秒をアニメーション GIF 保存 |

---

## 次のステップ

- **自分の手でミニゲームを 1 本完成させたい**: [実践チュートリアル（全 5 ステップ）](/tutorial/) へ進むと、ゲームループ・ドット絵・タイルマップ・サウンド・Web 公開まで順に学べます。
- **AI エージェントと組んで開発したい**: [AI エージェント開発ガイド](/guide/ai-agents) で `uk new` が生成するスキルと検証ループの使い方を確認できます。
- **既存サンプルを動かしてみたい**: 任意のフォルダで `uk examples ./examples` を実行すると、内蔵のサンプルゲーム一式を展開できます。
