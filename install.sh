#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
PLUGIN_SRC="$ROOT/plugins/othmane.refect"
PLUGIN_DST="$HOME/.config/omarchy/plugins/othmane.refect"

echo "Building Refect (release)..."
cargo build --release --manifest-path "$ROOT/Cargo.toml"

install -Dm755 "$ROOT/target/release/refect" "$BIN_DIR/refect"
install -Dm755 "$ROOT/target/release/refect-cli" "$BIN_DIR/refect-cli"
echo "Installed refect and refect-cli to $BIN_DIR"

if [ -d /usr/share/omarchy ] || [ -n "${OMARCHY_PATH:-}" ] || command -v omarchy >/dev/null 2>&1; then
  mkdir -p "$(dirname "$PLUGIN_DST")"
  rm -rf "$PLUGIN_DST"
  cp -R "$PLUGIN_SRC" "$PLUGIN_DST"
  echo "Installed Omarchy plugin to $PLUGIN_DST"

  if command -v omarchy >/dev/null 2>&1; then
    if ! omarchy plugin validate "$PLUGIN_DST"; then
      echo "Warning: plugin validation failed; leaving plugin files in place." >&2
    fi
    # Place it on the right of the bar if it is not there yet.
    omarchy plugin enable othmane.refect right >/dev/null 2>&1 \
      || omarchy-shell shell putBarWidget othmane.refect '{"section":"right"}' >/dev/null 2>&1 \
      || true
  fi

  if command -v omarchy-restart-shell >/dev/null 2>&1; then
    omarchy-restart-shell >/dev/null 2>&1 || true
    echo "Restarted Omarchy shell"
  fi
else
  echo "Omarchy not detected; skipped bar plugin install."
fi

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Note: $BIN_DIR is not on PATH; add it to run refect and refect-cli directly." ;;
esac
