---
title: Install & Quick Start
description: Install Usakame (uk) with zero Rust or Ruby setup required, create your first project, and experience state-preserving hot reload in minutes.
sourceSha256: 78d60150c38383df8b27cc132d69b85a05b25dd34244a2a6c79753be4666e8ab
---

# Install & Quick Start

You do not need a Rust or Ruby toolchain to use Usakame. Installing the single prebuilt `uk` binary (`uk.exe` on Windows) gives you native execution, live asset previews, WebAssembly export, and standalone single-binary builds out of the box.

Official binaries bundle a compressed release build of `uk.wasm`, so `uk browser` and `uk export web` work without installing any extra tools.

## 1. Install the Binary

### One-Liner Install (Recommended)

Use the official installer script to download the stable release (`v1.0.0`) binary, place it on disk, and configure your `PATH` in a single command.

#### Windows (x64 / PowerShell)

```powershell
irm https://usakame.ongaeshi.me/install.ps1 | iex
```

This installs `uk.exe` to `%LOCALAPPDATA%\Programs\usakame`, appends it to your User `Path`, and updates `$env:Path` in the current PowerShell session so you can run `uk --version` and `uk new hello_game` immediately in the same window.

#### macOS (Apple Silicon) / Linux (x64)

```sh
curl -fsSL https://usakame.ongaeshi.me/install.sh | sh
```

This installs `uk` to `$HOME/.local/bin/uk` (and clears the macOS Gatekeeper quarantine attribute automatically). If `$HOME/.local/bin` is not yet in your `PATH`, the script prints the exact command for your shell.

::: tip Customizing version or install directory
By default, the stable `v1.0.0` release is installed. Set `UK_VERSION` (e.g., `UK_VERSION=v1.0.0`, or `UK_VERSION=latest` for the nightly development build) to install another release tag, or `UK_INSTALL_DIR` to choose a custom destination folder.
:::

---

### Manual Download (GitHub Releases)

If you prefer installing manually, download the archive for your OS from [GitHub Releases (v1.0.0)](https://github.com/ongaeshi/usakame/releases/tag/v1.0.0) and place `uk` (or `uk.exe`) in a directory on your `PATH`.

::: info Development Build (Nightly)
To try the bleeding-edge development build, use [Latest Development Build](https://github.com/ongaeshi/usakame/releases/tag/latest) (or set `UK_VERSION=latest` when running the installer).
:::

### Windows (x64 / PowerShell)

```powershell
# Create install directory and extract the v1.0.0 ZIP
$dir = "$HOME\bin"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Invoke-WebRequest -Uri "https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-windows-x86_64.zip" -OutFile "$dir\uk.zip"
Expand-Archive -Path "$dir\uk.zip" -DestinationPath $dir -Force
Remove-Item "$dir\uk.zip"

# Add to User PATH (if not already present)
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath -notlike "*$dir*") {
  [Environment]::SetEnvironmentVariable("Path", "$userPath;$dir", "User")
}
```

Open a new PowerShell window and verify that `uk --help` runs.

### macOS (Apple Silicon)

```bash
mkdir -p "$HOME/.local/bin"
curl -fsSL https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-macos-arm64.tar.gz \
  | tar -xz -C "$HOME/.local/bin" uk
chmod +x "$HOME/.local/bin/uk"
```

Because macOS release binaries are unsigned, Gatekeeper may block the first run. Clear the quarantine attribute before running:

```bash
xattr -d com.apple.quarantine "$HOME/.local/bin/uk"
```

If `$HOME/.local/bin` is not on your `PATH`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc`.

### Linux (x64)

```bash
mkdir -p "$HOME/.local/bin"
curl -fsSL https://github.com/ongaeshi/usakame/releases/download/v1.0.0/uk-linux-x86_64.tar.gz \
  | tar -xz -C "$HOME/.local/bin" uk
chmod +x "$HOME/.local/bin/uk"
```

### Building from Source (Optional)

Only needed if you want to hack on the engine itself or build for another target (requires Rust 1.85+, 2024 edition):

```bash
git clone https://github.com/ongaeshi/usakame.git
cd usakame
cargo build --release
# Place target/release/uk somewhere on your PATH
```

To embed a compressed `uk.wasm` inside the binary just like official releases, add the `wasm32-unknown-unknown` target and pass `UK_EMBED_WASM_PATH`:

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --bin uk
UK_EMBED_WASM_PATH=target/wasm32-unknown-unknown/release/uk.wasm cargo build --release
```

---

## 2. Create & Run Your First Project

Once installed, scaffold a project with `uk new` and launch it with `uk run`:

```bash
uk new hello_game
cd hello_game
uk run
```

A window opens running the starter game at 60 FPS. You can also launch the live asset preview from another terminal while editing `game.rb`:

```bash
uk preview game.rb
```

`uk preview` opens a single hot-reloading window with `SPR`, `SFX`, and `MAP` tabs (`Ctrl+Tab`) that updates immediately whenever you save.

---

## 3. Experience Hot Reload

Leave the `uk run` window open, edit a color index, speed value, or text string in `game.rb`, and save.

Your change takes effect in milliseconds without closing the window—and your active scene object and variables (player position, score, etc.) are preserved so you can tune mid-stage behavior in place.

Whenever you want a clean restart from the beginning, press `F5` or `Ctrl+R` (`Cmd+R` on macOS) in the game window.

### Handy Debug Shortcuts

| Key | Action |
| :--- | :--- |
| `F3` | Toggle live FPS counter in the bottom-right |
| `F5` / `Ctrl+R` (`Cmd+R`) | Restart the game from scratch |
| `F12` | Save a pixel-perfect PNG screenshot to `screenshots/` |
| `F8` / `F9` | Reset GIF recording start (`F8`); save last up to 10s as an animated GIF (`F9`) |

---

## Next Steps

- **Build a complete mini-game by hand**: Follow the [Hands-On Tutorial (5 Steps)](/en/tutorial/) covering the game loop, pixel art, tilemaps, sound, and web publishing.
- **Pair with an AI coding agent**: Read the [AI Agent Development Guide](/en/guide/ai-agents) to learn how `uk new` skills and headless verification loops work.
- **Explore bundled examples**: Run `uk examples ./examples` in any folder to extract all built-in sample games.
