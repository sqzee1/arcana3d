#!/bin/sh
# Compila o Arcana 3D e instala para o usuário atual: binário, ícone e
# entrada no menu de aplicativos. Rode de novo depois de alterar o código.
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
GenericName=Editor 3D low poly
Comment=Modelagem low poly com pintura em pixel art
Exec="$BIN/arcana3d"
Icon=arcana3d
Terminal=false
Categories=Graphics;3DGraphics;
Keywords=3d;pixel;pixelart;lowpoly;modelagem;textura;
StartupWMClass=arcana3d
DESKTOP

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
echo "Arcana 3D instalado: $BIN/arcana3d"
