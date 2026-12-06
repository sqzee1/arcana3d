#!/bin/sh
# Builds Arcana 3D and installs it for the current user: binary, icon and
# application menu entry. Run it again after changing the code.
set -eu
cd "$(dirname "$0")"

BIN="$HOME/.local/bin"
ICONS="$HOME/.local/share/icons/hicolor/256x256/apps"
APPS="$HOME/.local/share/applications"

cargo build --release
mkdir -p "$BIN" "$ICONS" "$APPS"
install -m 755 target/release/arcana3d "$BIN/arcana3d"
install -m 644 assets/icon.png "$ICONS/arcana3d.png"

cat > "$APPS/arcana3d.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Arcana 3D
GenericName=Low-poly 3D editor
GenericName[pt_BR]=Editor 3D low poly
Comment=Low-poly modeling with pixel-art painting
Comment[pt_BR]=Modelagem low poly com pintura em pixel art
Exec="$BIN/arcana3d"
Icon=arcana3d
Terminal=false
Categories=Graphics;3DGraphics;
Keywords=3d;pixel;pixelart;lowpoly;modeling;texture;
Keywords[pt_BR]=3d;pixel;pixelart;lowpoly;modelagem;textura;
StartupWMClass=arcana3d
DESKTOP

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "Arcana 3D installed: $BIN/arcana3d"
