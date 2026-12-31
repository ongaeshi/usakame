#!/bin/sh
# Usakame (uk) official installer for macOS and Linux
# Usage:
#   curl -fsSL https://usakame.ongaeshi.me/install.sh | sh
# Optional environment variables:
#   UK_VERSION      Release tag to install (default: v1.0.0; use "latest" for nightly)
#   UK_INSTALL_DIR  Destination directory (default: $HOME/.local/bin)

set -eu

REPO="ongaeshi/usakame"
VERSION="${UK_VERSION:-v1.0.0}"
INSTALL_DIR="${UK_INSTALL_DIR:-$HOME/.local/bin}"

say() {
    printf '%s\n' "$*"
}

err() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

need_cmd() {
    if ! command -v "$1" >/dev/null 2>&1; then
        err "Required command '$1' was not found. Please install it and retry."
    fi
}

need_cmd curl
need_cmd tar
need_cmd uname
need_cmd mktemp

OS="$(uname -s)"
ARCH="$(uname -m)"
ASSET=""

case "$OS" in
    Linux)
        case "$ARCH" in
            x86_64|amd64)
                ASSET="uk-linux-x86_64.tar.gz"
                ;;
            *)
                err "Unsupported Linux architecture: $ARCH. Prebuilt binaries are available for x86_64. You can build from source with Rust 1.85+: https://github.com/$REPO"
                ;;
        esac
        ;;
    Darwin)
        case "$ARCH" in
            arm64|aarch64)
                ASSET="uk-macos-arm64.tar.gz"
                ;;
            x86_64)
                # Detect Apple Silicon running inside a Rosetta 2 shell
                if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || printf '0')" = "1" ]; then
                    say "Detected Apple Silicon Mac running under Rosetta 2; installing native macOS arm64 binary."
                    ASSET="uk-macos-arm64.tar.gz"
                else
                    printf '%s\n' \
                        "Error: Prebuilt macOS binaries are currently provided for Apple Silicon (arm64) only." \
                        "" \
                        "If you are on an Apple Silicon Mac inside a Rosetta 2 terminal, run in a native arm64 shell (arch -arm64 sh)." \
                        "If you are on an Intel Mac (x86_64), please build from source with Rust 1.85+:" \
                        "" \
                        "  git clone https://github.com/$REPO.git" \
                        "  cd usakame" \
                        "  cargo build --release" \
                        "  cp target/release/uk \"$INSTALL_DIR/uk\"" >&2
                    exit 1
                fi
                ;;
            *)
                err "Unsupported macOS architecture: $ARCH. Please build from source: https://github.com/$REPO"
                ;;
        esac
        ;;
    *)
        err "Unsupported OS: $OS. On Windows, run: irm https://usakame.ongaeshi.me/install.ps1 | iex"
        ;;
esac

DOWNLOAD_URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"

TMP_DIR="$(mktemp -d)"
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

ARCHIVE_PATH="$TMP_DIR/$ASSET"

say "Downloading Usakame ($VERSION) from:"
say "  $DOWNLOAD_URL"
curl -fsSL "$DOWNLOAD_URL" -o "$ARCHIVE_PATH"

say "Extracting $ASSET..."
tar -xzf "$ARCHIVE_PATH" -C "$TMP_DIR"

if [ ! -f "$TMP_DIR/uk" ]; then
    err "Archive did not contain expected 'uk' binary."
fi

mkdir -p "$INSTALL_DIR"
cp "$TMP_DIR/uk" "$INSTALL_DIR/uk"
chmod +x "$INSTALL_DIR/uk"

if [ "$OS" = "Darwin" ] && command -v xattr >/dev/null 2>&1; then
    xattr -d com.apple.quarantine "$INSTALL_DIR/uk" 2>/dev/null || true
fi

say ""
say "Installed uk to: $INSTALL_DIR/uk"

if "$INSTALL_DIR/uk" --version >/dev/null 2>&1; then
    say "Version: $("$INSTALL_DIR/uk" --version)"
fi

case ":${PATH:-}:" in
    *":$INSTALL_DIR:"*)
        ;;
    *)
        SHELL_NAME="$(basename "${SHELL:-sh}")"
        say ""
        say "NOTE: '$INSTALL_DIR' is not currently in your PATH."
        case "$SHELL_NAME" in
            zsh)
                say "Run the following command to add it to ~/.zshrc:"
                say "  echo 'export PATH=\"$INSTALL_DIR:\$PATH\"' >> ~/.zshrc && source ~/.zshrc"
                ;;
            bash)
                say "Run the following command to add it to ~/.bashrc:"
                say "  echo 'export PATH=\"$INSTALL_DIR:\$PATH\"' >> ~/.bashrc && source ~/.bashrc"
                ;;
            fish)
                say "Run the following command to add it to fish:"
                say "  fish_add_path \"$INSTALL_DIR\""
                ;;
            *)
                say "Add the following line to your shell profile:"
                say "  export PATH=\"$INSTALL_DIR:\$PATH\""
                ;;
        esac
        ;;
esac

say ""
say "Get started with:"
say "  uk new myapp && cd myapp && uk run"
