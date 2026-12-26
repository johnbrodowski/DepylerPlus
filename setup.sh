#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

echo "============================================================"
echo "  DepylerPlus — One-Click Setup (macOS / Linux)"
echo "============================================================"

if ! command -v cargo >/dev/null 2>&1; then
    if [ -x "$HOME/.cargo/bin/cargo" ]; then
        export PATH="$HOME/.cargo/bin:$PATH"
    else
        echo "Rust / Cargo not found. Install Rust with:"
        echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
        exit 1
    fi
fi

echo "Building depyler-engine (release)..."
cargo build --release -p depyler-engine

TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cp "$TARGET_DIR/release/depyler-engine" "$PWD/depyler-engine"
chmod +x "$PWD/depyler-engine"

echo ""
echo "Ready! Standalone binary saved to: $PWD/depyler-engine"
echo "Run ./depyler-engine anytime to open the interactive prompt."
echo ""

if [ "${1:-}" != "--no-launch" ]; then
    exec "$PWD/depyler-engine"
fi
