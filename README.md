# Kaleidoskop – source code

A real-time kaleidoscope for Linux, Android, the terminal and the browser: Blender-rendered glass pieces
tumble with rigid-body physics in a mirror chamber, with a flight through a mirror tunnel, music reaction,
equalizer displays and an always-OLED look. The on-screen texts are in German.

This is the source code. Ready-to-use program files are published in [Kaleidoskop-Releases](https://github.com/Home-Route1/Kaleidoskop-Releases/releases).
Contributions are welcome – see [CONTRIBUTING.md](CONTRIBUTING.md); to report a security problem, see
[SECURITY.md](SECURITY.md).

## How this was made

Kaleidoskop was created with substantial help from AI. Steffen Berg came up with the idea and directed the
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

## Android signing

Android only installs an update if it is signed with the same key as the installed app, so all public APKs
must be signed with the same release key. The key lives outside the repository in
`~/.android/kaleidoskop-release.jks` (alias `kaleidoskop`; another path can be set with `KALEIDOSKOP_KEYSTORE`).
`build-apk.sh` signs with it and asks for its password (or reads it from `KALEIDOSKOP_KS_PASS`); without it,
the APK is signed with the development key for testing, and `release.sh` refuses to build a release.

Created once with:

```
~/.local/jdk/jdk-*/bin/keytool -genkeypair -keystore ~/.android/kaleidoskop-release.jks -alias kaleidoskop \
    -keyalg RSA -keysize 4096 -validity 36500 -dname "CN=mimiundmomotv-wq, O=Kaleidoskop"
```

The existing key was created with `CN=mimiundmomotv-wq`, the GitHub account's former name (now `Home-Route1`).
That name is only a label inside the certificate: **never create a new key because of it**, or the installed
app could no longer be updated.

**Keep a backup of the key file and its password** (password manager, USB stick). If either is lost, no
updates can be published for the installed app; users would have to uninstall and reinstall.

## Versions

Every delivery gets a new version in `kaleidoskop-app/Cargo.toml` (1.17.0 → 1.18.0 …); `build-apk.sh` derives
the Android version from it and the menus show it.

## License

Kaleidoskop is under the MIT License (`LICENSE`), both the source code and the released program files.
Releases also include `THIRD-PARTY-NOTICES.md` with the licenses of all open-source components built into the
programs; `release.sh` generates it with `kaleidoskop-app/tools/third_party_notices.py`.
