# AGENTS.md – notes for AI coding agents

Kaleidoskop is a real-time kaleidoscope in Rust (wgpu, winit, egui, rapier2d) for Linux and Android, plus a
terminal version and a self-contained browser version. Most of it was written by an AI assistant under the
direction of its maintainer, Steffen Berg; contributions made with AI help are welcome (see CONTRIBUTING.md).
Read README.md and kaleidoskop-app/README.md for the layout.

## Commands

All Rust commands run in `kaleidoskop-app/`.

| What | Command |
|---|---|
| Build desktop app | `cargo build --release` |
| Run (window) | `./start.sh --fenster` |
| Terminal version | `cargo run --release --bin kaleidoskop-term` |
| Tests | `cargo test --release` |
| Check Android code | `cargo check --release --lib --target aarch64-linux-android` |
| Build APK (debug key if no release key) | `./android/build-apk.sh` |
| Render frames without a window | `./target/release/kaleidoskop-app --capture DIR --frames 60 --every 30 --size 1280x720` |
| Benchmark | `./target/release/kaleidoskop-app --bench --profile --frames 300 --size 1920x1080` |
| Terminal render to PNG | `./target/release/kaleidoskop-term --bench 160x45 --png out.png` (flags: `--tunnel`, `--half`, `--bars`, `--eq STYLE`) |

The glass pieces (`*.bin`) are Git LFS files; run `git lfs pull` if they are tiny pointer files.

## Checking changes

- Visual changes: render with `--capture` and look at the PNGs; compare before/after. Settings for a capture
  can be passed as JSON: `KAL_TEST_SET='{"tunnel":false,"size":0.3}'`. Music can be simulated with
  `KAL_TEST_BEAT=128` (beats per minute).
- Use a temporary `HOME`/`XDG_CONFIG_HOME` when running the app in tests, so the user's settings
  (`~/.config/kaleidoskop/`) are not overwritten.
- Other test hooks (environment variables read in `src/`): `KAL_TEST_QUIT` (quit after N seconds),
  `KAL_TEST_OPEN` (open menu sections), `KAL_TOUCH_UI` (touch menu on desktop), `KAL_TEST_PAGE`,
  `KAL_TEST_DEVICE` (audio source for `parec`), `KAL_FPS` (print frame rate).
- Android changes must at least pass `cargo check` for `aarch64-linux-android`; GPU cost matters there – phone
  GPUs stall long before desktop ones do (see the lattice shortcut in `src/contents.rs` and `mirror.wgsl`).

## Conventions

- Match the surrounding code: naming, idiom and comment density. Existing code comments are in German; new
  comments may be in English. All documentation (README, CONTRIBUTING, docs) is in English.
- The app's on-screen texts (menus, help line) are in German – keep it that way.
- Every release bumps the minor version in `kaleidoskop-app/Cargo.toml` (1.18.0 → 1.19.0); `build-apk.sh` derives
  the Android version from it and the menus show it.
- Shaders are WGSL in `src/shaders/`; the settings struct with defaults is in `src/settings.rs`; equalizer
  styles are shared between app and terminal in `src/eqbars.rs`.
- Don't use trademarks in names shown to users.
- The apps don't use the network; keep it that way unless discussed first.

## Never

- Never commit signing keys, passwords or tokens. The Android release key lives only on the maintainer's
  machine; builds without it fall back to the development key.
- Never commit build output (`target/`, `android/out/`, `dist/`).
- Never put source code into release packages; `packaging/release.sh` builds releases and checks this.
- Don't change the Android package name `de.kaleidoskop.app` in the official app; forks set their own with
  `KALEIDOSKOP_PACKAGE` (see CONTRIBUTING.md).
