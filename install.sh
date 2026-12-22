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

DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}"

# App icon (hicolor theme) and desktop launcher pointing at the installed binary.
install -Dm644 "$ROOT/app/assets/icons/refect/refect.svg" "$DATA_DIR/icons/hicolor/scalable/apps/refect.svg"
for size in 16 22 24 32 48 64 128 256 512; do
  install -Dm644 "$ROOT/app/assets/icons/refect/refect-$size.png" "$DATA_DIR/icons/hicolor/${size}x${size}/apps/refect.png"
done
mkdir -p "$DATA_DIR/applications"
cat > "$DATA_DIR/applications/refect.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Refect
Comment=Parametric equalizer
Exec="$BIN_DIR/refect"
Icon=refect
Terminal=false
Categories=AudioVideo;Audio;
StartupWMClass=refect
EOF
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA_DIR/applications" >/dev/null 2>&1 || true
echo "Installed app icon, desktop launcher and preset skill"

# The agent skill for operating Refect with refect-cli.
install -Dm644 "$ROOT/skills/refect/SKILL.md" "$CONFIG_DIR/opencode/skills/refect/SKILL.md"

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
