#!/bin/sh
# Starts the kaleidoscope in fullscreen; with --fenster it runs in a window.
cd "$(dirname "$0")"
[ -x target/release/kaleidoskop-app ] || "$HOME/.cargo/bin/cargo" build --release
exec ./target/release/kaleidoskop-app "$@"
