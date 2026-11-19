#!/bin/sh
# Installs the Kaleidoskop for the current user (no root needed):
#   programs and data -> ~/.local/share/kaleidoskop
#   commands          -> ~/.local/bin/kaleidoskop, ~/.local/bin/kaleidoskop-term
#   start menu entry  -> ~/.local/share/applications/kaleidoskop.desktop
set -e
here="$(cd "$(dirname "$0")" && pwd)"
dest="$HOME/.local/share/kaleidoskop"
mkdir -p "$dest/assets" "$HOME/.local/bin" "$HOME/.local/share/applications"
cp "$here/kaleidoskop" "$here/kaleidoskop-term" "$here/kaleidoskop.html" "$here/uninstall.sh" "$dest/"
cp "$here/assets/pieces.json" "$here/assets/pieces.bin" "$here/assets/icon.png" "$dest/assets/"
for apk in "$here"/android/kaleidoskop*.apk; do [ -f "$apk" ] && cp "$apk" "$dest/kaleidoskop-android.apk"; done
chmod +x "$dest/kaleidoskop" "$dest/kaleidoskop-term" "$dest/uninstall.sh"
ln -sf "$dest/kaleidoskop" "$HOME/.local/bin/kaleidoskop"
ln -sf "$dest/kaleidoskop-term" "$HOME/.local/bin/kaleidoskop-term"
cat > "$HOME/.local/share/applications/kaleidoskop.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Kaleidoskop
Comment=Real-time kaleidoscope with Blender-rendered glass, mirror tunnel and music reaction
Exec=$dest/kaleidoskop
Icon=$dest/assets/icon.png
Terminal=false
Categories=Graphics;
Actions=Window;

[Desktop Action Window]
Name=Start in a window
Exec=$dest/kaleidoskop --fenster
DESK
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
echo "Installed."
echo "  Graphical app:   kaleidoskop   (or 'Kaleidoskop' in the start menu)"
echo "  Terminal:        kaleidoskop-term"
echo "  Browser version: $dest/kaleidoskop.html"
echo "  Android app:     $dest/kaleidoskop-android.apk (copy it to a phone and open it there)"
case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *) echo "Note: $HOME/.local/bin is not in your PATH. Add it, or start the programs from $dest." ;;
esac
