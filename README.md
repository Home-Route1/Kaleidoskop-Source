# Kaleidoskop – source code

A real-time kaleidoscope for Linux, Android, the terminal and the browser: Blender-rendered glass pieces
tumble with rigid-body physics in a mirror chamber, with a flight through a mirror tunnel, music reaction,
equalizer displays and an always-OLED look. The on-screen texts are in German.

This is the private source repository. Releases (program files only) are published separately.

## How this was made

Kaleidoskop was created with substantial help from AI. Its author came up with the idea and directed the
project – what to build, how it should look and feel, what to change – and tested every version on real
computers and phones. Almost all of the program code, the shaders, the Blender scripts and the
documentation in this repository were written by Claude, an AI assistant made by Anthropic, in a long
conversation following those directions and feedback. The glass pieces are procedural models rendered in
Blender by the scripts in `blender/`; the project contains no third-party artwork apart from the fonts
bundled by its open-source dependencies (see the generated third-party notices).

## Layout

| Path | Contents |
|---|---|
| `kaleidoskop-app/` | Rust code shared by the Linux and Android apps (`src/lib.rs`), the terminal version (`src/bin/kaleidoskop-term.rs`), WGSL shaders, Android scaffolding (`android/`), the browser version (`web/kaleidoskop.html`), tools |
| `kaleidoskop-app/assets/` | the 110 glass pieces (`pieces.json`, `pieces.bin`, stored with Git LFS) and the icon |
| `blender/` | scripts that model and render the glass pieces with Eevee (`render_pieces.py`) and pack them for the app (`pack_pieces.py`) |
| `packaging/` | install/uninstall scripts, release README and license, `release.sh` |

## Building

- Linux: `cd kaleidoskop-app && cargo build --release`, then `./start.sh` (needs a current Rust toolchain from rustup.rs).
- Android: `cd kaleidoskop-app && ./android/build-apk.sh` (needs the Android SDK with NDK in `~/Android/Sdk`, a JDK and `cargo-ndk`).
- Everything for a release: `packaging/release.sh` – builds the portable Linux programs, the APK and the
  third-party notices, and writes the release files to `dist/` (without any source code).
- Tests: `cd kaleidoskop-app && cargo test --release`.

After cloning, fetch the glass pieces with `git lfs pull` if they show up as small pointer files.

## Versions

Every delivery gets a new version in `kaleidoskop-app/Cargo.toml` (1.17.0 → 1.18.0 …); `build-apk.sh` derives
the Android version from it and the menus show it.

## License

The source code is under the MIT License (`LICENSE`). Released program files are distributed under
`packaging/LICENSE-binaries.txt` together with `THIRD-PARTY-NOTICES.md`, which `release.sh` generates with
`kaleidoskop-app/tools/third_party_notices.py` from the dependencies actually built into the programs.
