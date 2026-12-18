# Contributing to Kaleidoskop

Thanks for your interest! Bug reports, ideas and pull requests are welcome.

Kaleidoskop was created with substantial help from an AI assistant (Claude by Anthropic) – see "How this was
made" in the [README](README.md). Contributions written with or without AI help are equally welcome; please
review and test what you submit. If you work with an AI coding agent, point it to [AGENTS.md](AGENTS.md)
(Claude Code reads it through `CLAUDE.md`): it lists the build and test commands, how to check changes and the
project's conventions.

## How contributions work

1. Open an issue for bugs and larger ideas first, so we can agree on the approach.
2. Fork the repository, create a branch, make your change.
3. Run the tests (`cd kaleidoskop-app && cargo test --release`) and try the change in the app.
4. Open a pull request against `main` and describe what you changed and how you tested it.

The maintainer reviews and merges pull requests and publishes official releases in
[Kaleidoskop-Releases](https://github.com/Home-Route1/Kaleidoskop-Releases). Only official releases are signed
with the maintainer's Android release key.

By contributing, you agree that your contribution is licensed under the [MIT License](LICENSE) of this
project.

The app's on-screen texts are in German; documentation is in English. Many code comments are still in
German – translations into English are a welcome contribution.

## Getting the code

The glass pieces (`kaleidoskop-app/assets/pieces.bin`, `kaleidoskop-app/android/assets/pieces.bin`) are stored
with [Git LFS](https://git-lfs.com/). Install it before cloning:

```
git lfs install
git clone https://github.com/Home-Route1/Kaleidoskop-Source.git
cd Kaleidoskop-Source
git lfs pull
```

If the `.bin` files are only a few hundred bytes, they are LFS pointers: run `git lfs pull`.

## Building on Linux

Requirements: a current Rust toolchain from [rustup.rs](https://rustup.rs) (the code uses Rust edition 2024;
it is developed with Rust 1.99) and a C toolchain (`build-essential` on Debian/Ubuntu).

```
cd kaleidoskop-app
cargo build --release
./start.sh              # fullscreen; ./start.sh --fenster for a window
cargo run --release --bin kaleidoskop-term    # terminal version
```

At runtime the graphical app needs Vulkan or OpenGL 3.3 drivers. Optional: `parec` (packages
`pulseaudio-utils` / `pipewire-pulse`) for the music reaction, `ffmpeg` for video recording.

Useful for testing without a window:

```
./target/release/kaleidoskop-app --capture frames --frames 60 --every 30   # renders PNG frames
./target/release/kaleidoskop-app --bench --profile --frames 300 --fps 60    # timings
cargo test --release
```

The browser version is a single self-contained file, `kaleidoskop-app/web/kaleidoskop.html`: open it in a
browser.

## Building the Android app

Requirements (versions it is developed with in brackets):

- Rust targets: `rustup target add aarch64-linux-android x86_64-linux-android`
- [cargo-ndk](https://github.com/bbqsrc/cargo-ndk): `cargo install cargo-ndk` (4.1)
- Android SDK with NDK, build-tools and a platform (NDK 30, build-tools 37, platform 37), by default in
  `~/Android/Sdk`, otherwise set `ANDROID_HOME`
- a JDK (21), found via `JAVA_HOME` or in `~/.local/jdk`

```
cd kaleidoskop-app
./android/build-apk.sh        # -> android/out/kaleidoskop-v<version>.apk
```

**Signing:** without a release key, the script signs the APK with an Android development key, which it creates
automatically in `~/.android/debug.keystore`. That is all you need for testing. Your APK can't be installed over
the official release (and vice versa), because Android only installs updates signed with the same key –
uninstall one before installing the other.

**Publishing your own build or fork:** use your own release key and your own package name, so your app can be
installed next to the official one and users can tell them apart:

```
keytool -genkeypair -keystore ~/my-release.jks -alias myalias -keyalg RSA -keysize 4096 -validity 36500 \
    -dname "CN=Your Name"
KALEIDOSKOP_KEYSTORE=~/my-release.jks KALEIDOSKOP_KEY_ALIAS=myalias \
KALEIDOSKOP_PACKAGE=io.github.yourname.kaleidoskop ./android/build-apk.sh
```

Keep your key and its password safe: without them you can't publish updates for your app.

## Releases (maintainer)

`packaging/release.sh` builds all release files into `dist/` (portable Linux programs, APK, browser version and
`THIRD-PARTY-NOTICES.md`) and refuses to build a release without the release key.

## Project layout

See the [README](README.md) and [kaleidoskop-app/README.md](kaleidoskop-app/README.md).
