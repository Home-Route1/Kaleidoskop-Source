#!/bin/sh
# Removes the Kaleidoskop installed by install.sh. Saved settings stay unless you pass --all.
rm -f "$HOME/.local/bin/kaleidoskop" "$HOME/.local/bin/kaleidoskop-term" "$HOME/.local/share/applications/kaleidoskop.desktop"
rm -rf "$HOME/.local/share/kaleidoskop"
if [ "$1" = "--all" ]; then
  rm -rf "$HOME/.config/kaleidoskop"
fi
echo "Kaleidoskop removed."
