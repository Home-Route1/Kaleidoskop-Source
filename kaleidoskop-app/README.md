# Kaleidoskop – app

Real-time simulation of a kaleidoscope: glass pieces tumble with physically correct rigid-body physics,
light falls through a frosted screen and is refracted by the glass. The same code runs on Linux and Android;
the terminal version shares the physics and the glass pieces. The on-screen texts are in German.

## Running

```
./start.sh            # fullscreen
./start.sh --fenster  # in a window
```

## Controls

| Input | Action |
|---|---|
| Drag with mouse/touchpad | turn the chamber like a ring |
| Mouse wheel | nudge the chamber |
| Ctrl + mouse wheel | zoom |
| Space | automatic rotation on/off |
| Arrow keys | turn by hand |
| M / Shift+M | next / previous mirror system |
| T | mirror tunnel / classic |
| E | eyepiece on/off |
| O | loose pieces / pieces in oil |
| S | shake |
| N | refill |
| P | party |
| B | equalizer display: next style, after the last one off |
| R | record a video |
| + / − | zoom (hold to zoom continuously) |
| F, Esc | fullscreen on/off |
| H | menu on/off |
| Q | quit |

Settings are saved in `~/.config/kaleidoskop/settings.json`.

## Structure

- `src/physics.rs`: object chamber with Rapier (rigid bodies, evenly rotating wall, oil with buoyancy)
- `src/pieces.rs`: shapes and material maps of the glass pieces (thickness, slope, frosting, facets)
- `src/contents.rs`: chamber contents and mirror geometry, including the lattice shortcut for far zoom
- `src/shaders/cell.wgsl`: light behind the frosted screen, absorption, refraction, glints
- `src/shaders/mirror.wgsl`: mirroring by folding back, light loss per reflection, seams, supersampling
- `src/shaders/tunnel.wgsl`: the mirror tunnel
- `src/shaders/filter.wgsl`, `tone.wgsl`: glow and tone mapping (Khronos PBR Neutral), OLED look
- `src/sim.rs`: fixed time steps, interpolated frames, motion blur, music pulse
- `src/audio.rs`: music analysis (levels, spectrum, beats, tempo, drops) from `parec` or the microphone
- `src/eqbars.rs`: equalizer displays shared by the graphical app and the terminal version
- `src/ui.rs`, `src/touch_ui.rs`: desktop menu and Android touch menu
- `src/android.rs`: Android entry point, sensors (tilt, shake), back key
- `src/bin/kaleidoskop-term.rs`: the terminal version
- `web/kaleidoskop.html`: the browser version (WebGL, self-contained)
- `tools/third_party_notices.py`: collects the licenses of all components built into the programs

## Testing without a window

```
./target/release/kaleidoskop-app --capture frames --frames 60 --every 30
./target/release/kaleidoskop-app --bench --profile --frames 300 --fps 60
cargo test --release
```

## Terminal version

```
kaleidoskop-term            # in the current terminal, Q quits
kaleidoskop-term --fps 30   # limit the frame rate
```

Block characters in 24-bit color, the same physics and the same Blender pieces as the graphical app.
Terminal size changes are applied immediately.

- **Fine raster** (default): sextant blocks, 2 × 3 pixels per character with two fitted colors – three times
  as fine as half blocks. Needs a terminal that draws sextants (Konsole, kitty, WezTerm, foot, recent
  GNOME Terminal); otherwise press F for half blocks.
- **Always OLED**: black background – the light behind the glass drops away and only the colors glow – with
  full color strength and more contrast.
- **Afterglow**: bright parts fade out softly instead of disappearing (G: off, short, medium, long).
- **Music**: listens like Cava to what is playing (`parec`) or to the microphone. The bass makes the picture
  pulse, beats give the rotation a push, and an equalizer runs along the bottom in nine styles that B cycles
  through (then off): Cava (smooth gradient bars), Hi-Fi LED (fine green/red glowing lines), Hi-Fi blue (ice
  blue with a dot scale), rainbow, mirror (growing up and down from a center line), two analog VU meters with
  needles for left and right, and "VU Neon": two round gauges on dark glass with a glowing segment ring, a neon
  needle with a light trail, peak marker, peak LED and dB readout, the bezel pulsing with the beat. Both VU
  styles also come in a small version in the bottom right corner. The scale only reaches as high as the bars
  have recently gone. A chosen style always stays on screen, resting when there is no sound. Also in the
  graphical app (key B or the menu entry "Pegelanzeige").
- **Tunnel** (T): a hinted 3D flight through a tube with kaleidoscope walls, in time with the music.
- **Calm** (R): at most 24 frames/s, gentler reactions, less CPU load – for running alongside other work.

| Key | Action |
|---|---|
| Space | automatic rotation on/off |
| ← / → | nudge |
| Mouse wheel, drag | rotate |
| M / Shift+M | mirror system |
| T | tunnel / classic |
| F | fine raster / half blocks |
| G | afterglow off, short, medium, long |
| A | sound source: playback → microphone → off |
| B | equalizer: next style, after the last one off |
| R | calm mode |
| E | eyepiece |
| O | loose pieces / oil |
| S, N | shake, refill |
| + / − | zoom |
| [ / ] | fill amount |
| H | help line |
| Q, Esc | quit |

Settings: `~/.config/kaleidoskop/settings-term.json`.

## Android app

```
./android/build-apk.sh        # -> android/out/kaleidoskop-v<version>.apk (arm64 phones and the x86_64 emulator)
```

Needs the Android SDK (`~/Android/Sdk`, with NDK), a JDK (`~/.local/jdk`) and `cargo-ndk`. Same code as the
Linux app (`src/lib.rs`, entry point `src/android.rs`); the glass pieces are stored at half resolution in
`android/assets` (created with `android/halve_pieces.py`).

- Swiping turns the chamber, tapping shows the menu button; two fingers zoom.
- Music effects use the microphone (Android does not let apps listen to other apps' playback); the app asks
  for permission on first start.
- Requires Android 8 or newer with Vulkan graphics.
- The APK is signed with the release key `~/.android/kaleidoskop-release.jks` if it exists (see "Android signing" in the top-level README), otherwise with the development key for testing.
